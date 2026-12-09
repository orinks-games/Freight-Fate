//! The gate's flag rules (refresh gate plan, Part 3), each comparing one
//! leg as the refresh left it with the same leg before.
//!
//! A flag is about a change: a reading the last map did not hold. The one
//! exception is a posting above the legal maximum, which is wrong whether
//! it is new or not.
//!
//! Two kinds of rule. A **blocking** rule fails the run until its flag is
//! resolved. A **report-only** rule lists what it would flag and fails
//! nothing: its bar is not calibrated yet, and the first three refreshes
//! set it (the 10 mph drop, the two-lane drop and the layer change share).

use ff_core::data::grades::road_class;
use serde_json::Value;

use super::legview::{self as lv, Posting};

#[derive(Debug)]
pub struct Rule {
    pub name: &'static str,
    pub layer: &'static str,
    pub blocking: bool,
    /// What the flag means, for the report.
    pub says: &'static str,
    /// How the bar was set, or why it is not set yet.
    pub bar: &'static str,
}

pub const LONG_LOW: Rule = Rule {
    name: "long-low-posting",
    layer: "speed-limits",
    blocking: true,
    says: "A new posting under 50 mph (80 km/h) that runs 5 miles or more on open road.",
    bar: "Calibrated 2026-12-09 on 259 such postings checked against the owning agency: \
          156 of the 182 with a verdict were wrong in whole or part (86%).",
};
pub const INTERSTATE_LOW: Rule = Rule {
    name: "interstate-under-45",
    layer: "speed-limits",
    blocking: true,
    says: "A new Interstate posting under 45 mph on open road.",
    bar: "A hard rule from the plan: no Interstate in the map runs under 45 outside a city.",
};
pub const TRUCK_LIMIT_LOST: Rule = Rule {
    name: "truck-limit-lost",
    layer: "speed-limits",
    blocking: true,
    says: "A truck limit was removed or replaced by a car limit.",
    bar: "A hard rule from the plan.",
};
pub const AGENCY_DIFFERS: Rule = Rule {
    name: "agency-value-differs",
    layer: "speed-limits",
    blocking: true,
    says: "A posting now differs by 10 mph or more from an agency reading the map held.",
    bar: "A hard rule from the plan. The ledger is re-applied after the layer, so a flag \
          here means a pin did not hold.",
};
pub const ABOVE_MAX: Rule = Rule {
    name: "above-legal-maximum",
    layer: "speed-limits",
    blocking: true,
    says: "A posting above the highest limit the state or province posts anywhere.",
    bar: "US maxima from the IIHS table of maximum posted speed limits, read 2026-12-09. \
          Canada: 120 km/h, British Columbia's highest; per-province maxima are not in yet. \
          A posting within 5 miles of a state line is judged by the higher maximum.",
};
pub const DROP_10: Rule = Rule {
    name: "drop-10-mph",
    layer: "speed-limits",
    blocking: false,
    says: "A limit that drops by 10 mph or more on open road, for half a mile or more.",
    bar: "Not calibrated: reports only until three refreshes have set the bar.",
};
pub const ONE_LANE_INTERSTATE: Rule = Rule {
    name: "one-lane-interstate",
    layer: "lanes",
    blocking: true,
    says: "An Interstate piece that newly reads one lane in the driver's direction.",
    bar: "A hard rule from the plan: 571 such pieces were found on 2026-12-09, none real.",
};
pub const LANE_DROP_2: Rule = Rule {
    name: "lane-drop-2",
    layer: "lanes",
    blocking: false,
    says: "A lane count in the driver's direction that drops by two or more.",
    bar: "Not calibrated: reports only until three refreshes have set the bar.",
};
pub const RESTRICTION_ON_NN: Rule = Rule {
    name: "restriction-on-national-network",
    layer: "restrictions",
    blocking: true,
    says: "A new clearance under 13 ft 6 in or weight limit under 40 tons on an Interstate.",
    bar: "Interstates stand for the National Network (23 CFR 658), as in ff-core's \
          national_network module. 40 tons is the federal 80,000 lb gross limit \
          (23 CFR 658.17); 13 ft 6 in is the lowest legal truck height a state sets.",
};
pub const EXIT_GONE: Rule = Rule {
    name: "exit-gone",
    layer: "exits",
    blocking: true,
    says: "A numbered exit the map had is not found within 2 miles any more.",
    bar: "A hard rule from the plan.",
};
pub const STOP_GONE: Rule = Rule {
    name: "stop-gone",
    layer: "stops",
    blocking: true,
    says: "A stop the leg had is gone.",
    bar: "A hard rule from the plan.",
};
pub const NAME_CHANGED: Rule = Rule {
    name: "name-changed",
    layer: "names",
    blocking: true,
    says: "An exit's signs, or a landmark at the same place, now read differently.",
    bar: "A hard rule from the plan.",
};
pub const NAME_UNSAYABLE: Rule = Rule {
    name: "name-unsayable",
    layer: "names",
    blocking: true,
    says: "A new spoken name carries characters the speech voices cannot say.",
    bar: "A hard rule from the plan.",
};

