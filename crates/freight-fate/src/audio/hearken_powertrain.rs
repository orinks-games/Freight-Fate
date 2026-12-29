//! Tone inside the cab. These inserts use Hearken's filters and a short,
//! restrained cab-room response; the radio keeps its own speaker delay.
//! Gain, pitch and ducking still follow the existing engine controls.

use ff_core::models::trucks::{TruckModel, CAB_DAY};
use hearken::audio::{Audio, Bus, CabSpeakers, CabSpeakersParams, CabTone, Insert, Reflection};

use super::backend::Category;
use super::hearken_backend::{bus_of, BandRole};
use super::AudioView;

pub(super) const DRIVER_BUS: Bus = Bus("driver_cues");
pub(super) const HORN_BUS: Bus = Bus("truck_horn");
pub(super) const REAR_BUS: Bus = Bus("behind_cab");
pub(super) const JAKE_BUS: Bus = Bus("engine_brake_exhaust");
const JAKE_IN_CAB: f32 = 0.62;
pub(super) const INTERIOR_BUS: Bus = Bus("cab_mechanical");
pub(super) const SPOOL_BUS: Bus = Bus("turbo_spool");
pub(super) const RELEASE_BUS: Bus = Bus("turbo_release");
pub(super) const EXTERIOR_BUS: Bus = Bus("cab_exterior");
pub(super) const TRAFFIC_PASS_BUS: Bus = Bus("cab_traffic_pass");
pub(super) const DIESEL_BUS: Bus = Bus("cab_diesel_bank");
pub(super) const DIESEL_LOOP_BUS: Bus = Bus("cab_diesel_loops");
pub(super) const MOUNTAIN_LOW_BUS: Bus = Bus("cab_diesel_mountain_low");
pub(super) const DIESEL_WORK_BUS: Bus = Bus("cab_diesel_work");
pub(super) const DIESEL_BAY_BUS: Bus = Bus("diesel_engine_bay");
pub(super) const DIESEL_STACK_BUS: Bus = Bus("diesel_exhaust_stack");
pub(super) const AUTO_SHIFT_BUS: Bus = Bus("cab_auto_shift");
const PULL_BUS: Bus = Bus("engine_pull");
pub(super) const AIR_DETAIL_BUS: Bus = Bus("air_detail");
pub(super) const CAB_RUSH_BUS: Bus = Bus("cab_window_rush");
pub(super) const VIEW_RAMP_MS: u32 = 200;

