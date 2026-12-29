//! Construction paths for the real output and its silent stand-in.

use hearken::audio::{Audio as Pool, Backend, SilentBackend};

use super::{
    super::hearken_windshield::SpatialClips,
    output::{self, OutputWidth},
    HearkenBackend,
};

/// Whether this run asked for no sound (`SDL_AUDIODRIVER=dummy`: headless
/// CI, the playtest harness, the release smoke check).
pub fn headless_requested() -> bool {
    std::env::var("SDL_AUDIODRIVER")
        .map(|v| v.eq_ignore_ascii_case("dummy"))
        .unwrap_or(false)
}

impl HearkenBackend {
    /// Open the default sound device through Kira, shaped like BASS, on
    /// this thread; the silent backend when `SDL_AUDIODRIVER=dummy` asks for
    /// no sound, or when no device will open (then [`Self::no_device`] says
    /// so).
    pub fn new() -> Self {
        if headless_requested() {
            log::info!("Audio output: Hearken's silent backend, as asked for by this run");
            return Self::with_backend(Box::new(SilentBackend::default()));
        }
        let output = OutputWidth::default();
        match output::open_device(output.clone()) {
            Ok(kira) => Self::with_backend_and_output(Box::new(kira), output),
            Err(err) => {
                log::warn!("No audio device ({err}); Hearken is running silent");
                let mut backend = Self::with_backend(Box::new(SilentBackend::default()));
                backend.no_device = true;
                backend
            }
        }
    }

    /// Like [`new`](Self::new), but the device opens on its own thread
    /// while the game starts on the silent stand-in, so a driver that hangs
    /// in its open never holds up the boot. Asked-for silence opens nothing.
    pub fn deferred() -> Self {
        if headless_requested() {
            return Self::new();
        }
        let output = OutputWidth::default();
        let device_output = output.clone();
        let open = crate::app::lifecycle::open_on_screen(move || {
            output::open_device(device_output).map(|backend| Box::new(backend) as Box<dyn Backend>)
        });
        Self::deferred_with_output(open, output)
    }

    /// [`deferred`](Self::deferred) over any opener: a test's gated
    /// recording backend, or one that fails.
    pub fn deferred_with(
        open: impl FnOnce() -> Result<Box<dyn Backend>, String> + Send + 'static,
    ) -> Self {
        Self::deferred_with_output(open, OutputWidth::default())
    }

    fn deferred_with_output(
        open: impl FnOnce() -> Result<Box<dyn Backend>, String> + Send + 'static,
        output: OutputWidth,
    ) -> Self {
        let mut backend =
            Self::from_pool(Pool::deferred(open, Box::<SpatialClips>::default()), output);
        backend.opening = backend.audio.opening();
        backend
    }

    /// The backend over any Hearken backend: Kira, the silent one, or a
    /// test's recorder.
    pub fn with_backend(backend: Box<dyn Backend>) -> Self {
        Self::with_backend_and_output(backend, OutputWidth::default())
    }

    pub(in crate::audio) fn with_backend_and_output(
        backend: Box<dyn Backend>,
        output: OutputWidth,
    ) -> Self {
        Self::from_pool(Pool::new(backend, Box::<SpatialClips>::default()), output)
    }
}