pub const RULES: &[&Rule] = &[
    &LONG_LOW,
    &INTERSTATE_LOW,
    &TRUCK_LIMIT_LOST,
    &AGENCY_DIFFERS,
    &ABOVE_MAX,
    &DROP_10,
    &ONE_LANE_INTERSTATE,
    &LANE_DROP_2,
    &RESTRICTION_ON_NN,
    &EXIT_GONE,
    &STOP_GONE,
    &NAME_CHANGED,
    &NAME_UNSAYABLE,
];

/// The highest posted limit in each state, any road (IIHS, "Maximum posted
/// speed limits", read 2026-12-09: <https://www.iihs.org/research-areas/speed/speed-limit-laws>).
pub const STATE_MAX_MPH: &[(&str, f64)] = &[
    ("Alabama", 70.0),
    ("Alaska", 65.0),
    ("Arizona", 75.0),
    ("Arkansas", 75.0),
    ("California", 70.0),
    ("Colorado", 75.0),
    ("Connecticut", 65.0),
    ("Delaware", 65.0),
    ("District of Columbia", 55.0),
    ("Florida", 70.0),
    ("Georgia", 70.0),
    ("Hawaii", 60.0),
    ("Idaho", 80.0),
    ("Illinois", 70.0),
    ("Indiana", 70.0),
    ("Iowa", 70.0),
    ("Kansas", 75.0),
    ("Kentucky", 70.0),
    ("Louisiana", 75.0),
    ("Maine", 75.0),
    ("Maryland", 70.0),
    ("Massachusetts", 65.0),
    ("Michigan", 75.0),
    ("Minnesota", 70.0),
    ("Mississippi", 70.0),
    ("Missouri", 75.0),
    ("Montana", 80.0),
    ("Nebraska", 75.0),
    ("Nevada", 80.0),
    ("New Hampshire", 70.0),
    ("New Jersey", 65.0),
    ("New Mexico", 75.0),
    ("New York", 65.0),
    ("North Carolina", 70.0),
    ("North Dakota", 80.0),
    ("Ohio", 70.0),
    ("Oklahoma", 80.0),
    ("Oregon", 70.0),
    ("Pennsylvania", 70.0),
    ("Rhode Island", 65.0),
    ("South Carolina", 70.0),
    ("South Dakota", 80.0),
    ("Tennessee", 70.0),
    ("Texas", 85.0),
    ("Utah", 80.0),
    ("Vermont", 65.0),
    ("Virginia", 70.0),
    ("Washington", 75.0),
    ("West Virginia", 70.0),
    ("Wisconsin", 70.0),
    ("Wyoming", 80.0),
];

/// How far a state line in the map may sit from the real one. The lines
/// are cut from boundary relations along the archived road and rescaled to
/// leg miles; the dry run of 2026-12-09 found 80 mph South Dakota postings
/// read as Minnesota's within 5 miles of the line.
pub const BOUNDARY_SLIP_MI: f64 = 5.0;

/// British Columbia's highest posted limit, the highest in Canada.
pub const CANADA_MAX_KMH: f64 = 120.0;

/// One thing the gate found.
#[derive(Debug, Clone)]
pub struct Flag {
    pub rule: &'static Rule,
    pub leg: String,
    pub from_mi: f64,
    pub to_mi: f64,
    /// The new value, as a person reads it.
    pub reading: String,
    /// What the map held there before.
    pub was: String,
}

