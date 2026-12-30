//! Which separation is kept where several records describe one place
//! where the road and a track cross.

use std::collections::{BTreeMap, BTreeSet};

use super::export::Confidence;
use super::matching::{RoadFit, SeparationOut};

/// Which source a separation's reading comes from: the federal inventory,
/// Locomotive's export, or the track's own bridge or tunnel.
fn source_of(id: &str) -> &str {
    id.split(':').next().unwrap_or_default()
}

/// The order a source's record is kept in when readings agree, or kept as
/// assumed when they do not: a survey first, then a map record, then a
/// structure. Never the id.
fn source_rank(id: &str) -> u8 {
    match source_of(id) {
        "fra" | "tc" => 0,
        "ovx" | "ovc" => 1,
        _ => 2,
    }
}

type Note = (String, &'static str, String);

/// One place's separations: which one is kept, and why the rest are not.
///
/// * A record naming another road gives way to one naming the leg's road.
/// * An assumed which-on-top (`separated_unknown`, the `a:` guess) gives
///   way to any reading.
/// * Readings that agree keep one record.
/// * Readings that disagree are settled by the sources: the side two or
///   more sources take wins over a side one source takes. With no such
///   side, one record is kept with its which-on-top ASSUMED and the
///   conflict named.
pub fn settle_place(group: Vec<SeparationOut>) -> (Vec<SeparationOut>, Vec<Note>) {
    let mut notes: Vec<Note> = Vec::new();
    let on_leg = group
        .iter()
        .any(|s| s.road == RoadFit::Leg && s.kind != Confidence::Assumed);
    let leg_road = group
        .iter()
        .find(|s| s.road == RoadFit::Leg && s.kind != Confidence::Assumed)
        .map(|s| s.id.clone())
        .unwrap_or_default();
    let mut readings: Vec<SeparationOut> = Vec::new();
    let mut assumed: Vec<SeparationOut> = Vec::new();
    for s in group {
        if on_leg && s.road == RoadFit::Other {
            notes.push((
                s.id.clone(),
                "left off",
                format!("names another road; {leg_road} names the leg's road"),
            ));
        } else if s.kind == Confidence::Assumed {
            assumed.push(s);
        } else {
            readings.push(s);
        }
    }
    if readings.is_empty() {
        // Only assumed which-on-top here: keep one.
        assumed.sort_by(|a, b| {
            source_rank(&a.id)
                .cmp(&source_rank(&b.id))
                .then(a.off_m.total_cmp(&b.off_m))
        });
        let mut it = assumed.into_iter();
        let first = it.next();
        for s in it {
            notes.push((s.id, "left off", "same place as another separation".into()));
        }
        return (first.into_iter().collect(), notes);
    }
    for s in assumed {
        notes.push((s.id, "left off", "same place as another separation".into()));
    }
    readings.sort_by(|a, b| {
        source_rank(&a.id)
            .cmp(&source_rank(&b.id))
            .then(a.off_m.total_cmp(&b.off_m))
    });
    // Each source's side; a source split within itself takes no side.
    let mut sides: BTreeMap<&str, BTreeSet<bool>> = BTreeMap::new();
    for s in &readings {
        sides
            .entry(source_of(&s.id))
            .or_default()
            .insert(s.rail_over);
    }
    let votes = |over: bool| {
        sides
            .values()
            .filter(|v| v.len() == 1 && v.contains(&over))
            .count()
    };
    let (over, under) = (votes(true), votes(false));
    let all_agree = readings
        .iter()
        .all(|s| s.rail_over == readings[0].rail_over);
    let winner = if all_agree {
        Some(readings[0].rail_over)
    } else if over >= 2 && over > under {
        Some(true)
    } else if under >= 2 && under > over {
        Some(false)
    } else {
        None
    };
    let mut it = readings.into_iter();
    let names: Vec<String>;
    match winner {
        Some(side) => {
            let (mut win, lose): (Vec<_>, Vec<_>) = it.partition(|s| s.rail_over == side);
            let keep = win.remove(0);
            for s in win {
                notes.push((s.id, "left off", "same place as another separation".into()));
            }
            for s in lose {
                notes.push((
                    s.id,
                    "conflict",
                    format!(
                        "conflict: disagrees with {} on which is on top, and the other \
                         sources here agree with {}; {} kept",
                        keep.id, keep.id, keep.id
                    ),
                ));
            }
            (vec![keep], notes)
        }
        None => {
            let mut keep = it.next().expect("readings is not empty");
            let rest: Vec<SeparationOut> = it.collect();
            names = rest.iter().map(|s| s.id.clone()).collect();
            for s in rest {
                notes.push((
                    s.id,
                    "conflict",
                    format!(
                        "conflict: disagrees with {} on which is on top, and no third \
                         reading settles it; which is on top is stored as assumed",
                        keep.id
                    ),
                ));
            }
            keep.kind = Confidence::Assumed;
            notes.push((
                keep.id.clone(),
                "separation",
                format!(
                    "conflict: disagrees with {} on which is on top, and no third reading \
                     settles it; kept with which is on top assumed",
                    names.join(", ")
                ),
            ));
            (vec![keep], notes)
        }
    }
}
