//! The launch through the low gears at full throttle, as a listener hears it:
//! which gears the box takes, where it shifts, how far the revs fall, and
//! whether any gear waits on the limiter (Orinks, 2026-11-30: "the first
//! five gears sound like the engine is revving but isn't moving").

use super::{TruckState, KG_PER_TON};
use crate::models::trucks::build_truck_specs;

const DT: f64 = 1.0 / 60.0;

#[derive(Debug, Default)]
pub(super) struct Launch {
    /// (seconds, from gear, to gear, RPM at the shift, lowest RPM in the next 0.6 s)
    pub shifts: Vec<(f64, i32, i32, f64, f64)>,
    /// Longest run of frames in one engaged gear within 50 RPM of the limiter.
    pub limiter_frames: usize,
    pub t30: Option<f64>,
    pub t60: Option<f64>,
    pub gears: Vec<i32>,
}

pub(super) fn heavy_hauler(cargo_kg: Option<f64>) -> TruckState {
    let none: [(&str, i64); 0] = [];
    let mut t = TruckState::new(build_truck_specs("heavy_hauler", &none));
    t.transmission.automatic = true;
    t.start_engine();
    t.set_air_ready(false);
    // None: the legal gross.
    t.cargo_kg = cargo_kg.unwrap_or_else(|| t.gross_weight_margin_with_cargo_kg(0.0));
    t
}

pub(super) fn launch(mut t: TruckState, grade: f64, seconds: f64) -> Launch {
    t.grade = grade;
    t.throttle = 1.0;
    let mut out = Launch::default();
    let mut gear = t.transmission.gear;
    let mut run = 0usize;
    let mut pending: Option<(usize, f64)> = None;
    for step in 0..((seconds / DT) as usize) {
        let before = t.rpm;
        t.auto_shift();
        t.update(DT);
        let now = (step + 1) as f64 * DT;
        if t.transmission.gear != gear {
            if gear >= 1 {
                out.shifts
                    .push((now, gear, t.transmission.gear, before, t.rpm));
                pending = Some((out.shifts.len() - 1, now));
            }
            gear = t.transmission.gear;
            if gear >= 1 {
                out.gears.push(gear);
            }
        }
        if let Some((i, at)) = pending {
            out.shifts[i].4 = out.shifts[i].4.min(t.rpm);
            if now - at > 0.6 {
                pending = None;
            }
        }
        let engaged = gear >= 1 && !t.transmission.shifting();
        if engaged && t.rpm >= t.specs.max_rpm - 50.0 {
            run += 1;
            out.limiter_frames = out.limiter_frames.max(run);
        } else {
            run = 0;
        }
        if out.t30.is_none() && t.speed_mph() >= 30.0 {
            out.t30 = Some(now);
        }
        if out.t60.is_none() && t.speed_mph() >= 60.0 {
            out.t60 = Some(now);
        }
    }
    out
}

#[test]
#[ignore = "bench: prints the launch at three weights"]
fn bench_print_launches() {
    {
        let mut t = TruckState::default();
        t.transmission.automatic = true;
        t.start_engine();
        t.set_air_ready(false);
        let l = launch(t, 0.0, 30.0);
        println!(
            "default truck: gears {:?}, limiter {}",
            l.gears, l.limiter_frames
        );
        for (at, from, to, rpm, low) in &l.shifts {
            println!("  {at:6.2} s  {from} -> {to}  at {rpm:5.0} rpm, falls to {low:5.0}");
        }
    }
    for (name, cargo) in [
        ("empty", Some(0.0)),
        ("5 t", Some(5.0 * KG_PER_TON)),
        ("10 t", Some(10.0 * KG_PER_TON)),
        ("15 t", Some(15.0 * KG_PER_TON)),
        ("20 t", Some(20.0 * KG_PER_TON)),
        ("full gross", None),
    ] {
        let t = heavy_hauler(cargo);
        let lf = t.load_fraction();
        let cargo_kg = t.cargo_kg;
        let l = launch(t, 0.0, 120.0);
        println!(
            "{name}: cargo {cargo_kg:.0} kg, load fraction {lf:.2}, 0-30 {:?} s, 0-60 {:?} s, limiter frames {}, gears {:?}",
            l.t30.map(|v| (v * 10.0).round() / 10.0),
            l.t60.map(|v| (v * 10.0).round() / 10.0),
            l.limiter_frames,
            l.gears
        );
        for (at, from, to, rpm, low) in &l.shifts {
            println!("  {at:6.2} s  {from} -> {to}  at {rpm:5.0} rpm, falls to {low:5.0}");
        }
    }
}

#[test]
fn no_gear_waits_on_the_limiter_at_full_throttle_from_rest() {
    for cargo in [
        Some(0.0),
        Some(10.0 * KG_PER_TON),
        Some(20.0 * KG_PER_TON),
        None,
    ] {
        let l = launch(heavy_hauler(cargo), 0.0, 60.0);
        assert!(
            l.limiter_frames <= 2,
            "{cargo:?}: {} frames at the limiter",
            l.limiter_frames
        );
        for (_, from, _, rpm, _) in &l.shifts {
            if *from <= 5 {
                assert!(
                    (1_750.0..=1_900.0).contains(rpm),
                    "{cargo:?}: shifted out of {from} at {rpm:.0}"
                );
            }
        }
    }
}

#[test]
fn the_launch_skips_more_gears_the_lighter_the_load() {
    let gears = |cargo| launch(heavy_hauler(cargo), 0.0, 120.0).gears;
    assert_eq!(gears(Some(0.0)), vec![3, 5, 7, 9, 10]);
    assert_eq!(gears(Some(5.0 * KG_PER_TON)), vec![2, 4, 6, 8, 10]);
    assert_eq!(gears(Some(10.0 * KG_PER_TON)), vec![2, 4, 5, 6, 8, 9, 10]);
    // 20 tons is within 300 kg of the heavy hauler's legal gross: every gear.
    assert_eq!(gears(Some(20.0 * KG_PER_TON)), (1..=10).collect::<Vec<_>>());
    assert_eq!(gears(None), (1..=10).collect::<Vec<_>>());
}

#[test]
fn an_empty_truck_at_full_throttle_still_revs_out_before_its_first_shift() {
    let l = launch(heavy_hauler(Some(0.0)), 0.0, 10.0);
    let (_, _, _, rpm, _) = l.shifts[0];
    assert!(rpm >= 1_500.0, "first shift at {rpm:.0}");
}

#[test]
fn a_part_load_on_a_climb_takes_every_gear_through_the_low_box() {
    let l = launch(heavy_hauler(Some(10.0 * KG_PER_TON)), 0.015, 60.0);
    let low: Vec<i32> = l.gears.iter().copied().take_while(|g| *g <= 6).collect();
    assert!(low.windows(2).all(|w| w[1] == w[0] + 1), "{:?}", l.gears);
}

#[test]
fn every_low_box_shift_lets_the_revs_fall_audibly() {
    for cargo in [Some(0.0), Some(20.0 * KG_PER_TON)] {
        let l = launch(heavy_hauler(cargo), 0.0, 30.0);
        for (_, from, _, rpm, low) in &l.shifts {
            if *from <= 5 {
                assert!(
                    rpm - low >= 400.0,
                    "{cargo:?}: {from} fell only {:.0}",
                    rpm - low
                );
            }
        }
    }
}