/// Contiguous sample runs that a rule picks out, keyed by the reading they
/// carry: `hit(m)` gives `(reading, was)` at a flagged sample.
fn runs(
    total: f64,
    min_len: f64,
    mut hit: impl FnMut(f64) -> Option<(String, String)>,
) -> Vec<(f64, f64, String, String)> {
    let mut out = Vec::new();
    let mut open: Option<(f64, f64, String, String)> = None;
    for m in lv::samples(total) {
        let here = hit(m);
        match (&mut open, here) {
            (Some(run), Some((r, _))) if run.2 == r => run.1 = m + lv::STEP_MI / 2.0,
            (slot, here) => {
                if let Some(run) = slot.take() {
                    out.push(run);
                }
                *slot = here.map(|(r, w)| (m - lv::STEP_MI / 2.0, m + lv::STEP_MI / 2.0, r, w));
            }
        }
    }
    out.extend(open);
    out.retain(|r| r.1 - r.0 >= min_len - 1e-9);
    for r in &mut out {
        r.0 = (r.0 * 10.0).round() / 10.0;
        r.1 = (r.1 * 10.0).round() / 10.0;
    }
    out
}

fn push(
    out: &mut Vec<Flag>,
    rule: &'static Rule,
    leg: &str,
    found: Vec<(f64, f64, String, String)>,
) {
    out.extend(
        found
            .into_iter()
            .map(|(from_mi, to_mi, reading, was)| Flag {
                rule,
                leg: leg.to_string(),
                from_mi,
                to_mi,
                reading,
                was,
            }),
    );
}

fn was(p: Option<&Posting>) -> String {
    p.map_or_else(|| "no posting".into(), Posting::reading)
}

fn changed(b: Option<&Posting>, n: &Posting) -> bool {
    b.is_none_or(|b| b.sample.mph != n.sample.mph || b.sample.hgv != n.sample.hgv)
}

fn in_canada(state: &str) -> bool {
    ff_core::data::province_limits::province_limit(state).is_some()
}

fn above_max(state: &str, p: &Posting) -> bool {
    if in_canada(state) {
        let kmh = p.kmh.or(p.sample.mph.map(|m| m * 1.609_344));
        return kmh.is_some_and(|k| k > CANADA_MAX_KMH + 0.5);
    }
    let max = STATE_MAX_MPH
        .iter()
        .find(|(s, _)| *s == state)
        .map(|(_, m)| *m);
    matches!((max, p.sample.mph), (Some(max), Some(mph)) if mph > max)
}

/// The speed limit rules on one leg.
pub fn speed_limits(base: Option<&Value>, new: &Value, out: &mut Vec<Flag>) {
    let id = lv::leg_id(new);
    let total = lv::miles(new);
    let interstate = road_class(lv::highway(new)) == "interstate";
    let np = lv::postings(new);
    let bp = base.map(lv::postings).unwrap_or_default();
    let at = |m: f64| (lv::posting_at(&bp, m), lv::posting_at(&np, m));
    let low = |n: &Posting, bar: f64| n.sample.mph.is_some_and(|x| x < bar) && !n.agency();

    push(
        out,
        &LONG_LOW,
        &id,
        runs(total, 5.0, |m| match at(m) {
            (b, Some(n)) if lv::open_road(m, total) && low(n, 50.0) && changed(b, n) => {
                Some((n.reading(), was(b)))
            }
            _ => None,
        }),
    );
    if interstate {
        push(
            out,
            &INTERSTATE_LOW,
            &id,
            runs(total, 0.2, |m| match at(m) {
                (b, Some(n)) if lv::open_road(m, total) && low(n, 45.0) && changed(b, n) => {
                    Some((n.reading(), was(b)))
                }
                _ => None,
            }),
        );
    }
    push(
        out,
        &TRUCK_LIMIT_LOST,
        &id,
        runs(total, 0.2, |m| match at(m) {
            (Some(b), n) if b.sample.hgv && b.sample.mph.is_some() => {
                let kept = n.is_some_and(|n| n.sample.hgv && n.sample.mph.is_some());
                (!kept).then(|| (was(n), b.reading()))
            }
            _ => None,
        }),
    );
    push(
        out,
        &AGENCY_DIFFERS,
        &id,
        runs(total, 0.1, |m| match at(m) {
            (Some(b), n) if b.agency() => {
                let gap = match (b.sample.mph, n.and_then(|n| n.sample.mph)) {
                    (Some(x), Some(y)) => (x - y).abs(),
                    _ => f64::INFINITY,
                };
                (gap >= 10.0).then(|| (was(n), b.reading()))
            }
            _ => None,
        }),
    );
    // Above the maximum of the state there and of the states 5 miles either
    // way: a state line in the map can sit a few miles off the real one.
    let over = |m: f64, n: &Posting| {
        [m - BOUNDARY_SLIP_MI, m, m + BOUNDARY_SLIP_MI]
            .iter()
            .all(|&x| above_max(&lv::state_at(new, x.clamp(0.0, total)), n))
    };
    push(
        out,
        &ABOVE_MAX,
        &id,
        runs(total, 0.1, |m| match at(m) {
            (b, Some(n)) if over(m, n) => Some((n.reading(), was(b))),
            _ => None,
        }),
    );
    push(
        out,
        &DROP_10,
        &id,
        runs(total, 0.5, |m| match at(m) {
            (Some(b), Some(n)) if lv::open_road(m, total) => match (b.sample.mph, n.sample.mph) {
                (Some(x), Some(y)) if x - y >= 10.0 => Some((n.reading(), b.reading())),
                _ => None,
            },
            _ => None,
        }),
    );
}

