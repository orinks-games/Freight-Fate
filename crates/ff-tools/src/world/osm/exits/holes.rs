//! Old exits the per-direction read left with no exit for one way of travel.
//!
//! The read takes each carriageway apart, so an old two-way record can come
//! back for one way only. Where the read cannot show that the exit is gone
//! for the other way, the old record stays for it (refresh gate plan, Part
//! 4: a reading that does not prove a change keeps the old value). A drop is
//! proven in two ways: the leg joins or leaves the road at that exit, or
//! the exit's number is on the other roadway only and nothing leaves the
//! driver's roadway near the old mile. Every other hole is written out for
//! `corrections/exits_kept.jsonl`, which puts the old record back for that
//! way until someone checks it.

use ff_core::data::pavement::Ways;

use super::discover::{Fate, Snapper, JOINS_HERE, MIN_EXIT_SPACING_MI, NEAR_LEG_END};
use super::record::{bare_ref, ways_of};
use super::sign_read::way_off_near;
use super::spacing::{same_base, serves_near};
use super::topo::Topo;
use crate::pyjson::{Object, Value};
use crate::world::osm::geo::LegLine;

/// How far from the old mile the driver's roadway is searched for a way
/// off. The director's rule, 2026-12-25.
pub const WAY_OFF_MI: f64 = 1.0;

pub const PROVEN_JOIN: &str = "the leg joins or leaves the road at this exit";
pub const PROVEN_OTHER_ROADWAY: &str =
    "the number is on the other roadway only, and no way leaves the driver's roadway within a mile";

/// One old exit with no exit for `ways` within two miles in the new read.
pub struct Hole {
    pub ways: Ways,
    pub at_mi: f64,
    pub record: Object,
    /// Why the drop stands, or None: the old record stays for that way.
    pub proof: Option<&'static str>,
}

/// The leg's view the hole test reads.
pub struct LegView<'a> {
    pub topo: &'a Topo,
    pub snapper: &'a Snapper<'a>,
    pub line: &'a LegLine,
    pub miles: f64,
    pub fates: &'a [Fate],
}

pub fn holes(old: &[Value], merged: &[Value], leg: &LegView) -> Vec<Hole> {
    let mut out = Vec::new();
    for o in old.iter().filter_map(Value::as_object) {
        let exit_ref = bare_ref(o);
        let Some(at_mi) = o.get("at_mi").and_then(Value::as_f64) else {
            continue;
        };
        if exit_ref.is_empty() {
            continue;
        }
        for (forward, ways) in [(true, Ways::Forward), (false, Ways::Reverse)] {
            if !ways_of(o).holds(forward) || serves_near(merged, ways, at_mi) {
                continue;
            }
            out.push(Hole {
                ways,
                at_mi,
                record: o.clone(),
                proof: proof(&exit_ref, at_mi, ways, leg),
            });
        }
    }
    out
}

fn proof(exit_ref: &str, at_mi: f64, ways: Ways, leg: &LegView) -> Option<&'static str> {
    let near = |f: &&Fate| {
        same_base(&f.exit_ref, exit_ref) && (f.at_mi - at_mi).abs() <= MIN_EXIT_SPACING_MI
    };
    let joins = at_mi < 1.0
        || at_mi > leg.miles - 1.0
        || leg
            .fates
            .iter()
            .filter(near)
            .any(|f| matches!(f.dropped, Some(JOINS_HERE) | Some(NEAR_LEG_END)));
    if joins {
        return Some(PROVEN_JOIN);
    }
    let other = match ways {
        Ways::Forward => Ways::Reverse,
        _ => Ways::Forward,
    };
    let numbered: Vec<&Fate> = leg.fates.iter().filter(near).collect();
    let only_other = !numbered.is_empty()
        && numbered.iter().all(|f| f.ways == Some(other))
        && !way_off_near(
            leg.topo,
            leg.snapper,
            leg.line,
            leg.miles,
            (at_mi, WAY_OFF_MI),
            ways,
        );
    only_other.then_some(PROVEN_OTHER_ROADWAY)
}
