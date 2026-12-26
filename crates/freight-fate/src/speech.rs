//! Port of `freight_fate/speech.py` — screen reader output via Prism.
//!
//! Prism is a screen reader abstraction layer that unifies NVDA, JAWS, SAPI,
//! VoiceOver, Speech Dispatcher, and many other backends behind one API. This
//! module wraps it in a small game-friendly interface that:
//!
//! * never crashes the game if speech is unavailable (silent fallback),
//! * picks the best backend that is actually usable on this machine: Prism's
//!   `acquire_best` cannot be trusted for this -- it returns the highest
//!   priority backend that already has a live cached instance (whatever the
//!   game happens to be holding), and otherwise ranks by static registry
//!   priority whether or not that screen reader is running -- so the registry
//!   is enumerated in priority order and every candidate is validated against
//!   its live `is_supported_at_runtime` check,
//! * treats Prism's `UIA` backend (the route to Narrator, via UI Automation
//!   notifications) as a gated last resort: it reports runtime support on every
//!   modern Windows whether or not anyone is listening, so it is skipped unless
//!   Narrator is actually running -- and even then it only wins when no other
//!   voice works, because the backend raises every notification with
//!   `NotificationProcessing_ImportantAll`, which Narrator queues without
//!   ever cancelling: interrupt and stop are no-ops, so menu browsing through
//!   it piles up unread items,
//! * keeps watching while the game runs: if the player switches screen readers
//!   mid-session (NVDA off, Narrator on, back to NVDA), a periodic health check
//!   re-detects the running one and reconnects speech instead of going silent,
//! * prefers `output` (speech + braille) and falls back to `speak`; with
//!   the braille-only setting on it sends every line, driving events
//!   included, to the main voice's `braille` instead and speaks nothing,
//! * lets the player choose the main voice in Settings, Speech (the
//!   `main_backend` setting, empty for automatic): the chosen voice is tried
//!   first on every health check and the automatic pick speaks while it
//!   cannot, so a screen reader started after the game is taken up when it
//!   appears,
//! * can be disabled with the `FREIGHT_FATE_NO_SPEECH=1` environment variable
//!   (used by the headless test suite and CI), and forced to a specific backend
//!   with `FREIGHT_FATE_SPEECH_BACKEND=<name>` (for example `SAPI`).
//!
//! # Threading: each Prism context stays on its speech worker
//!
//! Every call on a Prism [`hearken::speech::prismer::Prism`] -- construction, health checks,
//! speaking, configuring and shutdown -- happens on the worker that created
//! it. [`Speech`] is deliberately not `Send` or `Sync`. Recovery may leave an
//! old generation inside an in-flight native call while a replacement uses
//! private backend instances. After that call returns, the old worker stops
//! dispatching operations and retains its native objects until process exit.
//!
//! That one thread used to be the game loop's, which made every spoken line
//! a synchronous screen-reader/SAPI call the game waited on -- and the one
//! time such a call wedged (Shane, 2026-08-30, an event-voice interrupt at a
//! merge), the whole game froze with it, permanently. The windowed game now
//! builds [`ThreadedSpeech`] instead: the context lives on a dedicated
//! worker thread (created there, never moved), the game loop only queues
//! commands, and a wedged backend costs sentences, never the drive. The
//! headless app and the tests keep their direct sinks; nothing about
//! capture-based testing changed.
//!
//! # Shape of the port
//!
//! The one Python class became three things: the [`SpeechSink`] trait (what
//! `GameContext` needs from a speech object), the Prism-backed [`Speech`]
//! (`speech::live`), and the test doubles [`CaptureSpeech`] and [`NullSpeech`]
//! (`speech::capture`). The Prism calls themselves sit behind the
//! [`backend::VoiceRegistry`] / [`backend::VoiceBackend`] traits so the
//! selection logic -- `pick_backend`, the event voice, the refresh poll -- is
//! tested against fake registries exactly as `tests/test_speech_audio.py`
//! tested it against `FakeContext` and `RecordingBackend`.
//!
//! # Hearken
//!
//! That whole sink stack now lives in Hearken's `hearken-speech` crate and is
//! re-exported here at the paths the game and its tests always used
//! (`crate::speech::capture`, `crate::speech::fakes`, ...). What stays in
//! Freight Fate: the environment variable names ([`env`]), the settings side
//! ([`apply_speech_settings`] over `ff_core`'s `Settings`). The event pacer
//! is Hearken's too, re-exported here with its types, so the app shell takes
//! every speech service through this one module.