/// The lane rules on one leg.
pub fn lanes(base: Option<&Value>, new: &Value, out: &mut Vec<Flag>) {
    let id = lv::leg_id(new);
    let total = lv::miles(new);
    let nl = lv::lanes(new);
    let bl = base.map(lv::lanes).unwrap_or_default();
    let word = |n: Option<i64>| n.map_or_else(|| "no lane count".into(), |n| format!("{n} lanes"));
    if road_class(lv::highway(new)) == "interstate" {
        push(
            out,
            &ONE_LANE_INTERSTATE,
            &id,
            runs(total, 0.1, |m| {
                let (b, n) = (lv::lanes_at(&bl, m), lv::lanes_at(&nl, m));
                (n == Some(1) && b != Some(1)).then(|| ("1 lane".to_string(), word(b)))
            }),
        );
    }
    push(
        out,
        &LANE_DROP_2,
        &id,
        runs(total, 0.1, |m| {
            match (lv::lanes_at(&bl, m), lv::lanes_at(&nl, m)) {
                (Some(b), Some(n)) if b - n >= 2 => Some((word(Some(n)), word(Some(b)))),
                _ => None,
            }
        }),
    );
}

/// `(kind, value, unit word)` of a restriction record.
fn restriction(r: &Value) -> Option<(String, f64, &'static str)> {
    let kind = r.get("kind")?.as_str()?.to_string();
    if let Some(ft) = r.get("feet").and_then(Value::as_f64) {
        return Some((kind, ft, "ft"));
    }
    r.get("tons")
        .and_then(Value::as_f64)
        .map(|t| (kind, t, "tons"))
}

/// The lowest clearance and weight an Interstate can carry without closing
/// it to a legal truck.
pub const LEGAL_HEIGHT_FT: f64 = 13.5;
pub const LEGAL_WEIGHT_TONS: f64 = 40.0;

/// The truck restriction rule on one leg.
pub fn restrictions(base: Option<&Value>, new: &Value, out: &mut Vec<Flag>) {
    if road_class(lv::highway(new)) != "interstate" {
        return;
    }
    let id = lv::leg_id(new);
    let old: Vec<(f64, (String, f64, &str))> = base
        .map(|b| lv::corridor(b, "restrictions"))
        .unwrap_or(&[])
        .iter()
        .filter_map(|r| Some((r.get("at_mi")?.as_f64()?, restriction(r)?)))
        .collect();
    for r in lv::corridor(new, "restrictions") {
        let (Some(at), Some((kind, value, unit))) =
            (r.get("at_mi").and_then(Value::as_f64), restriction(r))
        else {
            continue;
        };
        let known = old
            .iter()
            .any(|(m, (k, v, _))| *k == kind && (m - at).abs() <= 0.3 && (v - value).abs() < 0.05);
        let closes = match unit {
            "ft" => value < LEGAL_HEIGHT_FT,
            _ => value < LEGAL_WEIGHT_TONS,
        };
        if !known && closes {
            out.push(Flag {
                rule: &RESTRICTION_ON_NN,
                leg: id.clone(),
                from_mi: at,
                to_mi: at,
                reading: format!("{} {value} {unit}", kind.replace('_', " ")),
                was: "none".into(),
            });
        }
    }
}