pub(super) fn engine_bus(role: BandRole) -> Bus {
    if role == BandRole::Pull {
        PULL_BUS
    } else {
        bus_of(Category::Engine)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum CabRoom {
    Day,
    #[default]
    Sleeper,
}

impl CabRoom {
    pub(super) fn for_truck(model: Option<&TruckModel>) -> Self {
        if model.is_some_and(|truck| truck.cab == CAB_DAY) {
            Self::Day
        } else {
            Self::Sleeper
        }
    }

    fn drivetrain(self) -> CabSpeakersParams {
        let (left, right, tail_start, decay, damping) = match self {
            // A short path from the dash and glass, with a harder rear panel.
            Self::Day => (
                [(1.55, 0.355), (3.70, -0.15), (6.10, 0.08)],
                [(2.35, 0.320), (4.85, -0.13), (7.45, 0.065)],
                7.0,
                0.060,
                3_200.0,
            ),
            // The longer cab adds an offset return, with the bunk and trim
            // absorbing much of the rear reflection and high-frequency tail.
            Self::Sleeper => (
                [(2.05, 0.290), (5.55, -0.095), (8.80, 0.040)],
                [(2.90, 0.255), (6.75, -0.080), (10.40, 0.035)],
                9.0,
                0.045,
                1_950.0,
            ),
        };
        room_params(left, right, tail_start, decay, damping, 0.20, 0.05)
    }

    fn exterior(self) -> CabSpeakersParams {
        let (left, right, tail_start, damping) = match self {
            Self::Day => (
                [(1.25, 0.27), (3.80, -0.105), (6.75, 0.05)],
                [(2.10, 0.24), (4.95, -0.090), (8.15, 0.04)],
                7.0,
                2_750.0,
            ),
            Self::Sleeper => (
                [(1.70, 0.22), (4.90, -0.070), (7.95, 0.035)],
                [(2.55, 0.19), (6.20, -0.055), (9.30, 0.025)],
                8.0,
                1_750.0,
            ),
        };
        exterior_filter(room_params(
            left, right, tail_start, 0.045, damping, 0.12, 0.06,
        ))
    }
}

pub(super) struct Powertrain {
    day: CabInserts,
    sleeper: CabInserts,
    selected: CabRoom,
    traffic_pass: CabSpeakers,
    view: AudioView,
    diesel_view_ramp_remaining_ms: f64,
    glass: f32,
}

struct CabInserts {
    engine: CabSpeakers,
    diesel: CabSpeakers,
    mountain_low: CabSpeakers,
    pull: CabSpeakers,
    spool: CabSpeakers,
    release: CabSpeakers,
    exterior: CabSpeakers,
    auto_shift: CabSpeakers,
}

fn tone(high_shelf_hz: f32, high_shelf_db: f32, makeup_db: f32) -> CabTone {
    CabTone {
        low_shelf_hz: 160.0,
        low_shelf_db: 0.0,
        high_shelf_hz,
        high_shelf_db,
        makeup_db,
    }
}

fn room_params(
    left: [(f32, f32); 3],
    right: [(f32, f32); 3],
    tail_start_ms: f32,
    tail_rt60_s: f32,
    tail_lowpass_hz: f32,
    early_wet: f32,
    room_wet: f32,
) -> CabSpeakersParams {
    // Hearken shares a wet control between the taps and feedback tail.
    // Keep the first returns at their calibrated level while reducing the
    // diffuse field, which can reinforce steady engine notes in mono.
    let early_gain = early_wet / room_wet;
    let taps = |side: [(f32, f32); 3]| {
        side.into_iter()
            .map(|(ms, gain)| Reflection {
                ms,
                gain: gain * early_gain,
            })
            .collect()
    };
    CabSpeakersParams {
        width: 1.0,
        far_db: 0.0,
        far_delay_ms: 0.0,
        reflections_left: taps(left),
        reflections_right: taps(right),
        tail_start_ms,
        tail_rt60_s,
        tail_lowpass_hz,
        room_wet,
        ..CabSpeakersParams::default()
    }
}

fn exterior_filter(room: CabSpeakersParams) -> CabSpeakersParams {
    CabSpeakersParams {
        highpass_hz: 30.0,
        lowpass_hz: 6500.0,
        mid_db: 0.0,
        sealed: tone(900.0, -11.0, -4.0),
        open: tone(4500.0, 0.0, 0.0),
        ..room
    }
}

impl CabInserts {
    fn new(room: CabRoom) -> Self {
        let direct = room.drivetrain();
        // The Mack recordings are already in-cab cuts, so keep the closed
        // window warm without double-muffling the firing-order pitch cues.
        let engine = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 20.0,
            lowpass_hz: 7500.0,
            mid_db: 0.0,
            sealed: CabTone {
                low_shelf_hz: 150.0,
                low_shelf_db: 0.5,
                high_shelf_hz: 1800.0,
                high_shelf_db: -3.5,
                makeup_db: 0.0,
            },
            open: CabTone {
                low_shelf_hz: 150.0,
                low_shelf_db: 0.0,
                high_shelf_hz: 3600.0,
                high_shelf_db: 0.0,
                makeup_db: 1.0,
            },
            ..direct.clone()
        });
        let diesel = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 25.0,
            lowpass_hz: 7200.0,
            mid_db: 0.0,
            sealed: CabTone {
                low_shelf_hz: 140.0,
                low_shelf_db: 1.5,
                high_shelf_hz: 560.0,
                high_shelf_db: -11.5,
                makeup_db: 0.2,
            },
            open: CabTone {
                low_shelf_hz: 150.0,
                low_shelf_db: 0.0,
                high_shelf_hz: 2600.0,
                high_shelf_db: -1.5,
                makeup_db: 0.0,
            },
            ..direct.clone()
        });
        // Keep modest low-end weight in pull recordings without masking the
        // rising pitch harmonics that manual drivers shift by.
        let pull = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 20.0,
            lowpass_hz: 7500.0,
            mid_hz: 120.0,
            mid_db: 1.5,
            mid_q: 0.85,
            sealed: CabTone {
                low_shelf_hz: 150.0,
                low_shelf_db: 1.0,
                high_shelf_hz: 1800.0,
                high_shelf_db: -3.0,
                makeup_db: 0.0,
            },
            open: CabTone {
                low_shelf_hz: 150.0,
                low_shelf_db: 0.5,
                high_shelf_hz: 3600.0,
                high_shelf_db: 0.5,
                makeup_db: 1.0,
            },
            ..direct.clone()
        });

        // Keep the rising compressor note audible inside the engine bed behind
        // closed glass without the old +4 dB spike; opening the window brings
        // the whistle and hiss forward naturally.
        let spool = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 330.0,
            lowpass_hz: 8500.0,
            mid_hz: 1240.0,
            mid_db: 2.0,
            mid_q: 1.5,
            room_wet: direct.room_wet * 0.60,
            sealed: tone(1950.0, -11.0, 0.0),
            open: tone(3600.0, -1.5, -1.5),
            ..direct.clone()
        });
        // Pressure escaping under the hood has a softer attack in the
        // driver's seat. It does not get the compressor's midrange lift.
        let release = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 250.0,
            lowpass_hz: 7200.0,
            mid_db: 0.0,
            room_wet: direct.room_wet * 0.45,
            sealed: tone(1500.0, -14.0, -13.0),
            open: tone(3200.0, -3.0, -1.5),
            ..direct.clone()
        });
        // Beds reach the cab through the glass, with fewer room returns
        // than the engine and a different reflected path.
        let exterior = CabSpeakers::new(room.exterior());
        // The automatic actuator is close to the driver. Only a quiet
        // cab return sits under the direct puff, regardless of the glass.
        let auto_shift = CabSpeakers::new(CabSpeakersParams {
            highpass_hz: 20.0,
            lowpass_hz: 14_500.0,
            mid_db: 0.0,
            room_wet: direct.room_wet * 0.5,
            sealed: tone(4_500.0, -0.5, 0.0),
            open: tone(4_500.0, -0.5, 0.0),
            ..direct
        });
        Self {
            engine,
            mountain_low: super::diesel::mountain_low_insert(&diesel),
            diesel,
            pull,
            spool,
            release,
            exterior,
            auto_shift,
        }
    }

    fn install(&self, audio: &mut Audio) {
        for (bus, handle) in [
            (bus_of(Category::Engine), &self.engine),
            (DIESEL_BUS, &self.diesel),
            (DIESEL_LOOP_BUS, &self.diesel),
            (MOUNTAIN_LOW_BUS, &self.mountain_low),
            // Truck-specific voices already apply viewpoint gain per band.
            (DIESEL_WORK_BUS, &self.pull),
            (PULL_BUS, &self.pull),
            (SPOOL_BUS, &self.spool),
            (RELEASE_BUS, &self.release),
            (EXTERIOR_BUS, &self.exterior),
            // Exhaust reaches the driver through the same cab and glass as
            // the road. Outside views bypass the insert and keep the stack.
            (JAKE_BUS, &self.exterior),
            (AUTO_SHIFT_BUS, &self.auto_shift),
        ] {
            audio.set_bus_insert(bus, Some(Insert::CabSpeakers(handle.clone())));
        }
    }

    fn set_view(&self, view: AudioView, glass: f32) {
        // Only the driver hears the glass. The hood recording is direct.
        // In chase, soften the forward engine's high harmonics at distance.
        let (engine, spool, cab, auto_shift, tone_control) = match view {
            AudioView::Driver => (1.0, 1.0, 1.0, 1.0, glass),
            AudioView::Hood => (0.0, 0.0, 0.0, 0.15, 0.0),
            AudioView::Chase => (0.55, 0.60, 0.0, 0.10, 0.0),
        };
        self.set_window(tone_control, VIEW_RAMP_MS);
        self.engine.set_amount(engine, VIEW_RAMP_MS);
        self.diesel.set_amount(engine, VIEW_RAMP_MS);
        self.mountain_low.set_amount(engine, VIEW_RAMP_MS);
        self.pull.set_amount(engine, VIEW_RAMP_MS);
        self.spool.set_amount(spool, VIEW_RAMP_MS);
        self.release.set_amount(cab, VIEW_RAMP_MS);
        self.exterior.set_amount(cab, VIEW_RAMP_MS);
        self.auto_shift.set_amount(auto_shift, VIEW_RAMP_MS);
    }
    fn set_window(&self, glass: f32, ramp_ms: u32) {
        self.engine.set_window(glass, ramp_ms);
        self.diesel.set_window(glass, ramp_ms);
        self.mountain_low.set_window(glass, ramp_ms);
        self.pull.set_window(glass, ramp_ms);
        self.spool.set_window(glass, ramp_ms);
        self.release.set_window(glass, ramp_ms);
        self.exterior.set_window(glass, ramp_ms);
    }
}