use ff_core::settings::{ListeningMode, Settings};

pub use hearken::speech::{backend, capture, fakes, live, threaded};

// The event-voice pacer is Hearken's, run with `app::FF_PACER`; re-exported
// here because it is part of what a caller means by "the speech channel",
// and so the app shell names no `hearken::speech` path of its own.
pub use hearken::speech::{
    Cut, DeliveryStatus, EventPriority, EventSpeechPacer, PacerConfig, Protect, Valid,
};

pub use hearken::speech::backend::{
    narrator_running, pick_backend, pick_backend_gated, pick_event_backend,
    preserve_backend_default_pitch, usable, BackendId, PrismRegistry, PrismVoice, SpeechError,
    VoiceBackend, VoiceFeatures, VoiceRegistry,
};
pub use hearken::speech::builtin::wake_output as wake_builtin_voice_output;
pub use hearken::speech::capture::{
    CaptureProfile, CaptureSpeech, ConfigureCall, NullSpeech, SharedCapture, SpeechChannel,
    SpokenEntry,
};
pub use hearken::speech::live::{Speech, SpeechConfig};
#[cfg(target_os = "ios")]
pub(crate) use hearken::speech::set_output_suspended as set_voice_output_suspended;
pub use hearken::speech::threaded::ThreadedSpeech;
pub use hearken::speech::{
    PreviewFeature, SpeechEnv, SpeechSink, VoiceReport, BUILTIN_BACKEND, EVENT_BACKEND,
    PREVIEW_FEATURES, REFRESH_INTERVAL_S, UIA_LAST_RESORT_PRIORITY,
};

/// Environment variable that disables speech entirely (no Prism is loaded).
pub const NO_SPEECH_ENV: &str = "FREIGHT_FATE_NO_SPEECH";

/// Environment variable that forces a specific Prism backend by registry name.
pub const SPEECH_BACKEND_ENV: &str = "FREIGHT_FATE_SPEECH_BACKEND";

/// Prism's registry name for Android's system text-to-speech backend.
pub const ANDROID_TTS_BACKEND: &str = "Android Text to Speech";

/// Synthetic registry name for the second, independent Android TTS instance
/// used for driving events so menu speech and road events never cut each
/// other off.
pub const ANDROID_EVENT_TTS_BACKEND: &str = "Android Text to Speech (events)";

/// Synthetic registry id for [`ANDROID_EVENT_TTS_BACKEND`].
const ANDROID_EVENT_TTS_ID: BackendId = 0x414E_4452_4556_0001;

/// A [`VoiceBackend`] that presents an inner backend under a different
/// registry name so Hearken's event-voice selection treats it as distinct
/// from the main backend.
struct RenamedVoice {
    inner: Box<dyn VoiceBackend>,
    name: String,
}

impl RenamedVoice {
    fn new(inner: Box<dyn VoiceBackend>, name: impl Into<String>) -> Self {
        Self {
            inner,
            name: name.into(),
        }
    }
}

impl VoiceBackend for RenamedVoice {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn features(&self) -> VoiceFeatures {
        self.inner.features()
    }

    fn output(&mut self, text: &str, interrupt: bool) -> Result<(), SpeechError> {
        self.inner.output(text, interrupt)
    }

    fn speak(&mut self, text: &str, interrupt: bool) -> Result<(), SpeechError> {
        self.inner.speak(text, interrupt)
    }

    fn speak_to_memory(
        &mut self,
        text: &str,
        on_audio: &mut (dyn FnMut(&[f32], u32, u32) + Send),
    ) -> Result<(), SpeechError> {
        self.inner.speak_to_memory(text, on_audio)
    }

    fn braille(&mut self, text: &str) -> Result<(), SpeechError> {
        self.inner.braille(text)
    }

    fn stop(&mut self) -> Result<(), SpeechError> {
        self.inner.stop()
    }

    fn is_speaking(&self) -> Result<bool, SpeechError> {
        self.inner.is_speaking()
    }

    fn speaking_report(&self) -> Option<bool> {
        self.inner.speaking_report()
    }

    fn set_rate(&mut self, rate: f64) -> Result<(), SpeechError> {
        self.inner.set_rate(rate)
    }

    fn set_pitch(&mut self, pitch: f64) -> Result<(), SpeechError> {
        self.inner.set_pitch(pitch)
    }

    fn set_volume(&mut self, volume: f64) -> Result<(), SpeechError> {
        self.inner.set_volume(volume)
    }