fn exit_key(x: &Value) -> Option<String> {
    x.get("exit_ref")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn signs(x: &Value) -> String {
    let text = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let dest: Vec<&str> = x
        .get("destinations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    format!("{} | {} | {}", text("name"), dest.join("; "), text("via"))
}

/// The exit, stop and name rules on one leg.
pub fn exits_stops_names(base: Option<&Value>, new: &Value, out: &mut Vec<Flag>) {
    let id = lv::leg_id(new);
    let Some(base) = base else {
        // A new leg: only the sayable check applies.
        for (at, what, name) in lv::spoken_names(new) {
            if !lv::sayable(&name) {
                out.push(name_flag(&id, at, what, &name));
            }
        }
        return;
    };
    let at_mi = |x: &Value| x.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
    let new_exits = lv::corridor(new, "interchanges");
    for x in lv::corridor(base, "interchanges") {
        let Some(key) = exit_key(x) else { continue };
        let matched = new_exits
            .iter()
            .filter(|n| exit_key(n).as_deref() == Some(&key) && (at_mi(n) - at_mi(x)).abs() <= 2.0)
            .min_by(|a, b| {
                (at_mi(a) - at_mi(x))
                    .abs()
                    .total_cmp(&(at_mi(b) - at_mi(x)).abs())
            });
        match matched {
            None => out.push(Flag {
                rule: &EXIT_GONE,
                leg: id.clone(),
                from_mi: at_mi(x),
                to_mi: at_mi(x),
                reading: "not found".into(),
                was: format!("exit {key}"),
            }),
            Some(n) if signs(n) != signs(x) => out.push(Flag {
                rule: &NAME_CHANGED,
                leg: id.clone(),
                from_mi: at_mi(n),
                to_mi: at_mi(n),
                reading: format!("exit {key}: {}", signs(n)),
                was: format!("exit {key}: {}", signs(x)),
            }),
            Some(_) => {}
        }
    }
    let marks = |leg: &Value| -> Vec<(f64, String, String)> {
        lv::corridor(leg, "landmarks")
            .iter()
            .filter_map(|l| {
                Some((
                    at_mi(l),
                    l.get("category")?.as_str()?.to_string(),
                    l.get("name")?.as_str()?.to_string(),
                ))
            })
            .collect()
    };
    let (old_marks, new_marks) = (marks(base), marks(new));
    for (at, cat, name) in &new_marks {
        let near = |m: &(f64, String, String)| m.1 == *cat && (m.0 - at).abs() <= 0.3;
        if old_marks.iter().any(|m| near(m) && m.2 == *name) {
            continue;
        }
        if let Some(old) = old_marks.iter().find(|m| near(m)) {
            out.push(Flag {
                rule: &NAME_CHANGED,
                leg: id.clone(),
                from_mi: *at,
                to_mi: *at,
                reading: format!("{cat}: {name}"),
                was: format!("{cat}: {}", old.2),
            });
        }
    }
    let stop_names = |leg: &Value| -> Vec<(f64, String)> {
        leg.get("stops")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| Some((at_mi(s), s.get("name")?.as_str()?.to_string())))
            .collect()
    };
    let now = stop_names(new);
    for (at, name) in stop_names(base) {
        if !now.iter().any(|(_, n)| *n == name) {
            out.push(Flag {
                rule: &STOP_GONE,
                leg: id.clone(),
                from_mi: at,
                to_mi: at,
                reading: "gone".into(),
                was: name,
            });
        }
    }
    let old_names: std::collections::HashSet<String> = lv::spoken_names(base)
        .into_iter()
        .map(|(_, _, n)| n)
        .collect();
    for (at, what, name) in lv::spoken_names(new) {
        if !old_names.contains(&name) && !lv::sayable(&name) {
            out.push(name_flag(&id, at, what, &name));
        }
    }
}

fn name_flag(leg: &str, at: f64, what: &str, name: &str) -> Flag {
    Flag {
        rule: &NAME_UNSAYABLE,
        leg: leg.to_string(),
        from_mi: at,
        to_mi: at,
        reading: format!("{what}: {name}"),
        was: String::new(),
    }
}
