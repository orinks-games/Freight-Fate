//! The gate's flag rules (refresh gate plan, Part 3), each comparing one
//! leg as the refresh left it with the same leg before.
//!
//! A flag is about a change: a reading the last map did not hold.
//!
//! A posting above the state's or province's highest legal limit is not a
//! rule here. Speed limit stage 3 builds that screen, with a cited table and
//! a count that may not rise, as an `ff-core` test; the refresh runs it with
//! the other baselines (see `GATE_TESTS` in the module above).
//!
//! Two kinds of rule. A **blocking** rule fails the run until its flag is
//! resolved. A **report-only** rule lists what it would flag and fails
//! nothing: its bar is not calibrated yet, and the first three refreshes
//! set it (the 10 mph drop, the two-lane drop and the layer change share).

use ff_core::data::grades::road_class;
use ff_core::data::pavement::Ways;
use ff_core::data::world_models::LaneSegment;
use serde_json::Value;

use super::legview::{self as lv, Posting};
use crate::world::osm::exits::discover::one_letter_apart;
use crate::world::osm::exits::sign_text::place_key;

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
pub const LIMIT_RAISED: Rule = Rule {
    name: "limit-raised",
    layer: "speed-limits",
    blocking: true,
    says: "A posted limit that rises: by 10 mph or more over a quarter mile or more, or by any \
           amount over a mile or more. One flag per continuous rising stretch.",
    bar: "A hard rule from the plan: no limit goes up on a guess. A confirmation needs the \
          owning agency; a rejection needs the old limit pinned in speed_limits.jsonl.",
};
/// The shortest stretch a rise of [`RISE_BIG_MPH`] or more is flagged on.
pub const RISE_BIG_MIN_MI: f64 = 0.25;
pub const RISE_BIG_MPH: f64 = 10.0;
/// The shortest stretch any rise is flagged on.
pub const RISE_ANY_MIN_MI: f64 = 1.0;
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
pub const EXIT_RENUMBERED: Rule = Rule {
    name: "exit-renumbered",
    layer: "exits",
    blocking: true,
    says: "A numbered exit the map had now carries another letter or list of the same number \
           (194 to 194A), within 2 miles.",
    bar: "A hard rule from the plan: a number change is checked like a lost exit.",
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
pub const NAME_RESPELLED: Rule = Rule {
    name: "name-respelled",
    layer: "names",
    blocking: false,
    says: "An exit's signs, or a landmark at the same place, are spelled differently but say \
           the same words: only capitals, punctuation, spacing, \"St.\" for \"Saint\" or a \
           place written twice changed.",
    bar: "Report only: no agency can be asked about a spelling, and the words a player \
          hears do not change. The fold is the exit tools' own (`place_key`).",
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
    &LIMIT_RAISED,
    &DROP_10,
    &ONE_LANE_INTERSTATE,
    &LANE_DROP_2,
    &RESTRICTION_ON_NN,
    &EXIT_GONE,
    &EXIT_RENUMBERED,
    &STOP_GONE,
    &NAME_CHANGED,
    &NAME_RESPELLED,
    &NAME_UNSAYABLE,
];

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
    /// The exit number, when the flag is about one exit's signs or the
    /// exit itself. A pin from the exit sign ledger covers only its exit.
    pub exit: Option<String>,
    /// An exit flag where the base record carries no `ways` (signed both
    /// ways, read before the carriageways were read apart) and the leg now
    /// has directed records: the change is the read's method, not the
    /// map's. A method-change record can speak for these alone.
    pub first_directed: bool,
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
                exit: None,
                first_directed: false,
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
    limit_raised(total, &at, &id, out);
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

/// The rising stretches of one leg: each continuous run of samples where
/// the new posting is higher than the old, kept when it rises by
/// [`RISE_BIG_MPH`] somewhere over [`RISE_BIG_MIN_MI`], or runs
/// [`RISE_ANY_MIN_MI`]. The reading lists the new limits along it in order,
/// and `was` the old ones.
fn limit_raised<'a>(
    total: f64,
    at: &impl Fn(f64) -> (Option<&'a Posting>, Option<&'a Posting>),
    id: &str,
    out: &mut Vec<Flag>,
) {
    let rise = |m: f64| match at(m) {
        (Some(b), Some(n)) => match (b.sample.mph, n.sample.mph) {
            (Some(x), Some(y)) if y > x => Some(y - x),
            _ => None,
        },
        _ => None,
    };
    for (from_mi, to_mi, _, _) in runs(total, RISE_BIG_MIN_MI, |m| {
        rise(m).map(|_| (String::new(), String::new()))
    }) {
        let inside: Vec<f64> = lv::samples(total)
            .filter(|m| *m >= from_mi - 1e-9 && *m <= to_mi + 1e-9)
            .collect();
        let biggest = inside.iter().filter_map(|m| rise(*m)).fold(0.0, f64::max);
        if biggest < RISE_BIG_MPH && to_mi - from_mi < RISE_ANY_MIN_MI - 1e-9 {
            continue;
        }
        let mut new_values: Vec<String> = Vec::new();
        let mut old_values: Vec<String> = Vec::new();
        for m in &inside {
            if let (Some(b), Some(n)) = at(*m) {
                if !new_values.contains(&n.reading()) {
                    new_values.push(n.reading());
                }
                if !old_values.contains(&b.reading()) {
                    old_values.push(b.reading());
                }
            }
        }
        out.push(Flag {
            exit: None,
            first_directed: false,
            rule: &LIMIT_RAISED,
            leg: id.to_string(),
            from_mi,
            to_mi,
            reading: new_values.join(", "),
            was: old_values.join(", "),
        });
    }
}

