//! Listening modes act on the main track after every game source is mixed.
//! Screen-reader and other external speech use their own outputs.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc,
};

use ff_core::settings::ListeningMode;
use hearken::audio::{DeviceBackend, GainCurve, KiraBackend, PanLaw};
use kira::{
    effect::{Effect, EffectBuilder},
    AudioManagerSettings, Capacities, Frame,
};

#[cfg(test)]
mod tests;

/// Width is the remaining left/right difference. Speakers keep clear stereo
/// directions but bring wide recordings a little closer to the center.
fn width(mode: ListeningMode) -> f32 {
    match mode {
        ListeningMode::Headphones => 1.0,
        ListeningMode::Speakers => 0.85,
        ListeningMode::Mono => 0.0,
    }
}

#[derive(Clone)]
pub(super) struct OutputWidth(Arc<OutputState>);

struct OutputState {
    width: AtomicU32,
    hardware: AtomicBool,
    rendered: AtomicBool,
}

// Hearken silences an interrupted iOS stream after rendering the main track.
pub(super) static SUSPENDED: AtomicBool = AtomicBool::new(false);

impl Default for OutputWidth {
    fn default() -> Self {
        Self(Arc::new(OutputState {
            width: AtomicU32::new(width(ListeningMode::default()).to_bits()),
            hardware: AtomicBool::new(false),
            rendered: AtomicBool::new(false),
        }))
    }
}

impl OutputWidth {
    pub(super) fn set(&self, mode: ListeningMode) {
        self.0.width.store(width(mode).to_bits(), Ordering::Relaxed);
    }

    // Only open_device marks hardware. A test, a recorder or a silent backend
    // cannot qualify, even if its offline renderer processes real samples.
    fn device_opened(&self) {
        self.0.hardware.store(true, Ordering::Release);
    }

    /// Require fresh callback progress since the last driving frame. A lost
    /// device can leave the renderer allocated while the watcher reconnects.
    pub(super) fn take_live_output(&self) -> bool {
        self.0.rendered.swap(false, Ordering::AcqRel)
            && self.0.hardware.load(Ordering::Acquire)
            && !SUSPENDED.load(Ordering::Acquire)
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.width.load(Ordering::Relaxed))
    }
}

impl EffectBuilder for OutputWidth {
    type Handle = ();

    fn build(self) -> (Box<dyn Effect>, Self::Handle) {
        let width = self.get();
        (
            Box::new(OutputMix {
                target: self,
                width,
            }),
            (),
        )
    }
}

const WIDTH_RAMP_SECONDS: f64 = 0.045;
const POSITION_RAMP_MS: u32 = 25;

struct OutputMix {
    target: OutputWidth,
    width: f32,
}

impl OutputMix {
    fn mix(&mut self, input: &mut [Frame], dt: f64) {
        let target = self.target.get();
        if self.width == 1.0 && target == 1.0 {
            return;
        }
        let step = (dt / WIDTH_RAMP_SECONDS) as f32;
        for frame in input {
            self.width += (target - self.width).clamp(-step, step);
            let mid = frame.left * 0.5 + frame.right * 0.5;
            if self.width == 0.0 {
                *frame = Frame::new(mid, mid);
            } else if self.width < 1.0 {
                frame.left = mid + (frame.left - mid) * self.width;
                frame.right = mid + (frame.right - mid) * self.width;
            }
        }
    }
}

impl Effect for OutputMix {
    fn process(&mut self, input: &mut [Frame], dt: f64, _info: &kira::info::Info) {
        self.mix(input, dt);
        if !input.is_empty() {
            self.target.0.rendered.store(true, Ordering::Release);
        }
    }
}

/// Mirror Hearken's default device capacities and existing balance and gain
/// laws. The device watcher can reopen the stream around this same renderer.
fn open_with_output<B: kira::backend::Backend>(
    mut settings: AudioManagerSettings<B>,
    output: OutputWidth,
) -> Result<KiraBackend<B>, B::Error> {
    settings.capacities = Capacities {
        sub_track_capacity: 512,
        ..settings.capacities
    };
    settings.main_track_builder.add_effect(output);
    KiraBackend::with_settings(settings).map(|backend| {
        backend
            .with_gain_curve(GainCurve::Linear)
            .with_pan_law(PanLaw::Balance)
    })
}

pub(super) fn open_device(output: OutputWidth) -> Result<KiraBackend<DeviceBackend>, String> {
    let backend = open_with_output(
        AudioManagerSettings::<DeviceBackend>::default(),
        output.clone(),
    )
    .map_err(|err| format!("no sound device ({err})"))?;
    output.device_opened();
    log::info!("kira: default sound device open");
    Ok(backend)
}

pub(super) const HEADPHONE_PREVIEW: &str = "traffic/listen_headphones";
pub(super) const SPEAKER_PREVIEW: &str = "traffic/listen_speakers";

pub(super) fn is_listening_preview(key: &str) -> bool {
    matches!(key, HEADPHONE_PREVIEW | SPEAKER_PREVIEW)
}

impl super::HearkenBackend {
    pub(super) fn set_listening_mode(&mut self, mode: ListeningMode) {
        if mode == self.listening_mode {
            return;
        }
        self.listening_mode = mode;
        self.output_width.set(mode);
        self.sync_cab_scene();

        let channels: Vec<_> = self.loops.keys().copied().collect();
        for channel in channels {
            self.apply_loop_position(channel, POSITION_RAMP_MS);
        }
        self.apply_engine_pan(POSITION_RAMP_MS);
        for (key, &(sound, pan)) in &self.exclusive_cues {
            let pan = self.cue_pan(key, pan);
            self.audio.set_pan_over(sound, pan, POSITION_RAMP_MS);
        }
    }

    pub(super) fn output_pan(&self, pan: f64) -> f32 {
        // A hard balance pan would discard one side before the master
        // downmix. Keep the full cue level when positional pan has no use.
        if self.listening_mode == ListeningMode::Mono {
            0.0
        } else {
            pan.clamp(-1.0, 1.0) as f32
        }
    }

    pub(super) fn cue_pan(&self, key: &str, pan: f64) -> f32 {
        if is_listening_preview(key) {
            0.0
        } else {
            self.output_pan(pan)
        }
    }
}