impl Powertrain {
    pub(super) fn new(audio: &mut Audio) -> Self {
        // Preserve the original window filtering and room for panned
        // traffic one-shots. Moving vehicles keep their own HRTF buses.
        let traffic_pass = CabSpeakers::new(exterior_filter(room_params(
            [(1.8, 0.13), (4.7, -0.09), (8.1, 0.06)],
            [(2.6, 0.12), (5.9, -0.08), (11.5, 0.05)],
            8.0,
            0.14,
            3_300.0,
            0.095,
            0.095,
        )));
        let powertrain = Self {
            day: CabInserts::new(CabRoom::Day),
            sleeper: CabInserts::new(CabRoom::Sleeper),
            selected: CabRoom::default(),
            traffic_pass,
            view: AudioView::Driver,
            diesel_view_ramp_remaining_ms: 0.0,
            glass: 0.0,
        };
        powertrain.active().install(audio);
        // Reserve headroom for the unobstructed hood and rear microphones.
        for bus in super::hearken_traffic::BUSES
            .into_iter()
            .chain([TRAFFIC_PASS_BUS, Bus("roadside_wildlife")])
        {
            audio.set_bus_volume(bus, 0.78);
        }
        audio.set_bus_volume(HORN_BUS, 0.82);
        audio.set_bus_volume(REAR_BUS, 0.84);
        audio.set_bus_volume(JAKE_BUS, JAKE_IN_CAB);
        audio.set_bus_insert(
            TRAFFIC_PASS_BUS,
            Some(Insert::CabSpeakers(powertrain.traffic_pass.clone())),
        );
        audio.set_bus_insert(
            HORN_BUS,
            Some(Insert::CabSpeakers(powertrain.traffic_pass.clone())),
        );
        powertrain
    }