/// The lane rules on one leg, read as the game plays them in each
/// direction: a split stored in the leg's direction gives each side its own
/// count, so a street with two lanes one way and one the other is a one-lane
/// read only driven back.
pub fn lanes(base: Option<&Value>, new: &Value, out: &mut Vec<Flag>) {
    let id = lv::leg_id(new);
    let total = lv::miles(new);
    let nl = lv::lanes(new);
    let bl = base.map(lv::lanes).unwrap_or_default();
    let word = |n: Option<i64>| n.map_or_else(|| "no lane count".into(), |n| format!("{n} lanes"));
    for forward in [true, false] {
        let way = if forward { "" } else { ", driven back" };
        // Driven back, a mile where both reads are the forward ones (a
        // divided carriageway, an even split) was judged already.
        let at = |pieces: &[LaneSegment], m: f64| {
            let same = lv::lanes_at(&bl, m).0 == lv::lanes_at(&bl, m).1
                && lv::lanes_at(&nl, m).0 == lv::lanes_at(&nl, m).1;
            if forward || !same {
                lv::lanes_toward(pieces, m, forward)
            } else {
                None
            }
        };
        if road_class(lv::highway(new)) == "interstate" {
            push(
                out,
                &ONE_LANE_INTERSTATE,
                &id,
                runs(total, 0.1, |m| {
                    let (b, n) = (at(&bl, m), at(&nl, m));
                    (n == Some(1) && b != Some(1)).then(|| (format!("1 lane{way}"), word(b)))
                }),
            );
        }
        push(
            out,
            &LANE_DROP_2,
            &id,
            runs(total, 0.1, |m| match (at(&bl, m), at(&nl, m)) {
                (Some(b), Some(n)) if b - n >= 2 => {
                    Some((format!("{}{way}", word(Some(n))), word(Some(b))))
                }
                _ => None,
            }),
        );
    }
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
                exit: None,
                first_directed: false,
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

fn exit_ways(x: &Value) -> Ways {
    x.get("ways")
        .and_then(Value::as_str)
        .and_then(Ways::from_name)
        .unwrap_or_default()
}

fn exit_key(x: &Value) -> Option<String> {
    x.get("exit_ref")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Whether a record carries exit number `key`: as its whole number, or as
/// one of a junction's listed numbers ("877;876" on I-10 by Beaumont is
/// still exit 877).
fn same_exit(x: &Value, key: &str) -> bool {
    exit_key(x).is_some_and(|k| k == key || k.split(';').any(|p| p.trim() == key))
}

/// Whether a record carries another form of exit number `key`: the same
/// number with other letters, or in a list ("194A" or "426;428" for 194 and
/// 426).
fn same_base(x: &Value, key: &str) -> bool {
    let bases = |r: &str| -> Vec<String> {
        r.split(';')
            .map(|p| {
                p.trim()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|n| !n.is_empty())
            .collect()
    };
    let want = bases(key);
    exit_key(x).is_some_and(|k| bases(&k).iter().any(|b| want.contains(b)))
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

/// Whether two readings of one exit's signs say the same words: the name
/// and the road fold the same (`place_key`), every new place is one of the
/// old places, and every old place the new sign lacks was a duplicate of
/// one it kept: the same words, or one letter apart the way the exit tools
/// merge two spellings ("Highstown" beside "Hightstown"). A place dropped
/// outright ("Hartford" off a New Haven sign) is a change.
fn same_sign_words(old: &Value, new: &Value) -> bool {
    let text = |x: &Value, k: &str| place_key(x.get(k).and_then(Value::as_str).unwrap_or(""));
    let places = |x: &Value| -> Vec<String> {
        x.get("destinations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(place_key)
            .filter(|p| !p.is_empty())
            .collect()
    };
    let (was, now) = (places(old), places(new));
    text(old, "name") == text(new, "name")
        && text(old, "via") == text(new, "via")
        && now.iter().all(|p| was.contains(p))
        && was
            .iter()
            .all(|p| now.contains(p) || now.iter().any(|q| one_letter_apart(p, q)))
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
    let base_exits = lv::corridor(base, "interchanges");
    // The first per-way read of this leg: the base carries no `ways` at
    // all and the refresh does. A leg already read by way never qualifies
    // again, so a monthly run's flags stay its own.
    let first_read = !base_exits.iter().any(|x| x.get("ways").is_some());
    let directed = first_read && new_exits.iter().any(|n| n.get("ways").is_some());
    for x in base_exits {
        let Some(key) = exit_key(x) else { continue };
        // Matched by way of travel: an exit signed both ways (as every exit
        // was before the carriageways were read apart) is checked against
        // the leg's own direction, the sign it was read and pinned for. The
        // drive back's records have no base to check against.
        let ways = exit_ways(x);
        let side = if ways == Ways::Both {
            Ways::Forward
        } else {
            ways
        };
        let matched = new_exits
            .iter()
            .filter(|n| same_exit(n, &key) && (at_mi(n) - at_mi(x)).abs() <= 2.0)
            .filter(|n| matches!(exit_ways(n), Ways::Both) || exit_ways(n) == side)
            .min_by(|a, b| {
                (at_mi(a) - at_mi(x))
                    .abs()
                    .total_cmp(&(at_mi(b) - at_mi(x)).abs())
            });
        let first_directed = x.get("ways").is_none() && directed;
        let renumbered = || {
            new_exits
                .iter()
                .filter(|n| same_base(n, &key) && (at_mi(n) - at_mi(x)).abs() <= 2.0)
                .filter(|n| matches!(exit_ways(n), Ways::Both) || exit_ways(n) == side)
                .min_by(|a, b| {
                    (at_mi(a) - at_mi(x))
                        .abs()
                        .total_cmp(&(at_mi(b) - at_mi(x)).abs())
                })
        };
        match matched {
            None if renumbered().is_some() => {
                let n = renumbered().unwrap_or(x);
                out.push(Flag {
                    exit: Some(key.clone()),
                    first_directed: first_read
                        && x.get("ways").is_none()
                        && n.get("ways").is_some(),
                    rule: &EXIT_RENUMBERED,
                    leg: id.clone(),
                    from_mi: at_mi(n),
                    to_mi: at_mi(n),
                    reading: format!("exit {}", exit_key(n).unwrap_or_default()),
                    was: format!("exit {key}"),
                });
            }
            None => out.push(Flag {
                exit: Some(key.clone()),
                first_directed,
                rule: &EXIT_GONE,
                leg: id.clone(),
                from_mi: at_mi(x),
                to_mi: at_mi(x),
                reading: "not found".into(),
                was: format!("exit {key}"),
            }),
            Some(n) if signs(n) != signs(x) => out.push(Flag {
                exit: Some(key.clone()),
                first_directed: first_read && x.get("ways").is_none() && n.get("ways").is_some(),
                rule: if same_sign_words(x, n) {
                    &NAME_RESPELLED
                } else {
                    &NAME_CHANGED
                },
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
                exit: None,
                first_directed: false,
                rule: if place_key(&old.2) == place_key(name) {
                    &NAME_RESPELLED
                } else {
                    &NAME_CHANGED
                },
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
                exit: None,
                first_directed: false,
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
        exit: None,
        first_directed: false,
        rule: &NAME_UNSAYABLE,
        leg: leg.to_string(),
        from_mi: at,
        to_mi: at,
        reading: format!("{what}: {name}"),
        was: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_number_is_still_that_exit() {
        let exit = |r: &str| serde_json::json!({ "exit_ref": r });
        assert!(same_exit(&exit("877"), "877"));
        assert!(same_exit(&exit("877;876"), "877"));
        assert!(!same_exit(&exit("8770"), "877"));
        assert!(!same_exit(&exit(""), "877"));
        assert!(same_base(&exit("194A"), "194"));
        assert!(same_base(&exit("426;428"), "426"));
        assert!(!same_base(&exit("19"), "194"));
    }
}
