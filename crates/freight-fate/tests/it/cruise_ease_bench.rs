//! The timing of cruise's ease for a lower posted limit, measured.
//!
//! One bench drive per case: cruise holding the with-traffic pace on a
//! straight road, a lower posting ahead (or two, La Crosse's stair), and the
//! frames run through the whole driving state. What a case reports is what
//! the player lives through: where the ease began, how many real seconds the
//! truck spent at the lower speed before the sign, and how fast it was going
//! when it got there. `cruise_ease_matrix` prints the whole table; the pinned
//! tests in `transcript_driving_cruise_ease_timing` hold a few rows of it.

#![allow(dead_code)]

use ff_core::sim::trip_models::Zone;
use ff_core::sim::weather::WeatherKind;
use freight_fate::states::driving_core::{ACC_LIMIT_LOOKAHEAD_MAX_MI, ACC_LIMIT_OFFSET_MPH};

use crate::transcript_cruise_support::*;

/// Where the (first) lower posting is.
pub const SIGN_MI: f64 = START_MI + 10.0;

#[derive(Clone, Debug)]
pub struct EaseCase {
    pub pacing: f64,
    pub before: f64,
    pub after: f64,
    /// A second, lower posting this far past the first, La Crosse's stair.
    pub stair: Option<(f64, f64)>,
    pub cargo_kg: f64,
    pub weather: WeatherKind,
    /// Percent, negative downhill, from the start of the run to just past
    /// the last sign.
    pub grade_pct: f64,
    /// The lower number is a construction zone, held exactly.
    pub restricted: bool,
}

impl EaseCase {
    pub fn new(pacing: f64, before: f64, after: f64) -> Self {
        EaseCase {
            pacing,
            before,
            after,
            stair: None,
            cargo_kg: ff_core::sim::vehicle::REFERENCE_CARGO_KG,
            weather: WeatherKind::Clear,
            grade_pct: 0.0,
            restricted: false,
        }
    }

    pub fn label(&self) -> String {
        let mut label = format!("x{} {}->{}", self.pacing, self.before, self.after);
        if let Some((gap, second)) = self.stair {
            label.push_str(&format!("->{second} ({gap} mi on)"));
        }
        if self.cargo_kg < 1.0 {
            label.push_str(" empty");
        }
        if self.weather != WeatherKind::Clear {
            label.push_str(&format!(" {}", self.weather.value()));
        }
        if self.grade_pct != 0.0 {
            label.push_str(&format!(" {}%", self.grade_pct));
        }
        if self.restricted {
            label.push_str(" construction");
        }
        label
    }

    fn hold(&self, posted: f64) -> f64 {
        if self.restricted {
            posted
        } else {
            posted + ACC_LIMIT_OFFSET_MPH
        }
    }
}

/// One sign's arrival.
#[derive(Clone, Debug, Default)]
pub struct SignArrival {
    pub sign_mi: f64,
    pub hold_mph: f64,
    /// Real seconds from first being within 2 mph of the hold speed to the
    /// sign; negative when the truck was never that close before it.
    pub early_s: f64,
    /// Speed at the sign minus the hold speed.
    pub over_mph: f64,
}

#[derive(Clone, Debug, Default)]
pub struct EaseOutcome {
    /// Speed held before the ease.
    pub open_mph: f64,
    /// Where the ease began, and how far that was from the first sign.
    pub ease_mi: Option<f64>,
    pub ease_lead_mi: f64,
    /// How far before the first sign the "drops to" warning was spoken
    /// (None when it never was).
    pub warning_lead_mi: Option<f64>,
    pub signs: Vec<SignArrival>,
    pub overspeed_warned: bool,
    /// The most cruise held from the start of the ease to the first sign:
    /// over the first sign's hold speed means the cap let go on the way.
    pub max_held_after_ease_mph: f64,
    pub over_limit_accrued: bool,
    /// Real seconds into the run of each "easing" line.
    pub easing_lines: Vec<(f64, String)>,
    pub transcript: Vec<String>,
}

