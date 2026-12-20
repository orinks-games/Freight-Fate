//! `leg-lanes`: a leg's top-level `lanes` (per direction) and `divided`,
//! derived from the lane record along its road (`corridor.lane_segments`),
//! for every leg that touches Canada and every Alaska leg.
//!
//! In the lower 48 those two values come from HPMS. HPMS stops at the
//! border and leaves Alaska thin, so these legs kept a hand-set guess: the
//! Watson Lake legs in Yukon said two lanes each way on a two-lane road.
//! The lane record (OpenStreetMap `lanes` tags on the way the archived
//! route follows) covers them.
//!
//! The rule, written once here and in each leg's `lanes_source`:
//!
//! - Only miles that carry a reading count. Where the road has no `lanes`
//!   tag the lane record leaves a gap, and in a gap the game reads the very
//!   leg-level count this derives, so a gap may not vote for it.
//! - Each read stretch gives the lanes on the driver's side the way the game
//!   reads them (`LaneSegment::your_side` in ff-core): the tagged count on a
//!   oneway carriageway, the smaller side of a tagged split, else half the
//!   total, at least one.
//! - `lanes` is the median of those counts weighted by miles; `divided` is
//!   true when more than half the read miles are oneway carriageways.
//! - A leg whose read miles are under half its length keeps what it had: a
//!   leg-level value has to describe most of the leg it stands for. The run
//!   lists those legs.
//! - A road stored both ways is one road: the two legs are judged together.
//!   Their read miles are pooled for the read share and for `divided`, so
//!   both directions say the same; each keeps its own `lanes` (a carriageway
//!   can carry more lanes one way than the other) unless its own reading is
//!   too thin, when it takes the pooled count. Each leg's archived route
//!   follows its own carriageway, so on a road that is twinned for about
//!   half its length one direction could read divided and the other not.
//!
//! The run prints every leg whose values change, and each leg's gap share.
//! It never writes `corridor.lane_segments`.
//!
//! ```text
//! cargo tools leg-lanes [--only from:to;...] [--write]
//! ```

use crate::cli::{Args, Spec};
use crate::pyjson::Value;
use crate::util::Result;
use crate::world::layers::{leg_id, leg_miles, Only, Run};

const USAGE: &str = "usage: leg-lanes [--only from:to;from:to] [--write]";

/// The least share of a leg's miles that must carry a reading.
pub const MIN_READ_SHARE: f64 = 0.5;

const SOURCE: &str = "Derived from corridor.lane_segments (OpenStreetMap lanes tags on the \
                      road the archived route follows): lanes is the mile-weighted median of \
                      the lanes on the driver's side over the read miles only (oneway: the \
                      tagged count; two-way: the smaller tagged side, else half the total, at \
                      least 1); divided is true when more than half the read miles are oneway \
                      carriageways. Gaps with no lanes tag are left out. A road stored both \
                      ways is judged on both legs' read miles together: one divided value for \
                      both, and the pooled lanes where a leg's own reading covers under half \
                      of it.";

/// One read stretch: its miles, lanes on the driver's side, and whether it
/// is a oneway carriageway.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub miles: f64,
    pub your_side: i64,
    pub oneway: bool,
}

/// What a leg's lane record says, or None when it reads too little.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Derived {
    pub lanes: i64,
    pub divided: bool,
    pub read_share: f64,
}

/// Lanes on the driver's side of one lane-record entry, as ff-core's
/// `LaneSegment::your_side` reads it.
pub fn your_side(lanes: i64, forward: i64, backward: i64, oneway: bool) -> i64 {
    if oneway {
        return lanes;
    }
    let split = match (forward, backward) {
        (0, 0) => None,
        (f, 0) => Some((f, lanes - f)),
        (0, b) => Some((lanes - b, b)),
        (f, b) => Some((f, b)),
    };
    match split {
        Some((f, b)) => f.min(b).max(1),
        None => lanes.div_euclid(2).max(1),
    }
}

