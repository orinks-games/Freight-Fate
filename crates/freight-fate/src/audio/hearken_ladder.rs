//! The stepped cab engine: many loops recorded at close RPM steps, on and
//! off the throttle, each played within a few percent of the speed it was
//! recorded at. Neighbours hand over at equal power, and only the loops near
//! the engine's speed run at all.
//!
//! The pack describes the steps in a small table
//! ([`STEREO_LADDER_MANIFEST_KEY`](super::STEREO_LADDER_MANIFEST_KEY)), so a
//! recut needs no code change. A pack without the table plays the five-band
//! engine in `hearken_engine.rs`.

use std::sync::Arc;

use ff_core::engine_audio::IgnitionEvent;
use hearken::audio::{Bus, Sound, Start};
use serde::Deserialize;

use super::assets::asset_bytes;
use super::hearken_backend::{BandRole, EngineBand, HearkenBackend};
use super::hearken_clips::cab_loop_wav;
use super::hearken_powertrain::engine_bus;
use super::{ladder_weights, STEREO_LADDER_MANIFEST_KEY, STEREO_LADDER_PREFIX};

/// A loop stays running while the engine is within this ratio of its
/// recorded speed, so a needle hovering at a hand-over does not start and
/// stop it every frame.
const KEEP_RATIO: f64 = 1.28;
/// Minimum RPM ratio between intermediate working anchors kept on each side
/// (pull or coast) so each recording sweeps noticeably in pitch across a gear.
const ANCHOR_MIN_RATIO: f64 = 1.16;
/// How fast a loop nobody hears is let go.
const RELEASE_MS: u32 = 30;
/// The engine load below which only the coast loops sound, and above which
/// only the pull loops do. Between them the two hand over at equal power.
/// A real engine is on load or off it: a wide blend left both sides
/// sounding through a lift and all through a part-throttle cruise, which
/// reads as two engines.
const COAST_BELOW_LOAD: f64 = 0.04;
const PULL_ABOVE_LOAD: f64 = 0.16;