impl EaseOutcome {
    pub fn worst_over(&self) -> f64 {
        self.signs
            .iter()
            .map(|sign| sign.over_mph)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    pub fn row(&self, case: &EaseCase) -> String {
        let signs = self
            .signs
            .iter()
            .map(|s| format!("{:5.1} s early, {:+5.1} mph", s.early_s, s.over_mph))
            .collect::<Vec<_>>()
            .join(" | ");
        format!(
            "{:<36} open {:4.1} ease {:5.2} mi out, warned {:>5} | {} | warn {} accrue {} lines {}",
            case.label(),
            self.open_mph,
            self.ease_lead_mi,
            self.warning_lead_mi
                .map_or("never".to_string(), |w| format!("{w:.2}")),
            signs,
            self.overspeed_warned,
            self.over_limit_accrued,
            self.easing_lines.len(),
        )
    }
}

/// Drive one case.
pub fn measure(case: &EaseCase) -> EaseOutcome {
    let scale = case.pacing;
    // Start past the scan's own ceiling, so the ease is the law's choice and
    // not the start's.
    let mut lead = (ACC_LIMIT_LOOKAHEAD_MAX_MI * scale).min(5.0) + 1.0;
    // On a grade, half a minute more so the truck has settled onto the hill
    // before anything is asked of it.
    if case.grade_pct != 0.0 {
        lead += 0.5 * scale;
    }
    let start = SIGN_MI - lead;
    let mut limits = vec![(0.0, case.before)];
    let mut signs = vec![(SIGN_MI, case.after)];
    if !case.restricted {
        limits.push((SIGN_MI, case.after));
    }
    if let Some((gap, second)) = case.stair {
        limits.push((SIGN_MI + gap, second));
        signs.push((SIGN_MI + gap, second));
    }
    let end_mi = signs.last().expect("one sign").0 + 0.3;
    let grades = if case.grade_pct == 0.0 {
        vec![(0.0, BENCH_MILES, 0.0)]
    } else {
        vec![
            (0.0, start, 0.0),
            (start, end_mi + 0.2, case.grade_pct),
            (end_mi + 0.2, BENCH_MILES, 0.0),
        ]
    };
    let open_set = case.before + ACC_LIMIT_OFFSET_MPH;
    let mut harness = cruising(&case.label(), open_set, case.before, &grades);
    let weather = case.weather;
    let cargo = case.cargo_kg;
    let restricted = case.restricted.then_some((SIGN_MI, case.after));
    let safe = ff_core::sim::weather::effects(weather).safe_speed_mph;
    let adverse = ff_core::sim::weather::effects(weather).is_adverse();
    let open_mph = if adverse {
        open_set.min(safe)
    } else {
        open_set
    };
    harness.with_drive(move |d, _| {
        bench_corridor_segments(d, &limits, &grades, scale);
        if let Some((at, limit)) = restricted {
            d.trip.zones = vec![Zone::new(at, at + 3.0, limit, "construction")];
        }
        d.trip.position_mi = start;
        d.truck_mut().cargo_kg = cargo;
        d.truck_mut().velocity_mps = open_mph * MPS_PER_MPH;
        d.weather_mut().current = weather;
    });
    harness.app.ctx.settings.time_scale = scale;
    harness.with_drive(move |d, ctx| d.engage_cruise(ctx, open_set, false));
    harness.clear_speech();

    let mut out = EaseOutcome {
        open_mph,
        ..Default::default()
    };
    let holds: Vec<(f64, f64)> = signs.iter().map(|(at, p)| (*at, case.hold(*p))).collect();
    let mut close_at: Vec<Option<f64>> = vec![None; holds.len()];
    let mut arrived: Vec<Option<f64>> = vec![None; holds.len()];
    let mut t = 0.0;
    let mut heard = 0;
    let dump = std::env::var("FREIGHT_FATE_EASE_DUMP").is_ok_and(|want| case.label() == want);
    let limit_frames = (60.0 * 60.0 * 20.0) as usize;
    for _ in 0..limit_frames {
        frame(&mut harness, DT);
        t += DT;
        let (pos, mph, capped, warn, accrued, told) = harness.read_drive(|d| {
            (
                d.trip.position_mi,
                d.truck().speed_mph(),
                d.acc_limit_capped,
                d.overspeed_active,
                d.over_limit_mi > 0.0,
                !d.trip.warned_limit_drops.is_empty() || !d.trip.announced_zone_warnings.is_empty(),
            )
        });
        if dump && (t * 2.0).fract() < DT * 2.0 {
            harness.read_drive(|d| {
                println!(
                    "  t {t:6.1} mi {pos:7.3} {mph:5.1} mph held {:?} limit {:?} brake {:.2} jake {} over {:.3} warn {warn}",
                    d.cruise_held_mph.map(|h| (h * 10.0).round() / 10.0),
                    d.trip.corridor_limit_at(pos),
                    d.truck().brake,
                    d.truck().engine_brake_stage,
                    d.over_limit_mi,
                )
            });
        }
        if capped && out.ease_mi.is_none() && std::env::var("EASE_DEBUG").is_ok() {
            harness.read_drive(|d| {
                println!(
                    "DEBUG {} pos {pos:.2} drop {:?} lead {:.2} facility {:?} speed {mph:.1}",
                    case.label(),
                    d.trip.next_limit_drop(),
                    d.trip.limit_drop_warning_lead_mi(mph),
                    d.trip.facility_approach_start_mi(),
                )
            });
        }
        if out.ease_mi.is_some() && arrived[0].is_none() {
            let held = harness.read_drive(|d| d.cruise_held_mph.unwrap_or(0.0));
            out.max_held_after_ease_mph = out.max_held_after_ease_mph.max(held);
        }
        if capped && out.ease_mi.is_none() {
            out.ease_mi = Some(pos);
            out.ease_lead_mi = SIGN_MI - pos;
        }
        if told && out.warning_lead_mi.is_none() {
            out.warning_lead_mi = Some(SIGN_MI - pos);
        }
        // From the ease on: a descent overspeed before it is the hill's,
        // not the ease's.
        if out.ease_mi.is_some() {
            out.overspeed_warned |= warn;
            out.over_limit_accrued |= accrued;
        }
        let lines = spoken(&harness);
        for line in &lines[heard..] {
            if line.contains("easing to") {
                if dump {
                    println!("  LINE t {t:.1} mi {pos:.3}: {line}");
                }
                out.easing_lines.push((t, line.clone()));
            }
        }
        heard = lines.len();
        for (i, (at, hold)) in holds.iter().enumerate() {
            if arrived[i].is_some() {
                continue;
            }
            if pos >= *at {
                arrived[i] = Some(t);
                out.signs.push(SignArrival {
                    sign_mi: *at,
                    hold_mph: *hold,
                    early_s: close_at[i].map_or(-1.0, |c| t - c),
                    over_mph: mph - hold,
                });
            } else if mph <= hold + 2.0 {
                close_at[i].get_or_insert(t);
            } else {
                close_at[i] = None;
            }
        }
        if pos >= end_mi {
            break;
        }
    }
    out.transcript = spoken(&harness);
    if dump {
        println!("{}\n{}", case.label(), out.transcript.join("\n"));
    }
    out
}

/// The cases the brief names.
pub fn matrix() -> Vec<EaseCase> {
    let drops = [
        (70.0, 55.0),
        (65.0, 45.0),
        (65.0, 35.0),
        (55.0, 35.0),
        (75.0, 45.0),
    ];
    let mut cases = Vec::new();
    for pacing in [1.0, 10.0, 20.0] {
        for (before, after) in drops {
            cases.push(EaseCase::new(pacing, before, after));
        }
        cases.push(EaseCase {
            stair: Some((0.85, 20.0)),
            ..EaseCase::new(pacing, 65.0, 30.0)
        });
        for (before, after) in [(65.0, 45.0), (65.0, 35.0)] {
            cases.push(EaseCase {
                cargo_kg: 0.0,
                ..EaseCase::new(pacing, before, after)
            });
        }
        // The slow, small drops the weather cases below come down to, on a
        // dry road, so grip and drop size can be told apart.
        for (before, after) in [(35.0, 20.0), (30.0, 20.0), (15.0, 10.0)] {
            cases.push(EaseCase::new(pacing, before, after));
        }
        // The weather holds the truck under its own safe speed first, so
        // each drop is one that goes under it.
        cases.push(EaseCase {
            weather: WeatherKind::Rain,
            ..EaseCase::new(pacing, 65.0, 35.0)
        });
        cases.push(EaseCase {
            weather: WeatherKind::Rain,
            ..EaseCase::new(pacing, 55.0, 35.0)
        });
        cases.push(EaseCase {
            weather: WeatherKind::Thunderstorm,
            ..EaseCase::new(pacing, 55.0, 20.0)
        });
        cases.push(EaseCase {
            weather: WeatherKind::Snow,
            ..EaseCase::new(pacing, 55.0, 20.0)
        });
        cases.push(EaseCase {
            weather: WeatherKind::Ice,
            ..EaseCase::new(pacing, 55.0, 10.0)
        });
        for (before, after) in [(65.0, 45.0), (65.0, 35.0), (55.0, 35.0)] {
            cases.push(EaseCase {
                grade_pct: -5.0,
                ..EaseCase::new(pacing, before, after)
            });
        }
        cases.push(EaseCase {
            grade_pct: -5.0,
            cargo_kg: 0.0,
            ..EaseCase::new(pacing, 65.0, 35.0)
        });
        cases.push(EaseCase {
            restricted: true,
            ..EaseCase::new(pacing, 65.0, 45.0)
        });
    }
    cases
}

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "sweep: the whole ease-timing matrix, a minute or more"
)]
fn cruise_ease_matrix() {
    let mut worst = f64::NEG_INFINITY;
    let mut rows = Vec::new();
    let only = std::env::var("FREIGHT_FATE_EASE_ONLY").ok();
    for case in matrix() {
        if only
            .as_ref()
            .is_some_and(|want| !case.label().contains(want.as_str()))
        {
            continue;
        }
        let outcome = measure(&case);
        let row = outcome.row(&case);
        println!("{row}");
        worst = worst.max(outcome.worst_over());
        rows.push(row);
    }
    println!("worst arrival over the hold speed: {worst:+.2} mph");
    if let Ok(path) = std::env::var("FREIGHT_FATE_EASE_TABLE") {
        std::fs::write(path, rows.join("\n") + "\n").expect("table written");
    }
}