/// The leg-level values from its read stretches.
pub fn derive(stretches: &[Stretch], leg_miles: f64) -> Option<Derived> {
    let read: f64 = stretches.iter().map(|s| s.miles).sum();
    if leg_miles <= 0.0 || read <= 0.0 {
        return None;
    }
    let read_share = (read / leg_miles).min(1.0);
    if read_share < MIN_READ_SHARE {
        return None;
    }
    let mut by_lanes: Vec<_> = stretches.iter().map(|s| (s.your_side, s.miles)).collect();
    by_lanes.sort_by_key(|&(lanes, _)| lanes);
    let mut seen = 0.0;
    let mut lanes = by_lanes[0].0;
    for (l, m) in by_lanes {
        seen += m;
        lanes = l;
        if seen >= read / 2.0 {
            break;
        }
    }
    let oneway: f64 = stretches.iter().filter(|s| s.oneway).map(|s| s.miles).sum();
    Some(Derived {
        lanes: lanes.max(1),
        divided: oneway > read / 2.0,
        read_share,
    })
}

/// The leg-level values for one leg of a road that may also be stored the
/// other way (`partner`: that leg's read stretches and miles). Both legs of
/// a pair get the same `divided` and the same verdict on read share.
pub fn derive_pair(
    own: &[Stretch],
    own_miles: f64,
    partner: Option<(&[Stretch], f64)>,
) -> Option<Derived> {
    let Some((other, other_miles)) = partner else {
        return derive(own, own_miles);
    };
    let pooled: Vec<Stretch> = own.iter().chain(other).copied().collect();
    let both = derive(&pooled, own_miles + other_miles)?;
    let lanes = derive(own, own_miles).map_or(both.lanes, |d| d.lanes);
    Some(Derived {
        lanes,
        divided: both.divided,
        read_share: both.read_share,
    })
}

fn reverse_id(id: &str) -> String {
    let (a, b) = id.split_once(':').unwrap_or_default();
    format!("{b}:{a}")
}

fn stretches(leg: &Value) -> Vec<Stretch> {
    let int = |s: &Value, k: &str| s.get(k).and_then(Value::as_i64).unwrap_or(0);
    leg.get("corridor")
        .and_then(|c| c.get("lane_segments"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let start = s.get("start_mi").and_then(Value::as_f64)?;
            let end = s.get("end_mi").and_then(Value::as_f64)?;
            let lanes = int(s, "lanes");
            if end <= start || lanes <= 0 {
                return None;
            }
            let oneway = matches!(s.get("oneway"), Some(Value::Bool(true)));
            Some(Stretch {
                miles: end - start,
                your_side: your_side(
                    lanes,
                    int(s, "lanes_forward"),
                    int(s, "lanes_backward"),
                    oneway,
                ),
                oneway,
            })
        })
        .collect()
}