    fn voices_count(&self) -> Result<usize, SpeechError> {
        self.inner.voices_count()
    }

    fn voice_name(&self, index: usize) -> Result<String, SpeechError> {
        self.inner.voice_name(index)
    }

    fn set_voice(&mut self, index: usize) -> Result<(), SpeechError> {
        self.inner.set_voice(index)
    }
}

/// A [`VoiceRegistry`] wrapper that exposes a second, independent Android
/// text-to-speech backend under [`ANDROID_EVENT_TTS_BACKEND`].
///
/// Android forces [`ANDROID_TTS_BACKEND`] as the main voice and Prism
/// registers only one instance of it, so Hearken excludes it from
/// `event_backend_options()`. Pairing the main registry with a fresh
/// secondary registry lets driving events bind their own `TextToSpeech`
/// instance without cutting off menu speech.
pub struct AndroidEventTtsRegistry {
    main: Box<dyn VoiceRegistry>,
    event: Box<dyn VoiceRegistry>,
    event_source_id: Option<BackendId>,
}

impl AndroidEventTtsRegistry {
    pub fn new(main: Box<dyn VoiceRegistry>, event: Box<dyn VoiceRegistry>) -> Self {
        let event_source_id = event.id_by_name(ANDROID_TTS_BACKEND);
        Self {
            main,
            event,
            event_source_id,
        }
    }

    fn has_event_tts(&self) -> bool {
        self.event_source_id.is_some()
    }
}

impl VoiceRegistry for AndroidEventTtsRegistry {
    fn backend_count(&self) -> usize {
        self.main.backend_count() + usize::from(self.has_event_tts())
    }

    fn id_at(&self, index: usize) -> Option<BackendId> {
        let count = self.main.backend_count();
        if index < count {
            self.main.id_at(index)
        } else if index == count && self.has_event_tts() {
            Some(ANDROID_EVENT_TTS_ID)
        } else {
            None
        }
    }

    fn id_by_name(&self, name: &str) -> Option<BackendId> {
        if self.has_event_tts() && name == ANDROID_EVENT_TTS_BACKEND {
            return Some(ANDROID_EVENT_TTS_ID);
        }
        self.main.id_by_name(name)
    }

    fn name_of(&self, id: BackendId) -> Option<String> {
        if self.has_event_tts() && id == ANDROID_EVENT_TTS_ID {
            return Some(ANDROID_EVENT_TTS_BACKEND.to_string());
        }
        self.main.name_of(id)
    }

    fn priority_of(&self, id: BackendId) -> i32 {
        if id == ANDROID_EVENT_TTS_ID {
            if let Some(source_id) = self.event_source_id {
                return self.event.priority_of(source_id).saturating_sub(1);
            }
        }
        self.main.priority_of(id)
    }

    fn acquire(&self, id: BackendId) -> Result<Box<dyn VoiceBackend>, SpeechError> {
        if id == ANDROID_EVENT_TTS_ID {
            let Some(source_id) = self.event_source_id else {
                return Err(hearken::speech::prismer::Error::BackendNotAvailable);
            };
            let inner = self.event.acquire(source_id)?;
            return Ok(Box::new(RenamedVoice::new(
                inner,
                ANDROID_EVENT_TTS_BACKEND,
            )));
        }
        self.main.acquire(id)
    }

    fn settle(&self) {
        self.main.settle();
        self.event.settle();
    }
}

/// The environment variables the game's speech reads: [`NO_SPEECH_ENV`],
/// [`SPEECH_BACKEND_ENV`] and `FREIGHT_FATE_STREAM_TRANSCRIPT`.
pub fn env() -> SpeechEnv {
    SpeechEnv::with_prefix("FREIGHT_FATE")
}

#[cfg(target_os = "android")]
fn build_android_speech(env: &SpeechEnv, after_wedge: bool) -> Speech {
    let override_name = std::env::var(&env.backend)
        .ok()
        .filter(|name| !name.is_empty());
    if std::env::var_os(&env.no_speech).is_some_and(|value| !value.is_empty()) {
        log::info!("Speech disabled via {}", env.no_speech);
        return Speech::disabled();
    }
    let main_registry = if after_wedge {
        PrismRegistry::new_fresh()
    } else {
        PrismRegistry::new()
    };
    let inner: Option<Box<dyn VoiceRegistry>> = match main_registry {
        Ok(main) => {
            let registry: Box<dyn VoiceRegistry> = match PrismRegistry::new_fresh() {
                Ok(event) => Box::new(AndroidEventTtsRegistry::new(
                    Box::new(main),
                    Box::new(event),
                )),
                Err(err) => {
                    log::warn!("Could not open separate Android event speech registry: {err}");
                    Box::new(main)
                }
            };
            Some(registry)
        }
        Err(err) => {
            log::error!("Screen reader speech unavailable: {err}");
            None
        }
    };
    let registry = Box::new(hearken::speech::builtin::WithBuiltin::new(inner));
    Speech::with_registry(registry, override_name)
}