    fn active(&self) -> &CabInserts {
        match self.selected {
            CabRoom::Day => &self.day,
            CabRoom::Sleeper => &self.sleeper,
        }
    }

    pub(super) fn select(&mut self, audio: &mut Audio, room: CabRoom) {
        if room != self.selected {
            self.selected = room;
            self.active().install(audio);
        }
    }

    pub(super) fn room(&self) -> CabRoom {
        self.selected
    }

    pub(super) fn view(&self) -> AudioView {
        self.view
    }

    pub(super) fn advance_diesel_view_ramp(&mut self, dt: f64) {
        self.diesel_view_ramp_remaining_ms =
            (self.diesel_view_ramp_remaining_ms - 1000.0 * dt.max(0.0)).max(0.0);
    }

    pub(super) fn diesel_gain_ramp(&self, gain_ms: u32) -> u32 {
        // Load updates during a view change should keep the end of the
        // crossfade roughly where it was, at the normal minimum gain ramp.
        gain_ms.max(self.diesel_view_ramp_remaining_ms.ceil() as u32)
    }

    pub(super) fn set_view(&mut self, audio: &mut Audio, view: AudioView) -> bool {
        if view == self.view {
            return false;
        }
        self.view = view;
        self.diesel_view_ramp_remaining_ms = f64::from(VIEW_RAMP_MS);
        self.day.set_view(view, self.glass);
        self.sleeper.set_view(view, self.glass);
        let in_cab = view == AudioView::Driver;
        let cab_amount = if in_cab { 1.0 } else { 0.0 };
        self.traffic_pass.set_amount(cab_amount, VIEW_RAMP_MS);
        if in_cab {
            self.traffic_pass.set_window(self.glass, VIEW_RAMP_MS);
        }
        let (engine, spool, release, outside, air) = match view {
            AudioView::Driver => (1.0, 1.0, 1.0, 1.0, 1.0),
            AudioView::Hood => (1.0, 1.0, 0.78, 0.74, 0.84),
            AudioView::Chase => (0.58, 0.56, 1.0, 1.0, 1.0),
        };
        // Change live voices on their existing buses, preserving the radio
        // playhead, traffic positions, horn loop and player volume settings.
        let (horn, traffic, rear, interior) = match view {
            AudioView::Driver => (0.82, 0.78, 0.84, 1.0),
            AudioView::Hood => (1.0, 1.0, 0.62, 0.36),
            AudioView::Chase => (0.55, 0.64, 1.0, 0.16),
        };
        let old_ramp = audio.fades.volume_ms;
        audio.fades.volume_ms = VIEW_RAMP_MS;
        for (bus, gain) in [
            (bus_of(Category::Engine), engine),
            (DIESEL_BUS, engine),
            (PULL_BUS, engine),
            (SPOOL_BUS, spool),
            (RELEASE_BUS, release),
            (EXTERIOR_BUS, outside),
            (AIR_DETAIL_BUS, air),
            (CAB_RUSH_BUS, cab_amount),
            (DRIVER_BUS, cab_amount),
            (super::hearken_cab::DETAILS, cab_amount),
            (HORN_BUS, horn),
            (TRAFFIC_PASS_BUS, traffic),
            (REAR_BUS, rear),
            (JAKE_BUS, if in_cab { JAKE_IN_CAB } else { rear }),
            (INTERIOR_BUS, interior),
            (AUTO_SHIFT_BUS, interior),
            (Bus("roadside_wildlife"), traffic),
        ] {
            if audio.bus_volume(bus) != gain {
                audio.set_bus_volume(bus, gain);
            }
        }
        for bus in super::hearken_traffic::BUSES {
            audio.set_bus_volume(bus, traffic);
        }
        audio.fades.volume_ms = old_ramp;
        true
    }

