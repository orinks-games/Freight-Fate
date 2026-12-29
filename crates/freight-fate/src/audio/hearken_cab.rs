//! Physical one-shots in the driver's cab. Leave continuous stereo beds,
//! the drivetrain inserts, traffic, UI and directional warnings alone.
use std::sync::Arc;

use ff_core::settings::ListeningMode;
use hearken::audio::{
    acoustics::{Builtin, QueryOptions, ReverbOptions, Scene, SceneBuilder, Shape},
    AcousticSettings, Bus, Sound, Start, Vec3,
};

use super::{hearken_powertrain::CabRoom, AudioView, HearkenBackend};

pub(super) const DETAILS: Bus = Bus("cab_details");

pub(super) struct CabScene {
    room: CabRoom,
    open: bool,
    scene: Arc<Scene>,
}

impl CabScene {
    fn new(room: CabRoom, open: bool) -> Self {
        // Approximate metres from the driver's ears. Right, forward, up.
        let (rear, trim) = match room {
            CabRoom::Day => (-0.82, Builtin::Plywood),
            CabRoom::Sleeper => (-2.20, Builtin::Curtain),
        };
        let mut builder = SceneBuilder::new();
        let (left, right, front, floor, roof) = (-0.55, 1.65, 1.18, -1.25, 0.72);
        let mut add = |shape, material: Builtin| {
            builder
                .add(shape, material.id())
                .expect("fixed cab geometry");
        };
        add(Shape::Ground { z: floor }, Builtin::Carpet);
        add(Shape::Ceiling { z: roof }, Builtin::AcousticTile);
        add(
            Shape::wall_between(left, front, right, front, floor, roof),
            Builtin::Glass,
        );
        add(
            Shape::wall_between(left, rear, right, rear, floor, roof),
            trim,
        );
        add(
            Shape::wall_between(right, rear, right, front, floor, roof),
            Builtin::Plywood,
        );
        add(
            Shape::wall_between(left, rear, left, front, floor, -0.38),
            Builtin::Plywood,
        );
        if !open {
            add(
                Shape::wall_between(left, rear, left, front, -0.38, roof),
                Builtin::Glass,
            );
        }
        Self {
            room,
            open,
            scene: Arc::new(builder.build()),
        }
    }
}

impl HearkenBackend {
    pub(super) fn sync_cab_scene(&mut self) {
        let Some(voicing) = self.radio_voicing else {
            self.cab_scene = None;
            if self.audio.acoustics().is_some() {
                self.audio.set_acoustics(None);
            }
            return;
        };
        if self.powertrain.view() != AudioView::Driver || self.listening_mode == ListeningMode::Mono
        {
            if self.cab_scene.take().is_some() {
                // Hearken drops its decoded headphone filters on set_acoustics(None).
                // A plain update leaves the room and bypasses live voices without
                // paying that load cost again when the driver returns to the cab.
                self.audio.set_acoustics(Some(AcousticSettings {
                    buses: Vec::new(),
                    hrtf: false,
                    room: false,
                    reflections: false,
                    ..Default::default()
                }));
                self.update_scene();
            }
            return;
        }
        let room = self.powertrain.room();
        // Reuse the same geometry across frames and throughout window travel.
        let open = voicing.window >= 0.5;
        let hrtf = self.listening_mode == ListeningMode::Headphones;
        let changed = !self
            .cab_scene
            .as_ref()
            .is_some_and(|s| s.room == room && s.open == open);
        if changed {
            self.cab_scene = Some(CabScene::new(room, open));
        } else if self.audio.acoustics().is_some_and(|s| s.hrtf == hrtf) {
            return;
        }
        self.audio.set_acoustics(Some(AcousticSettings {
            buses: vec![DETAILS],
            hrtf,
            doppler: false,
            // The recordings already contain close reflections. Keep the
            // windshield and adjacent panels, with a quiet diffuse return.
            query: QueryOptions {
                reflection_order: 1,
                max_reflections: 4,
                diffraction: false,
                ..Default::default()
            },
            reverb: ReverbOptions {
                reference_distance: 0.35,
                ..Default::default()
            },
            max_delay_s: 0.04,
            ..Default::default()
        }));
        // Load the room and headphone set before the first control is pressed.
        self.update_scene();
    }

    pub(super) fn update_scene(&mut self) {
        if let Some(cab) = &self.cab_scene {
            self.audio.update_acoustic(&cab.scene);
        } else {
            self.audio.update(&|_| false);
        }
    }

    pub(super) fn cab_position(&self, key: &str, pan: f64) -> Option<Vec3> {
        self.cab_scene.as_ref()?;
        let control = key.strip_prefix("cab/switch_").or_else(|| {
            key.strip_prefix("controls/")?
                .split_once('/')
                .map(|(_, part)| part)
        });
        Some(match (control, key) {
            (Some("radio"), _) => Vec3::new(0.57, 0.55, -0.24),
            (Some("detent"), _) => Vec3::new(0.38, 0.56, -0.34),
            (Some("cruise"), _) => Vec3::new(-0.14, 0.42, -0.25),
            (Some("rocker"), _) => Vec3::new(if pan < 0.0 { -0.29 } else { 0.23 }, 0.53, -0.2),
            // The CB speaker sits near the center of the dash. A small offset
            // keeps the squelch distinct from a directional traffic cue.
            (_, "events/cb_radio_chatter") => Vec3::new(0.12, 0.78, -0.18),
            (_, "cab/splitter_click") => Vec3::new(0.39, 0.14, -0.48),
            (_, "vehicle/brake_set" | "vehicle/brake_release") => Vec3::new(0.44, 0.61, -0.28),
            (_, "cab/ac_clutch") => Vec3::new(0.28, 0.96, -0.65),
            _ => return None,
        })
    }

    pub(super) fn play_cab_detail(&mut self, key: &str, pos: Vec3, start: Start) -> Option<Sound> {
        if !self.sfx_allowed(key) {
            return None;
        }
        let sound = self.audio.start_at_with(key, Some(pos), DETAILS, start);
        (sound != Sound::NONE).then_some(sound)
    }
}