/// The game's speech: Prism built on its own worker thread.
///
/// On Android the worker first attaches itself to the Java VM, which
/// Prism's Android voices require of a thread the runtime did not start,
/// and pairs Prism with a fresh secondary registry so driving events get
/// their own Android text-to-speech instance.
pub fn spawn_worker() -> ThreadedSpeech {
    #[cfg(not(target_os = "android"))]
    {
        ThreadedSpeech::spawn(env())
    }
    #[cfg(target_os = "android")]
    {
        let env = env();
        ThreadedSpeech::spawn_with(move |after_wedge| {
            crate::android::attach_current_thread();
            Box::new(build_android_speech(&env, after_wedge))
        })
    }
}

/// `GameContext.apply_speech`: reflect the speech settings on the sink.
///
/// Selects the event voice the player chose (or the main voice when
/// `sapi_events` is off), records the voice the sink binds in its place when
/// the saved one is not on this machine (a Windows save's SAPI opened on
/// macOS) so the menu and later sessions reflect reality, and pushes rate,
/// pitch, volume and voice. Lives here rather than in the app shell so the
/// settings side of speech has one definition.
///
/// The substitute is decided from the option list, never read back from the
/// sink: the threaded sink queues the switch and answers `event_backend_name`
/// from a snapshot that still names the voice bound BEFORE it, and writing
/// that stale name over the setting is how a freshly chosen OneCore turned
/// back into SAPI in memory and then on disk at the quit-time save
/// (MariahL, 2026-09-02). The fallback mirrors `select_event_backend`: a
/// preference missing from a non-empty option list becomes the first option.
///
/// Since the Main voice row (2026-11-17), the event voice can also name the
/// voice that is the main voice, and then events go through the main voice.
/// Such a name is on this machine, so it is kept: the setting is replaced
/// only when the name is in neither `event_backend_options` (which leaves
/// out the bound main voice) nor `main_backend_options` (which lists every
/// voice that can speak). Together the two lists do not depend on which
/// voice is bound, so a stale snapshot cannot cause a wrong rewrite. The
/// main voice choice itself is never rewritten.
pub fn apply_speech_settings(sink: &mut dyn SpeechSink, settings: &mut Settings) {
    let main = (!settings.main_backend.is_empty()).then(|| settings.main_backend.clone());
    sink.select_main_backend(main.as_deref());
    let preference = settings.sapi_events.then(|| settings.event_backend.clone());
    sink.select_event_backend(preference.as_deref());
    if settings.sapi_events {
        let options = sink.event_backend_options();
        let on_machine = options.contains(&settings.event_backend)
            || sink
                .main_backend_options()
                .contains(&settings.event_backend);
        if !options.is_empty() && !on_machine {
            log::info!(
                "Event speech backend {} is not on this machine; using {}",
                settings.event_backend,
                options[0]
            );
            settings.event_backend = options[0].clone();
        }
    }
    let voice = (!settings.speech_voice.is_empty()).then(|| settings.speech_voice.clone());
    sink.configure(
        Some(settings.speech_rate),
        Some(settings.speech_pitch),
        Some(settings.speech_volume),
        voice.as_deref(),
    );
    apply_driving_event_pan(sink, settings);
    sink.set_braille_only(settings.braille_only);
}