    pub(super) fn set_window(&mut self, glass: f32, ramp_ms: u32) {
        self.glass = glass;
        if self.view == AudioView::Driver {
            // An outgoing source retains the insert it started with.
            self.day.set_window(glass, ramp_ms);
            self.sleeper.set_window(glass, ramp_ms);
            self.traffic_pass.set_window(glass, ramp_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room_impulse(params: CabSpeakersParams) -> Vec<[f32; 2]> {
        let mut frames = vec![[0.0; 2]; 9_600];
        frames[0] = [0.5; 2];
        CabSpeakers::new(params)
            .processor()
            .process(&mut frames, 48_000.0);
        frames
    }

    #[test]
    fn cab_material_impulses_have_bounded_early_reflections_and_short_tails() {
        let mut reflection_energy = Vec::new();
        for (room, expected_arrivals) in [(CabRoom::Day, [74, 113]), (CabRoom::Sleeper, [98, 139])]
        {
            let params = CabInserts::new(room).diesel.params().clone();
            let dry = room_impulse(CabSpeakersParams {
                room_wet: 0.0,
                ..params.clone()
            });
            let wet = room_impulse(params);
            let energy = |frames: &[[f32; 2]]| -> f32 {
                frames.iter().flatten().map(|sample| sample.powi(2)).sum()
            };
            let peak = |frames: &[[f32; 2]]| -> f32 {
                frames
                    .iter()
                    .flatten()
                    .map(|sample| sample.abs())
                    .fold(0.0, f32::max)
            };
            let residual: Vec<_> = wet
                .iter()
                .zip(&dry)
                .map(|(w, d)| [w[0] - d[0], w[1] - d[1]])
                .collect();
            let direct_peak = peak(&dry[..48]);
            assert!(direct_peak.is_finite() && direct_peak > 0.01);
            assert!(wet.iter().flatten().all(|sample| sample.is_finite()));
            assert!(peak(&wet) <= 1.15 * direct_peak, "{room:?}: impulse makeup");
            for (channel, expected) in expected_arrivals.into_iter().enumerate() {
                let first = residual
                    .iter()
                    .position(|frame| frame[channel].abs() > 1e-6)
                    .unwrap();
                assert!(
                    first.abs_diff(expected) <= 1,
                    "{room:?}: channel {channel} at {first}"
                );
                let returned = residual[first..first + 36]
                    .iter()
                    .map(|frame| frame[channel].abs())
                    .fold(0.0, f32::max);
                let db = 20.0 * (returned / direct_peak).log10();
                assert!(
                    (-27.0..=-21.0).contains(&db),
                    "{room:?}: channel {channel} reflection {db:.2} dB"
                );
            }
            assert!(
                energy(&residual[2_160..]) < 1e-4 * energy(&dry),
                "{room:?}: long tail"
            );
            reflection_energy.push(energy(&residual));
        }
        assert!(
            reflection_energy[1] < 0.85 * reflection_energy[0],
            "sleeper absorption: {reflection_energy:?}"
        );
    }

    #[test]
    fn cab_materials_keep_centered_content_balanced_when_folded_to_mono() {
        for room in [CabRoom::Day, CabRoom::Sleeper] {
            let inserts = CabInserts::new(room);
            for handle in [
                &inserts.engine,
                &inserts.diesel,
                &inserts.mountain_low,
                &inserts.pull,
                &inserts.spool,
                &inserts.release,
                &inserts.exterior,
            ] {
                let params = handle.params();
                for hz in [100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0] {
                    let mut wet: Vec<_> = (0..9_600)
                        .map(|i| {
                            [(std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() * 0.1; 2]
                        })
                        .collect();
                    let mut dry = wet.clone();
                    handle.processor().process(&mut wet, 48_000.0);
                    CabSpeakers::new(CabSpeakersParams {
                        room_wet: 0.0,
                        ..params.clone()
                    })
                    .processor()
                    .process(&mut dry, 48_000.0);
                    let power = |frames: &[[f32; 2]], channel: usize| -> f32 {
                        frames[4_800..]
                            .iter()
                            .map(|frame| frame[channel].powi(2))
                            .sum()
                    };
                    let mono_power = |frames: &[[f32; 2]]| -> f32 {
                        frames[4_800..]
                            .iter()
                            .map(|[l, r]| ((l + r) * 0.5).powi(2))
                            .sum()
                    };
                    let folded = mono_power(&wet) / mono_power(&dry);
                    let balance = power(&wet, 0) / power(&wet, 1);
                    assert!(
                        (0.72..=1.32).contains(&folded),
                        "{room:?} at {hz} Hz: mono power {folded}"
                    );
                    assert!(
                        (0.72..=1.38).contains(&balance),
                        "{room:?} at {hz} Hz: stereo balance {balance}"
                    );
                }
            }
        }
    }

    #[test]
    fn cab_material_selector_rebinds_room_and_keeps_outgoing_windows_live() {
        use crate::audio::backend::AudioBackend;

        let (recording, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(recording));
        let insert = |engine: &HearkenBackend, bus| {
            let Some(Insert::CabSpeakers(handle)) = engine.audio.bus_insert(bus) else {
                panic!("missing cab insert on {bus:?}")
            };
            handle.clone()
        };
        let sleeper = insert(&engine, DIESEL_BUS);
        let exterior = insert(&engine, EXTERIOR_BUS);
        let traffic = insert(&engine, TRAFFIC_PASS_BUS);
        let glass = |engine: &mut HearkenBackend, window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
        };
        glass(&mut engine, 0.42);
        engine.select_truck_engine("trainer_day_cab");
        assert_eq!(engine.powertrain.selected, CabRoom::Day);
        let day = insert(&engine, DIESEL_BUS);
        let day_exterior = insert(&engine, EXTERIOR_BUS);
        assert!(!std::ptr::eq(day.params(), sleeper.params()));
        assert!(!std::ptr::eq(day_exterior.params(), exterior.params()));
        assert!((day.window() - 0.42).abs() < 1e-6);
        engine.select_truck_engine("trainer_day_cab");
        assert!(std::ptr::eq(
            day.params(),
            insert(&engine, DIESEL_BUS).params()
        ));
        glass(&mut engine, 0.7);
        for handle in [&day, &day_exterior, &sleeper, &exterior, &traffic] {
            assert!((handle.window() - 0.7).abs() < 1e-6);
        }
        engine.select_truck_engine("rig");
        assert_eq!(engine.powertrain.selected, CabRoom::Sleeper);
        assert!(std::ptr::eq(
            sleeper.params(),
            insert(&engine, DIESEL_BUS).params()
        ));
        assert!(std::ptr::eq(
            traffic.params(),
            insert(&engine, TRAFFIC_PASS_BUS).params()
        ));
        engine.select_truck_engine("missing-test-model");
        assert!(std::ptr::eq(
            sleeper.params(),
            insert(&engine, DIESEL_BUS).params()
        ));
    }

    #[test]
    fn weather_transition_keeps_progress_across_same_key_and_repeated_stop() {
        let rain = "probe/weather_rain";
        let ice = "probe/weather_ice";
        register_generated_sound(rain, probe_tone(700.0), "wav");
        register_generated_sound(ice, probe_tone(900.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        engine.start_loop(CH_WEATHER, rain, 0.4, 0);
        engine.advance_weather_transitions(1.3);
        assert!(!engine.weather_transitions.contains_key(&CH_WEATHER));
        engine.start_loop(CH_WEATHER, ice, 0.5, 1000);
        engine.advance_weather_transitions(0.25);
        let elapsed = engine.weather_transitions[&CH_WEATHER].elapsed;
        engine.start_loop(CH_WEATHER, ice, 0.45, 1000);
        assert_eq!(engine.weather_transitions[&CH_WEATHER].elapsed, elapsed);
        engine.advance_weather_transitions(1.0);
        assert!(!engine.weather_transitions.contains_key(&CH_WEATHER));

        engine.start_loop(CH_WEATHER, rain, 0.4, 0);
        engine.advance_weather_transitions(1.3);
        engine.start_loop(CH_WEATHER, ice, 0.5, 1000);
        engine.stop_loop(CH_WEATHER, 900);
        let stop_elapsed = engine.weather_transitions[&CH_WEATHER].elapsed;
        engine.stop_loop(CH_WEATHER, 900);
        assert_eq!(
            engine.weather_transitions[&CH_WEATHER].elapsed,
            stop_elapsed
        );
        unregister_generated_sound(rain);
        unregister_generated_sound(ice);
    }
    use crate::audio::hearken_backend::{loop_bus, one_shot_bus};
    use crate::audio::{
        HearkenBackend, RadioVoicing, CH_BRIDGE_DECK, CH_HORN, CH_RAIN_GLASS, CH_ROAD,
        CH_ROAD_SONG, CH_TRAFFIC_BED, CH_TURBO, CH_WEATHER, CH_WEATHER_B,
    };
    use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
    use ff_core::sim::turbo::TURBO_BLOWOFF_KEY;
    use hearken::audio::{KiraBackend, RecordingBackend};

    fn response(filter: &CabSpeakers, hz: f32) -> f32 {
        // Let both the filters and any control ramp settle, then measure
        // whole periods at 48 kHz. A centred tone must stay centred.
        let mut samples: Vec<_> = (0..14400)
            .map(|i| {
                let phase = std::f32::consts::TAU * hz * i as f32 / 48000.0;
                [phase.sin() * 0.1; 2]
            })
            .collect();
        filter.processor().process(&mut samples, 48000.0);
        let tail = &samples[9600..];
        // The direct source stays centered, while the tiny cab reflections
        // add bounded side energy. Do not require bit-identical channels: the
        // unequal left/right tap times are the room cue being tested.
        let max_imbalance = tail.iter().map(|s| (s[0] - s[1]).abs()).fold(0.0, f32::max);
        let left = tail.iter().map(|s| s[0] * s[0]).sum::<f32>();
        let right = tail.iter().map(|s| s[1] * s[1]).sum::<f32>();
        assert!(
            max_imbalance < 0.025,
            "room image too wide: {max_imbalance}"
        );
        assert!(
            (0.75..=1.33).contains(&(left / right)),
            "unbalanced room image"
        );
        let power = tail.iter().map(|s| s[0] * s[0]).sum::<f32>() / tail.len() as f32;
        10.0 * (power / 0.005).log10()
    }

    fn probe_tone(hz: f32) -> Vec<u8> {
        let pcm: Vec<_> = (0..4800)
            .map(|i| ((std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 5000.0) as i16)
            .collect();
        ff_core::wav::pcm16_wav(&pcm, 1, 48000)
    }

    #[test]
    fn cab_glass_tames_air_without_burying_the_whistle() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        let mut last_hiss = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let p = engine.powertrain.active();
            assert_eq!(p.engine.window(), window as f32);
            assert_eq!(p.pull.window(), window as f32);
            assert_eq!(p.spool.window(), window as f32);
            assert_eq!(p.release.window(), window as f32);
            assert_eq!(p.exterior.window(), window as f32);
            assert_eq!(engine.radio_cab().amount(), 0.0);
            let hiss = response(&p.spool, 5500.0);
            let note = response(&p.spool, 1200.0);
            assert!(hiss > last_hiss, "{window}: {hiss}");
            assert!((-1.0..4.0).contains(&note), "{window}: {note}");
            if window == 0.0 {
                assert!(hiss < -9.0, "{hiss}");
                assert!(response(&p.release, 1000.0) < -3.0);
                assert!(response(&p.release, 5500.0) < -12.0);
            } else if window == 1.0 {
                assert!(hiss > -6.0, "{hiss}");
                assert!(response(&p.release, 1000.0) > -3.0);
            }
            last_hiss = hiss;
        }
    }

    #[test]
    fn engine_and_pull_bands_are_muffled_with_window_up_and_open_with_window_down() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        assert_eq!(engine_bus(BandRole::Pull), PULL_BUS);
        for other in [BandRole::Solo, BandRole::Coast] {
            assert_eq!(engine_bus(other), bus_of(Category::Engine));
        }

        let mut last_engine_high = f32::NEG_INFINITY;
        let mut last_pull_high = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let p = engine.powertrain.active();
            let engine_low = response(&p.engine, 100.0);
            let pull_low = response(&p.pull, 100.0);
            assert!(
                pull_low > engine_low + 1.0,
                "pull bands keep extra low-end body at window {window}: {pull_low} vs {engine_low}"
            );
            let engine_high = response(&p.engine, 4000.0);
            let pull_high = response(&p.pull, 4000.0);
            assert!(
                engine_high > last_engine_high,
                "{window}: {engine_high} <= {last_engine_high}"
            );
            assert!(
                pull_high > last_pull_high,
                "{window}: {pull_high} <= {last_pull_high}"
            );
            if window == 0.0 {
                assert!(engine_high < -2.5, "sealed engine 4 kHz: {engine_high}");
                assert!(pull_high < -2.0, "sealed pull 4 kHz: {pull_high}");
            } else if window == 1.0 {
                assert!(engine_high > -0.5, "open engine 4 kHz: {engine_high}");
                assert!(pull_high > 0.0, "open pull 4 kHz: {pull_high}");
            }
            last_engine_high = engine_high;
            last_pull_high = pull_high;
        }
    }

    #[test]
    fn closed_window_occludes_exterior_buses_and_keeps_rain_on_glass_clear() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        for ch in [
            CH_WEATHER,
            CH_WEATHER_B,
            CH_ROAD,
            CH_ROAD_SONG,
            CH_BRIDGE_DECK,
            crate::audio::CH_TIRE_MATERIAL,
            CH_TRAFFIC_BED,
        ] {
            assert_eq!(loop_bus(ch), EXTERIOR_BUS);
        }
        assert_eq!(loop_bus(CH_HORN), HORN_BUS);
        assert_eq!(loop_bus(CH_RAIN_GLASS), INTERIOR_BUS);
        assert_eq!(
            one_shot_bus("weather/thunder", Category::Weather),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("traffic/car_pass", Category::Sfx),
            TRAFFIC_PASS_BUS
        );
        assert_eq!(one_shot_bus("vehicle/horn", Category::Sfx), HORN_BUS);
        assert_eq!(
            one_shot_bus("vehicle/seam_steer_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("vehicle/seam_drive_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("vehicle/bridge_joint_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("cab/wiper_wet_cycle", Category::Sfx),
            INTERIOR_BUS
        );

        let mut last_high = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let high = response(&engine.powertrain.active().exterior, 3500.0);
            assert!(high > last_high, "{window}: {high} <= {last_high}");
            if window == 0.0 {
                assert!(high < -13.0, "sealed exterior 3.5 kHz: {high}");
            } else if window == 1.0 {
                assert!(high > -3.0, "open exterior 3.5 kHz: {high}");
            }
            last_high = high;
        }
        // Leaving a drive with the window down must reset cab-glass filters so
        // title-screen sound lessons play consistently between drives.
        engine.set_radio_voicing(None);
        let p = engine.powertrain.active();
        assert_eq!(p.engine.window(), 0.0);
        assert_eq!(p.pull.window(), 0.0);
        assert_eq!(p.spool.window(), 0.0);
        assert_eq!(p.release.window(), 0.0);
        assert_eq!(p.exterior.window(), 0.0);
    }

    #[test]
    fn moving_glass_changes_live_exterior_and_engine_without_restarting_them() {
        let key = "probe/cab_glass_live";
        register_generated_sound(key, probe_tone(4000.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
        engine.start_loop(CH_WEATHER, key, 0.5, 0);
        unregister_generated_sound(key);
        let sound = engine.loops[&CH_WEATHER].sound;
        let mut listen = |window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert_eq!(engine.loops[&CH_WEATHER].sound, sound);
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = listen(0.0);
        let open = listen(1.0);
        let shut = listen(0.0);
        assert!(closed > 0.00001 && open > 10.0 * closed, "{closed} {open}");
        assert!((shut / closed - 1.0).abs() < 0.05);

        // Verify live engine bus filtering responds to window movement too.
        engine.stop_loop(CH_WEATHER, 0);
        let engine_key = "probe/engine_glass_live";
        register_generated_sound(engine_key, probe_tone(4000.0), "wav");
        let engine_sound = engine
            .start_engine_loop_on(engine_key, bus_of(Category::Engine))
            .expect("engine probe starts");
        unregister_generated_sound(engine_key);
        engine.audio.set_volume(engine_sound, 0.5);
        let mut listen_engine = |window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert!(engine.audio.is_playing(engine_sound));
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let eng_closed = listen_engine(0.0);
        let eng_open = listen_engine(1.0);
        let eng_shut = listen_engine(0.0);
        assert!(
            eng_closed > 0.00001 && eng_open > 2.0 * eng_closed,
            "{eng_closed} {eng_open}"
        );
        assert!((eng_shut / eng_closed - 1.0).abs() < 0.05);
    }

    #[test]
    fn moving_glass_changes_the_live_spool_without_restarting_it() {
        let key = "probe/turbo_glass";
        register_generated_sound(key, probe_tone(5000.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
        engine.start_loop(CH_TURBO, key, 0.5, 0);
        unregister_generated_sound(key);
        let sound = engine.loops[&CH_TURBO].sound;
        let mut listen = |window, cab_speakers| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert_eq!(engine.loops[&CH_TURBO].sound, sound);
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = listen(0.0, true);
        let open = listen(1.0, false);
        let shut = listen(0.0, false);
        assert!(closed > 0.0001 && open > 4.0 * closed, "{closed} {open}");
        assert!((shut / closed - 1.0).abs() < 0.05);
        assert_eq!(
            one_shot_bus(TURBO_BLOWOFF_KEY, Category::Engine),
            RELEASE_BUS
        );
        assert_eq!(
            one_shot_bus("engine/start", Category::Engine),
            bus_of(Category::Engine)
        );
    }

    include!("hearken_horn_tests.rs");
    include!("hearken_view_tests.rs");

    mod audit {
        include!("hearken_powertrain_audit.rs");
        include!("hearken_wildlife_audit.rs");
        include!("hearken_cab_materials_audit.rs");
        include!("hearken_location_audit.rs");
        include!("hearken_launch_audit.rs");
        include!("hearken_exterior_banks_audit.rs");
    }
}