fn in_alaska(leg: &Value) -> bool {
    ["from", "to"].iter().any(|k| {
        leg.get(k)
            .map(Value::py_str)
            .is_some_and(|s| s.ends_with("_ak_us"))
    })
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["only"],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let world = run.world.clone();
    let in_scope =
        |leg: &Value| crate::world::country::leg_touches(&world, leg, "CA") || in_alaska(leg);
    // Every in-scope leg's reading, so a leg can be judged with its reverse
    // whatever `--only` names (`Only::wants` takes both directions anyway).
    let readings: std::collections::HashMap<String, (Vec<Stretch>, f64)> = world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|leg| in_scope(leg))
        .map(|leg| (leg_id(leg), (stretches(leg), leg_miles(leg))))
        .collect();
    let (mut changed, mut same, mut thin) = (0, 0, Vec::new());
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) || !in_scope(leg) {
            continue;
        }
        let miles = leg_miles(leg);
        let read = stretches(leg);
        let read_mi: f64 = read.iter().map(|s| s.miles).sum();
        let gap = if miles > 0.0 {
            (1.0 - read_mi / miles).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let partner = readings
            .get(&reverse_id(&id))
            .map(|(s, m)| (s.as_slice(), *m));
        let Some(d) = derive_pair(&read, miles, partner) else {
            thin.push(format!("{id} ({:.0}% gaps)", gap * 100.0));
            continue;
        };
        let old_lanes = leg.get("lanes").and_then(Value::as_i64);
        let old_divided = match leg.get("divided") {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        let Some(obj) = leg.as_object_mut() else {
            continue;
        };
        obj.insert("lanes", Value::Int(i128::from(d.lanes)));
        obj.insert("divided", Value::Bool(d.divided));
        obj.insert("lanes_source", Value::Str(SOURCE.to_string()));
        if old_lanes == Some(d.lanes) && old_divided == Some(d.divided) {
            same += 1;
            println!(
                "  {id}: {} each way, divided {} ({:.0}% gaps)",
                d.lanes,
                d.divided,
                gap * 100.0
            );
        } else {
            changed += 1;
            let was = |v: Option<String>| v.unwrap_or_else(|| "none".to_string());
            println!(
                "CHANGED {id}: lanes {} -> {}, divided {} -> {} ({:.0}% gaps)",
                was(old_lanes.map(|l| l.to_string())),
                d.lanes,
                was(old_divided.map(|b| b.to_string())),
                d.divided,
                gap * 100.0
            );
        }
    }
    println!(
        "{changed} legs changed, {same} the same, {} kept as they were (read under {:.0}% of the leg):",
        thin.len(),
        MIN_READ_SHARE * 100.0
    );
    for t in &thin {
        println!("  {t}");
    }
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(miles: f64, your_side: i64, oneway: bool) -> Stretch {
        Stretch {
            miles,
            your_side,
            oneway,
        }
    }

    #[test]
    fn a_two_lane_road_is_one_lane_each_way() {
        assert_eq!(your_side(2, 0, 0, false), 1);
        assert_eq!(your_side(3, 2, 0, false), 1);
        assert_eq!(your_side(2, 0, 0, true), 2);
        let d = derive(&[s(250.0, 1, false), s(10.0, 2, true)], 260.0).unwrap();
        assert_eq!((d.lanes, d.divided), (1, false));
    }

    #[test]
    fn gaps_do_not_vote_and_a_thin_record_derives_nothing() {
        // 40 read miles of a 100-mile leg: too little to stand for it.
        assert_eq!(derive(&[s(40.0, 2, true)], 100.0), None);
        // 60 read: the read miles decide, whatever the gaps hold.
        let d = derive(&[s(60.0, 2, true)], 100.0).unwrap();
        assert_eq!((d.lanes, d.divided), (2, true));
        assert!((d.read_share - 0.6).abs() < 1e-9);
    }

    #[test]
    fn the_median_is_weighted_by_miles() {
        let d = derive(&[s(30.0, 3, true), s(70.0, 2, true)], 100.0).unwrap();
        assert_eq!(d.lanes, 2);
        let d = derive(&[s(70.0, 3, true), s(30.0, 1, false)], 100.0).unwrap();
        assert_eq!((d.lanes, d.divided), (3, true));
    }

    #[test]
    fn both_directions_of_one_road_agree_on_divided() {
        // St. John's to Clarenville: each way reads the twinned miles on
        // its own carriageway, so one way lands just over half and the
        // other just under. Together they are one answer.
        let west = [s(45.9, 2, true), s(44.2, 1, false)];
        let east = [s(41.6, 2, true), s(44.1, 1, false)];
        assert!(derive(&west, 118.0).unwrap().divided);
        assert!(!derive(&east, 118.0).unwrap().divided);
        let w = derive_pair(&west, 118.0, Some((&east, 118.0))).unwrap();
        let e = derive_pair(&east, 118.0, Some((&west, 118.0))).unwrap();
        assert_eq!(w.divided, e.divided);
        assert!(!w.divided);
    }

    #[test]
    fn a_pair_keeps_each_way_s_own_lanes_unless_one_reads_too_little() {
        // Three lanes one way, four the other: each keeps its own.
        let a = derive_pair(&[s(10.0, 3, true)], 10.0, Some((&[s(10.0, 4, true)], 10.0)));
        assert_eq!(a.map(|d| (d.lanes, d.divided)), Some((3, true)));
        // One way read on 2 of 10 miles: too thin alone, so it takes the
        // pair's count and the pair's divided.
        let thin = derive_pair(&[s(2.0, 2, true)], 10.0, Some((&[s(9.0, 2, true)], 10.0)));
        assert_eq!(thin.map(|d| (d.lanes, d.divided)), Some((2, true)));
        // A pair that reads under half its miles together derives nothing.
        assert_eq!(
            derive_pair(&[s(2.0, 2, true)], 10.0, Some((&[s(3.0, 2, true)], 10.0))),
            None
        );
        // A leg stored one way only is judged alone.
        assert_eq!(
            derive_pair(&[s(6.0, 2, true)], 10.0, None),
            derive(&[s(6.0, 2, true)], 10.0)
        );
    }
}