/// The game-rendered event voice has its own output outside the game mixer.
pub(crate) fn apply_driving_event_pan(sink: &mut dyn SpeechSink, settings: &Settings) {
    let pan = match settings.listening_mode() {
        ListeningMode::Mono => 0.0,
        ListeningMode::Headphones | ListeningMode::Speakers => settings.event_speech_pan,
    };
    sink.set_event_pan(pan);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::fakes::{FakeRegistry, FakeVoice};

    fn android_tts_features() -> VoiceFeatures {
        VoiceFeatures {
            supports_speak_to_memory: true,
            ..VoiceFeatures::ADJUSTABLE
        }
    }

    #[test]
    fn mono_centers_driving_event_speech_without_overwriting_stereo_pan() {
        let mut speech = CaptureSpeech::full_voice();
        let mut settings = Settings {
            event_speech_pan: -0.4,
            ..Settings::default()
        };
        settings.set_listening_mode(ListeningMode::Mono);
        apply_speech_settings(&mut speech, &mut settings);
        assert_eq!(settings.event_speech_pan, -0.4);

        settings.event_speech_pan = 0.3;
        apply_speech_settings(&mut speech, &mut settings);
        assert_eq!(settings.event_speech_pan, 0.3);

        settings.set_listening_mode(ListeningMode::Speakers);
        apply_driving_event_pan(&mut speech, &settings);
        assert_eq!(speech.event_pan_calls(), [0.0, 0.0, 0.3]);
    }

    #[test]
    fn android_event_registry_exposes_separate_event_voice_and_routes_independently() {
        let main_voice = FakeVoice::with_voices(
            ANDROID_TTS_BACKEND,
            0,
            android_tts_features(),
            &["Voice A", "Voice B"],
        );
        let event_voice = FakeVoice::with_voices(
            ANDROID_TTS_BACKEND,
            0,
            android_tts_features(),
            &["Voice A", "Voice B"],
        );
        let main_reg = FakeRegistry::new(vec![main_voice.clone()]);
        let event_reg = FakeRegistry::new(vec![event_voice.clone()]);
        let wrapped = AndroidEventTtsRegistry::new(Box::new(main_reg), Box::new(event_reg));

        let mut speech =
            Speech::with_registry(Box::new(wrapped), Some(ANDROID_TTS_BACKEND.to_string()));
        assert_eq!(speech.backend_name(), ANDROID_TTS_BACKEND);
        assert_eq!(
            speech.event_backend_options(),
            vec![ANDROID_EVENT_TTS_BACKEND.to_string()]
        );
        assert!(speech.has_separate_event_voice());
        assert_eq!(speech.event_backend_name(), ANDROID_EVENT_TTS_BACKEND);
        assert!(speech.event_supports_pan());

        let mut settings = Settings::default();
        assert_eq!(settings.event_backend, "SAPI");
        apply_speech_settings(&mut speech, &mut settings);
        assert_eq!(settings.event_backend, ANDROID_EVENT_TTS_BACKEND);

        speech.say("Main menu", true);
        speech.say_event("Weigh station ahead", true);
        assert_eq!(
            main_voice.state().spoken,
            vec![("Main menu".to_string(), true)]
        );
        assert_eq!(
            event_voice.state().spoken,
            vec![("Weigh station ahead".to_string(), true)]
        );

        speech.configure(Some(0.7), Some(0.6), Some(0.8), Some("Voice B"));
        assert_eq!(main_voice.state().rate, Some(0.7));
        assert_eq!(event_voice.state().rate, Some(0.7));
        assert_eq!(main_voice.state().voice, Some(1));
        assert_eq!(event_voice.state().voice, Some(1));
    }

    #[test]
    fn android_event_registry_is_transparent_without_android_tts() {
        let main_voice = FakeVoice::new("SAPI", 97, VoiceFeatures::ADJUSTABLE);
        let wrapped = AndroidEventTtsRegistry::new(
            Box::new(FakeRegistry::new(vec![main_voice])),
            Box::new(FakeRegistry::new(vec![])),
        );
        assert_eq!(wrapped.backend_count(), 1);
        assert_eq!(wrapped.id_by_name(ANDROID_EVENT_TTS_BACKEND), None);
        assert_eq!(wrapped.name_of(ANDROID_EVENT_TTS_ID), None);
        assert!(wrapped.acquire(ANDROID_EVENT_TTS_ID).is_err());
    }

    #[test]
    fn renamed_voice_delegates_speak_to_memory_and_speaking_report() {
        let inner = FakeVoice::new(ANDROID_TTS_BACKEND, 0, android_tts_features());
        inner.state_mut().speaking_report = Some(true);
        let mut voice = RenamedVoice::new(Box::new(inner.clone()), ANDROID_EVENT_TTS_BACKEND);

        assert_eq!(voice.name(), ANDROID_EVENT_TTS_BACKEND);
        assert_eq!(voice.speaking_report(), Some(true));
        let mut called = false;
        voice
            .speak_to_memory("Exit ahead", &mut |_samples, _ch, _rate| {
                called = true;
            })
            .expect("speak_to_memory should delegate");
        assert!(called);
        assert_eq!(
            inner.state().spoken_to_memory,
            vec!["Exit ahead".to_string()]
        );
    }
}