/// The pull side's power share at `load`: 0 at or under
/// [`COAST_BELOW_LOAD`], 1 at or over [`PULL_ABOVE_LOAD`], a smoothstep
/// between.
pub(super) fn pull_share(load: f64) -> f64 {
    let t = ((load - COAST_BELOW_LOAD) / (PULL_ABOVE_LOAD - COAST_BELOW_LOAD)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One loop of the ladder, as the pack's table names it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct LadderLoop {
    pub key: String,
    pub native: f64,
    /// `Pull`, `Coast`, or `Solo` for a loop on both sides (idle).
    pub role: BandRole,
    /// The loop ready to play, read and trimmed once when the engine starts
    /// so a loop coming into range mid-drive does not read the pack on the
    /// game loop. `None` until [`ladder_loops`] checks the recording.
    pub clip: Option<Arc<[u8]>>,
}

#[derive(Deserialize)]
struct ManifestRow {
    key: String,
    rpm: f64,
    role: String,
}

#[derive(Deserialize)]
struct Manifest {
    loops: Vec<ManifestRow>,
}

/// The ladder a band table describes, in ascending RPM. Rows outside the
/// ladder folder, with an unknown role or an RPM outside 300 to 3000 are
/// dropped. `None` unless at least one loop plays on the throttle.
pub(super) fn parse_manifest(bytes: &[u8]) -> Option<Vec<LadderLoop>> {
    let manifest: Manifest = match serde_json::from_slice(bytes) {
        Ok(manifest) => manifest,
        Err(err) => {
            log::warn!("Cab engine band table is unreadable ({err}); playing the five bands");
            return None;
        }
    };
    let mut loops: Vec<LadderLoop> = manifest
        .loops
        .into_iter()
        .filter(|row| row.key.starts_with(STEREO_LADDER_PREFIX))
        .filter(|row| (300.0..=3000.0).contains(&row.rpm))
        .filter_map(|row| {
            let role = match row.role.as_str() {
                "pull" => BandRole::Pull,
                "coast" => BandRole::Coast,
                "both" => BandRole::Solo,
                _ => return None,
            };
            Some(LadderLoop {
                key: row.key,
                native: row.rpm,
                role,
                clip: None,
            })
        })
        .collect();
    loops.sort_by(|a, b| a.native.total_cmp(&b.native));
    loops
        .iter()
        .any(|cab| cab.role != BandRole::Coast)
        .then_some(loops)
}

/// Thin a dense ladder so each pull or coast anchor sweeps noticeably in
/// pitch across a gear instead of handing off every few percent of RPM.
/// Keeps every `Solo` loop (idle), and for `Pull` and `Coast` separately
/// keeps the first loop, the last loop, and intermediate loops at least
/// [`ANCHOR_MIN_RATIO`] above the previous kept loop of that role.
pub(super) fn thin_ladder_anchors(loops: Vec<LadderLoop>) -> Vec<LadderLoop> {
    let pick_role = |role: BandRole| -> Vec<usize> {
        let indices: Vec<usize> = loops
            .iter()
            .enumerate()
            .filter(|(_, cab)| cab.role == role)
            .map(|(i, _)| i)
            .collect();
        if indices.len() <= 2 {
            return indices;
        }
        let mut kept = vec![indices[0]];
        let mut last_rpm = loops[indices[0]].native;
        let last_idx = *indices.last().expect("len > 2");
        for &i in &indices[1..indices.len() - 1] {
            if loops[i].native / last_rpm >= ANCHOR_MIN_RATIO {
                kept.push(i);
                last_rpm = loops[i].native;
            }
        }
        if *kept.last().expect("non-empty") != last_idx {
            kept.push(last_idx);
        }
        kept
    };
    let pull_kept = pick_role(BandRole::Pull);
    let coast_kept = pick_role(BandRole::Coast);
    loops
        .into_iter()
        .enumerate()
        .filter(|(i, cab)| match cab.role {
            BandRole::Solo => true,
            BandRole::Pull => pull_kept.contains(i),
            BandRole::Coast => coast_kept.contains(i),
        })
        .map(|(_, cab)| cab)
        .collect()
}

/// The pack's ladder with each loop's clip ready to play, keeping only
/// loops whose recordings are here and readable. `None` when the pack has
/// no table, or nothing of it plays.
pub(super) fn ladder_loops() -> Option<Vec<LadderLoop>> {
    let (bytes, _) = asset_bytes(STEREO_LADDER_MANIFEST_KEY, &["json"])?;
    let loops: Vec<LadderLoop> = thin_ladder_anchors(parse_manifest(&bytes)?)
        .into_iter()
        .filter_map(|mut cab| {
            cab.clip = asset_bytes(&cab.key, &["wav"])
                .and_then(|(bytes, _)| cab_loop_wav(&cab.key, &bytes));
            if cab.clip.is_none() {
                log::warn!("Cab engine loop {} is missing or unreadable", cab.key);
            }
            cab.clip.is_some().then_some(cab)
        })
        .collect();
    loops
        .iter()
        .any(|cab| cab.role != BandRole::Coast)
        .then_some(loops)
}

/// Each loop's volume share at `rpm` and `throttle`: its weight on the pull
/// ladder and on the coast ladder, mixed at equal power by
/// [`pull_share`]. A `Solo` loop stands on both ladders.
pub(super) fn ladder_volumes(loops: &[(f64, BandRole)], rpm: f64, throttle: f64) -> Vec<f64> {
    let pull = pull_share(throttle);
    let side = |coast: bool| {
        let members: Vec<usize> = (0..loops.len())
            .filter(|&i| match loops[i].1 {
                BandRole::Solo => true,
                BandRole::Pull => !coast,
                BandRole::Coast => coast,
            })
            .collect();
        let natives: Vec<f64> = members.iter().map(|&i| loops[i].0).collect();
        let mut out = vec![0.0; loops.len()];
        for (&i, w) in members.iter().zip(ladder_weights(rpm, &natives)) {
            out[i] = w;
        }
        out
    };
    let on = side(false);
    // A ladder with no coast loops plays its pull ladder off the throttle too.
    let off = if loops.iter().any(|(_, role)| *role != BandRole::Pull) {
        side(true)
    } else {
        on.clone()
    };
    on.iter()
        .zip(&off)
        .map(|(p, c)| (pull * p * p + (1.0 - pull) * c * c).sqrt())
        .collect()
}

/// The rate a loop plays at for `rpm`: the ratio to its recorded speed,
/// held at 1 below the lowest loop (idle does not slow down), and inside
/// the same wide limits as the five bands where a step is missing.
pub(super) fn ladder_rate(rpm: f64, native: f64, lowest: f64, min: f64, max: f64) -> f64 {
    if native <= lowest && rpm <= native {
        1.0
    } else {
        (rpm / native).clamp(min, max)
    }
}

impl HearkenBackend {
    /// Set up the ladder's bands, none of them playing yet.
    pub(super) fn prepare_ladder(&mut self, loops: Vec<LadderLoop>) {
        self.engine_bands = loops
            .iter()
            .enumerate()
            .map(|(band, cab)| EngineBand {
                native: cab.native,
                sound: Sound::NONE,
                last_rate: 1.0,
                last_volume: 0.0,
                band,
                role: cab.role,
            })
            .collect();
        self.engine_ladder = loops;
    }

    /// The ladder's share of [`Self::apply_engine_rpm`]: start the loops
    /// that are heard, let go of the ones far from the engine's speed.
    pub(super) fn apply_ladder_rpm(
        &mut self,
        rpm: f64,
        throttle: f64,
        level: f64,
        gain_ms: u32,
        rate_ms: u32,
        limits: (f64, f64),
    ) {
        let roles: Vec<(f64, BandRole)> = self
            .engine_bands
            .iter()
            .map(|band| (band.native, band.role))
            .collect();
        let shares = ladder_volumes(&roles, rpm, throttle);
        let lowest = roles.first().map_or(0.0, |(native, _)| *native);
        let starter_running = self.engine_ignition.starter().is_some();
        for (i, &share) in shares.iter().enumerate() {
            let native = self.engine_bands[i].native;
            let mut sound = self.engine_bands[i].sound;
            if sound != Sound::NONE && !self.audio.is_playing(sound) {
                // A lost voice comes back the next time it is heard.
                sound = Sound::NONE;
            }
            let near = (rpm / native).max(native / rpm) < KEEP_RATIO;
            if sound == Sound::NONE && share > 0.0 {
                let began = std::time::Instant::now();
                let started = self.start_ladder_loop(i);
                log::debug!(
                    "engine loop {} started in {:?}",
                    self.engine_ladder[i].key,
                    began.elapsed()
                );
                let Some(started) = started else {
                    // A loop that cannot play leaves the engine silent, as a
                    // missing band does in the five-band ring.
                    self.drop_ladder();
                    return;
                };
                sound = started;
            } else if sound != Sound::NONE && share == 0.0 && !near {
                self.audio.stop(sound, RELEASE_MS);
                sound = Sound::NONE;
            }
            let band = &mut self.engine_bands[i];
            band.sound = sound;
            let volume = level * share;
            band.last_volume = if sound == Sound::NONE { 0.0 } else { volume };
            if sound == Sound::NONE {
                continue;
            }
            let rate = ladder_rate(rpm, native, lowest, limits.0, limits.1);
            if !starter_running {
                self.audio.set_pitch_over(sound, rate as f32, rate_ms);
                band.last_rate = rate;
            }
            self.audio.set_volume_over(sound, volume as f32, gain_ms);
        }
    }

    /// The cab starter with the ladder loops heard at idle, started on the
    /// same sample behind `frames` of silence so the handoff happens in the
    /// mixer. The rest start as the engine reaches them.
    pub(super) fn start_ladder_ignition(
        &mut self,
        loops: Vec<LadderLoop>,
        bus: Bus,
        start: Start,
        frames: usize,
        loop_config: Start,
    ) -> bool {
        self.prepare_ladder(loops);
        let first: Vec<usize> = self.ladder_ignition_bands(super::ENGINE_RPM_IDLE);
        let keys: Vec<String> = first
            .iter()
            .map(|&i| format!("{}@{frames}", self.engine_ladder[i].key))
            .collect();
        let mut starts = vec![(super::STEREO_ENGINE_START_KEY, bus, start)];
        starts.extend(keys.iter().zip(&first).map(|(key, &i)| {
            (
                key.as_str(),
                engine_bus(self.engine_ladder[i].role),
                loop_config,
            )
        }));
        let sounds = self.audio.start_together(&starts);
        if sounds.contains(&Sound::NONE) {
            for sound in sounds {
                self.audio.stop(sound, 0);
            }
            self.engine_bands.clear();
            self.engine_ladder.clear();
            return false;
        }
        if let Some(requested) = self.requested_keys.as_mut() {
            requested.push(super::STEREO_ENGINE_START_KEY.into());
            requested.extend(first.iter().map(|&i| self.engine_ladder[i].key.clone()));
        }
        self.engine_ignition = self
            .engine_ignition
            .next(IgnitionEvent::PlayCabStarter(sounds[0]));
        for (&i, &sound) in first.iter().zip(&sounds[1..]) {
            self.engine_bands[i].sound = sound;
        }
        self.engine_stereo_ring = true;
        self.engine_intro_gain.set(1.0);
        self.set_engine_rpm(self.engine_last_rpm, self.engine_last_throttle);
        true
    }

    /// Start ladder loop `i` silent, from the clip prepared at engine start
    /// (or read now, for a ladder set up without one).
    fn start_ladder_loop(&mut self, i: usize) -> Option<Sound> {
        let cab = self.engine_ladder.get(i)?;
        let (key, clip) = (cab.key.clone(), cab.clip.clone());
        let bus = engine_bus(cab.role);
        let Some(clip) = clip else {
            return self.start_engine_loop_on(&key, bus);
        };
        if !self.sfx_allowed(&key) {
            return None;
        }
        let start = Start::LOOP
            .volume(0.0)
            .pan(self.output_pan(self.engine_pan));
        let sound = self.audio.play_clip(&key, clip, bus, start);
        if sound == Sound::NONE {
            log::warn!("Could not play {key}");
            return None;
        }
        Some(sound)
    }

    /// Stop every ladder loop and forget the ladder.
    fn drop_ladder(&mut self) {
        for band in self.engine_bands.drain(..) {
            if band.sound != Sound::NONE {
                self.audio.stop(band.sound, 0);
            }
        }
        self.engine_ladder.clear();
        self.engine_stereo_ring = false;
    }

    /// Ladder loops to start with the cab starter: the ones heard at the
    /// speed the engine settles to.
    pub(super) fn ladder_ignition_bands(&self, rpm: f64) -> Vec<usize> {
        let roles: Vec<(f64, BandRole)> = self
            .engine_bands
            .iter()
            .map(|band| (band.native, band.role))
            .collect();
        let on = ladder_volumes(&roles, rpm, 1.0);
        let off = ladder_volumes(&roles, rpm, 0.0);
        (0..roles.len())
            .filter(|&i| on[i] > 0.0 || off[i] > 0.0)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::LADDER_PITCH_WINDOW;

    fn steps(from: f64, ratio: f64, to: f64) -> Vec<f64> {
        let mut out = vec![from];
        while out.last().unwrap() * ratio <= to {
            out.push(out.last().unwrap() * ratio);
        }
        out
    }

    #[test]
    fn irregular_cab_steps_meet_at_the_same_recording_in_both_directions() {
        for steps in [[1560.0, 1654.0, 1710.0], [1050.0, 1100.0, 1166.0]] {
            for offset in [-0.001, 0.0, 0.001] {
                let weights = ladder_weights(steps[1] + offset, &steps);
                assert!(weights[0] < 0.0001 && weights[2] < 0.0001, "{weights:?}");
                assert!(weights[1] > 0.9999);
            }
        }
    }

    #[test]
    fn close_steps_keep_every_heard_loop_inside_the_pitch_window() {
        let natives = steps(650.0, 1.06, 2100.0);
        let mut rpm = natives[0];
        while rpm <= *natives.last().unwrap() {
            let weights = ladder_weights(rpm, &natives);
            let heard: Vec<usize> = (0..natives.len()).filter(|&i| weights[i] > 0.0).collect();
            assert!(heard.len() <= 2, "{rpm}: {heard:?}");
            for i in heard {
                let off = (rpm / natives[i] - 1.0).abs();
                assert!(
                    off <= LADDER_PITCH_WINDOW + 1e-9,
                    "{rpm}: loop {i} is {off} off"
                );
            }
            let power: f64 = weights.iter().map(|w| w * w).sum();
            assert!((power - 1.0).abs() < 1e-9, "{rpm}: power {power}");
            rpm += 1.0;
        }
    }

    #[test]
    fn a_wide_step_still_hands_over_at_constant_power() {
        let natives = [650.0, 1100.0, 1170.0];
        for rpm in (650..1170).step_by(5) {
            let weights = ladder_weights(f64::from(rpm), &natives);
            let power: f64 = weights.iter().map(|w| w * w).sum();
            assert!((power - 1.0).abs() < 1e-9);
        }
        // Revving off idle hands off early into the first working loop.
        let low_rev = ladder_weights(820.0, &natives);
        assert!(low_rev[1] > low_rev[0], "{low_rev:?}");
        let higher_rev = ladder_weights(900.0, &natives);
        assert!(
            higher_rev[1] > 0.99 && higher_rev[0] < 0.1,
            "{higher_rev:?}"
        );
    }

    #[test]
    fn thin_ladder_anchors_spaces_working_cuts_and_keeps_endpoints_and_idle() {
        let row = |key: &str, rpm: f64, role: BandRole| LadderLoop {
            key: key.to_string(),
            native: rpm,
            role,
            clip: None,
        };
        let dense = vec![
            row("engine_stereo/ladder/idle", 649.1, BandRole::Solo),
            row("engine_stereo/ladder/c0720", 720.0, BandRole::Coast),
            row("engine_stereo/ladder/p1050", 1050.0, BandRole::Pull),
            row("engine_stereo/ladder/p1100", 1100.0, BandRole::Pull),
            row("engine_stereo/ladder/c1110", 1110.0, BandRole::Coast),
            row("engine_stereo/ladder/p1166", 1166.0, BandRole::Pull),
            row("engine_stereo/ladder/c1166", 1166.0, BandRole::Coast),
            row("engine_stereo/ladder/p1236", 1236.0, BandRole::Pull),
            row("engine_stereo/ladder/c1236", 1236.0, BandRole::Coast),
            row("engine_stereo/ladder/p1310", 1310.0, BandRole::Pull),
            row("engine_stereo/ladder/c1310", 1310.0, BandRole::Coast),
            row("engine_stereo/ladder/p1389", 1389.0, BandRole::Pull),
            row("engine_stereo/ladder/c1389", 1389.0, BandRole::Coast),
            row("engine_stereo/ladder/p1472", 1472.0, BandRole::Pull),
            row("engine_stereo/ladder/c1472", 1472.0, BandRole::Coast),
            row("engine_stereo/ladder/p1560", 1560.0, BandRole::Pull),
            row("engine_stereo/ladder/c1560", 1560.0, BandRole::Coast),
            row("engine_stereo/ladder/p1630", 1630.0, BandRole::Pull),
            row("engine_stereo/ladder/c1654", 1654.0, BandRole::Coast),
            row("engine_stereo/ladder/c1710", 1710.0, BandRole::Coast),
            row("engine_stereo/ladder/p1716", 1716.0, BandRole::Pull),
            row("engine_stereo/ladder/p1858", 1858.0, BandRole::Pull),
            row("engine_stereo/ladder/p1970", 1970.0, BandRole::Pull),
        ];
        let thinned = thin_ladder_anchors(dense);
        let pulls: Vec<f64> = thinned
            .iter()
            .filter(|c| c.role == BandRole::Pull)
            .map(|c| c.native)
            .collect();
        let coasts: Vec<f64> = thinned
            .iter()
            .filter(|c| c.role == BandRole::Coast)
            .map(|c| c.native)
            .collect();
        let solos: Vec<f64> = thinned
            .iter()
            .filter(|c| c.role == BandRole::Solo)
            .map(|c| c.native)
            .collect();
        assert_eq!(solos, vec![649.1]);
        assert_eq!(pulls, vec![1050.0, 1236.0, 1472.0, 1716.0, 1970.0]);
        assert_eq!(coasts, vec![720.0, 1110.0, 1310.0, 1560.0, 1710.0]);
    }

    #[test]
    fn load_moves_the_sound_between_the_pull_and_coast_ladders() {
        let loops = [
            (650.0, BandRole::Solo),
            (1100.0, BandRole::Pull),
            (1100.0, BandRole::Coast),
            (1166.0, BandRole::Pull),
            (1166.0, BandRole::Coast),
        ];
        for throttle in [0.0, 0.3, 1.0] {
            for rpm in [600.0, 900.0, 1120.0, 1300.0] {
                let v = ladder_volumes(&loops, rpm, throttle);
                let power: f64 = v.iter().map(|x| x * x).sum();
                assert!((power - 1.0).abs() < 1e-9, "{rpm} {throttle}: {v:?}");
            }
        }
        let full = ladder_volumes(&loops, 1120.0, 1.0);
        assert!(full[1] > 0.0 && full[2] == 0.0 && full[4] == 0.0);
        let lifted = ladder_volumes(&loops, 1120.0, 0.0);
        assert!(lifted[1] == 0.0 && lifted[2] > 0.0);
        // Idle sounds the same either way.
        assert_eq!(
            ladder_volumes(&loops, 600.0, 1.0),
            ladder_volumes(&loops, 600.0, 0.0)
        );
    }

    #[test]
    fn one_side_carries_the_engine_except_near_closed_throttle() {
        assert_eq!(pull_share(0.0), 0.0);
        assert_eq!(pull_share(COAST_BELOW_LOAD), 0.0);
        assert_eq!(pull_share(PULL_ABOVE_LOAD), 1.0);
        assert_eq!(pull_share(0.5), 1.0);
        let mid = pull_share((COAST_BELOW_LOAD + PULL_ABOVE_LOAD) / 2.0);
        assert!((mid - 0.5).abs() < 1e-12);
        let mut last = 0.0;
        for i in 0..=100 {
            let share = pull_share(f64::from(i) / 100.0);
            assert!(share >= last);
            last = share;
        }
        // A part-throttle cruise plays the pull ladder alone.
        let loops = [
            (650.0, BandRole::Solo),
            (1389.0, BandRole::Pull),
            (1389.0, BandRole::Coast),
            (1472.0, BandRole::Pull),
            (1472.0, BandRole::Coast),
        ];
        let cruise = ladder_volumes(&loops, 1449.0, 0.3);
        assert_eq!((cruise[2], cruise[4]), (0.0, 0.0));
        assert!(cruise[1] > 0.0 || cruise[3] > 0.0);
    }

    #[test]
    fn the_band_table_is_read_and_sorted() {
        let json = br#"{"loops": [
            {"key": "engine_stereo/ladder/p1166", "rpm": 1166, "role": "pull"},
            {"key": "engine_stereo/ladder/idle", "rpm": 649.1, "role": "both"},
            {"key": "engine_stereo/ladder/c1100", "rpm": 1100, "role": "coast"},
            {"key": "engine_stereo/high", "rpm": 1900, "role": "pull"},
            {"key": "engine_stereo/ladder/x", "rpm": 1300, "role": "sideways"}
        ]}"#;
        let loops = parse_manifest(json).unwrap();
        let keys: Vec<&str> = loops.iter().map(|cab| cab.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "engine_stereo/ladder/idle",
                "engine_stereo/ladder/c1100",
                "engine_stereo/ladder/p1166"
            ]
        );
        assert_eq!(loops[0].role, BandRole::Solo);
        assert!(parse_manifest(b"not json").is_none());
        let coasts_only =
            br#"{"loops": [{"key": "engine_stereo/ladder/c1100", "rpm": 1100, "role": "coast"}]}"#;
        assert!(parse_manifest(coasts_only).is_none());
    }

    #[test]
    fn idle_holds_its_recorded_speed_below_itself() {
        assert_eq!(ladder_rate(600.0, 649.0, 649.0, 0.68, 1.46), 1.0);
        assert!((ladder_rate(700.0, 649.0, 649.0, 0.68, 1.46) - 700.0 / 649.0).abs() < 1e-12);
        assert_eq!(ladder_rate(600.0, 1100.0, 649.0, 0.68, 1.46), 0.68);
    }
}
