//! Which separation is kept where several records describe one place
//! where the road and a track cross.

use std::collections::{BTreeMap, BTreeSet};

use super::export::Confidence;
use super::matching::{CrossingOut, LegRail, RoadFit, SeparationOut, SAME_PLACE_MI};

/// Which source a separation's reading comes from: the federal inventory,
/// Locomotive's export, or the track's own bridge or tunnel.
fn source_of(id: &str) -> &str {
    id.split(':').next().unwrap_or_default()
}

/// The dataset a record came from, which is what a vote counts: two kinds
/// of record from one export are one source. `ovx` and `ovc` are both
/// Locomotive's export; a derived `d:<segment>` comes from its segment's
/// dataset, since the bridge or tunnel is that dataset's tag.
pub fn dataset_of(id: &str) -> &'static str {
    let id = id.strip_prefix("d:").unwrap_or(id);
    match source_of(id) {
        "fra" => "FRA crossing inventory",
        "tc" => "Transport Canada inventory",
        "narn" => "North American Rail Network",
        "a" => "assumed",
        p if p.starts_with("ov") => "Locomotive export",
        _ => "other",
    }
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
/// * An assumed which-on-top (`separated_unknown`) gives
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
            .entry(dataset_of(&s.id))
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

/// Two records at one place: one carriageway's record and the other's, or
/// a separation and a crossing that disagree. The second of two crossings
/// is dropped. Where a read separation and a crossing of the SAME track
/// disagree, the crossing is dropped and listed as a conflict, since a
/// train on a bridge cannot block the road; a separation of another track
/// leaves the crossing standing.
/// Which of two records at one place is kept: lowest first. Between two
/// counted road rows, the one nearer the leg's line, on the road the line
/// drives (director, 2026-12-30: Kenosha keeps 56th Street, 1 m from the
/// line, over 22nd Avenue, 25 m). `rows` gives each record's distance.
pub fn place_rank(c: &CrossingOut, rows: &[super::matching::Row]) -> (bool, bool, bool, bool, u64) {
    let off = rows
        .iter()
        .find(|r| r.id == c.id && r.verdict == "crossing")
        .map_or(0.0, |r| r.off_m);
    (
        c.other_carriageway,
        c.weak.is_some(),
        c.line.day + c.line.night <= 0.0,
        is_path(&c.road),
        (off * 10.0).round() as u64,
    )
}

/// A row that names a ramp ("Off Ramp - Hwy 15") where the leg's line
/// follows no ramp way: the place it matched is named by a row on the
/// carriageway there instead (director, 2026-12-31, Moncton tc:49386
/// against tc:779262).
pub fn ramp_off_its_ramp(c: &CrossingOut, across: &[super::across::AcrossPlace]) -> bool {
    let ramp = c
        .road
        .to_uppercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|w| w == "RAMP");
    ramp && !super::across::place_at(across, c.line.probe, super::osm_state::NODE_AT_RECORD_M)
        .is_some_and(|p| p.ways.iter().any(|w| w.highway.ends_with("_link")))
}

/// A record's road is a path for bikes or people on foot ("BKWY / LAKE
/// MONONA BIKEWAY").
pub fn is_path(road: &str) -> bool {
    road.to_uppercase()
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|w| {
            matches!(
                w,
                "BKWY" | "BIKEWAY" | "BIKE" | "PATH" | "PED" | "PEDESTRIAN" | "GREENWAY"
            )
        })
}

/// The road a record's row names, or "" when it has none.
fn road_of<'a>(rows: &'a [super::matching::Row], id: &str) -> &'a str {
    rows.iter()
        .find(|r| r.id == id)
        .map_or("", |r| r.road.as_str())
}

/// Whether two records' roads ("LOCAL / HYANNIS-BARNSTABLE ROAD") share a
/// part that names a road: a route ref in both, or the same folded name.
/// Placeholder parts ("TBD", "LOCAL", "CITY") name nothing.
pub fn names_same_road(a: &str, b: &str) -> bool {
    fn parts(t: &str) -> Vec<&str> {
        t.split('/')
            .map(str::trim)
            .filter(|p| {
                let f = super::roads::fold_name(p);
                !super::roads::is_placeholder(p)
                    && !matches!(
                        f.as_str(),
                        "LOCAL" | "LOCAL ST" | "LOCAL RURAL" | "CITY" | "MC URBAN"
                    )
            })
            .collect()
    }
    // Directions are left out: "STATE ST" and "N STATE ST" are one road
    // (Marion, fra:262077K over fra:262076D).
    fn bare(t: &str) -> String {
        super::roads::fold_name(t)
            .split(' ')
            .filter(|w| !matches!(*w, "N" | "S" | "E" | "W" | "NE" | "NW" | "SE" | "SW"))
            .collect::<Vec<_>>()
            .join(" ")
    }
    let (pa, pb) = (parts(a), parts(b));
    pa.iter().any(|x| {
        let (fx, rx) = (bare(x), super::roads::parse_refs(x));
        pb.iter()
            .any(|y| fx == bare(y) || !rx.is_disjoint(&super::roads::parse_refs(y)))
    })
}

/// The place where the leg's line follows, within
/// [`super::follow::NODE_LINE_M`], the way through this row's own level
/// crossing node (within [`super::weak::MAP_ROW_NODE_M`] of the row), and
/// the place decides at grade with the leg's way list
/// ([`super::across::AcrossPlace::decide`]).
pub fn node_way_place<'a>(
    across: &'a [super::across::AcrossPlace],
    c: &CrossingOut,
) -> Option<&'a super::across::AcrossPlace> {
    super::across::place_at(across, c.line.probe, super::weak::MAP_ROW_NODE_M).filter(|p| {
        p.decide() == super::across::Decision::AtGrade
            && p.line_m <= super::follow::NODE_LINE_M
            && p.node_way().is_some()
    })
}

pub fn resolve_same_place(out: &mut LegRail, across: &[super::across::AcrossPlace]) {
    out.crossings
        .sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    // A record on this carriageway is kept before one by the other, a text
    // match before a row left for the map's test (`weak.rs`), and a counted
    // row on a road before one with no trains or on a path (director,
    // 2026-12-30: Mansfield, Madison).
    let rows = out.rows.clone();
    out.crossings.sort_by_key(|c| place_rank(c, &rows));
    let mut kept: Vec<CrossingOut> = Vec::new();
    for c in std::mem::take(&mut out.crossings) {
        // Two rows left for the map's test are both kept: the test decides,
        // and `weak::settle` settles the place among those that pass.
        let same = kept.iter().position(|k| {
            (k.at_mi - c.at_mi).abs() < SAME_PLACE_MI && !(k.weak.is_some() && c.weak.is_some())
        });
        // The ramp row matched the place; the carriageway row on its track
        // names it, and the ramp row is left off.
        if let Some(i) = same.filter(|&i| {
            let k = &kept[i];
            ramp_off_its_ramp(k, across)
                && !ramp_off_its_ramp(&c, across)
                && !c.other_carriageway
                && k.weak.is_none()
                && c.line.track == k.line.track
                && c.line.day + c.line.night > 0.0
        }) {
            let ramp = kept[i].clone();
            let mut named = c;
            named.at_mi = ramp.at_mi;
            named.weak = None;
            named.matched = format!(
                "the carriageway's row at the place the ramp row {} matched ({})",
                ramp.id, ramp.matched
            );
            for row in out.rows.iter_mut() {
                if row.id == ramp.id && row.verdict == "crossing" {
                    row.verdict = "left off";
                    row.reason = format!(
                        "same place as {}: a ramp row where the leg follows no ramp",
                        named.id
                    );
                } else if row.id == named.id {
                    row.verdict = "crossing";
                    row.reason = named.matched.clone();
                }
            }
            kept[i] = named;
            continue;
        }
        let reason = if let Some(k) = same.map(|i| &kept[i]) {
            Some(format!("same place as {}", k.id))
        } else {
            // A separation whose which-on-top is assumed proves nothing
            // about a crossing at the same place.
            // Only a separation of the same track: a bridge over another
            // line beside the crossing says nothing about it.
            // A separation that names another road, neither the leg's
            // nor the row's, says nothing about this crossing (director,
            // 2026-12-30: Barnstable's Hyannis Road, fra:536713R, against
            // a farm road bridge 44 m off, fra:536709B).
            let row_road = road_of(&out.rows, &c.id);
            // Where the leg's line follows the way through the row's own
            // level crossing node, that way is the leg's road, and a
            // separation of another way says nothing (director,
            // 2026-12-30: the I-35 frontage at Austin, fra:765743N).
            let on_node_way = node_way_place(across, &c).is_some();
            out.separations
                .iter()
                .filter(|s| s.kind != Confidence::Assumed && s.line.track == c.line.track)
                .filter(|s| {
                    s.road != RoadFit::Other || names_same_road(road_of(&out.rows, &s.id), row_road)
                })
                .filter(|_| !on_node_way)
                .find(|s| (s.at_mi - c.at_mi).abs() < SAME_PLACE_MI)
                .map(|s| {
                    format!(
                        "conflict: disagrees with {}, which says the road and this track are \
                         separated; nothing blocks here",
                        s.id
                    )
                })
        };
        match reason {
            Some(r) => {
                if let Some(row) = out.rows.iter_mut().find(|row| row.id == c.id) {
                    row.verdict = if r.starts_with("conflict") {
                        "conflict"
                    } else {
                        "left off"
                    };
                    row.reason = r;
                }
            }
            None => kept.push(c),
        }
    }
    out.crossings = kept;
    let mut all = std::mem::take(&mut out.separations);
    all.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    // Separations at one place, chained by SAME_PLACE_MI.
    let mut groups: Vec<Vec<SeparationOut>> = Vec::new();
    for s in all {
        match groups.last_mut() {
            Some(g) if g.iter().any(|k| (k.at_mi - s.at_mi).abs() < SAME_PLACE_MI) => g.push(s),
            _ => groups.push(vec![s]),
        }
    }
    let mut seps: Vec<SeparationOut> = Vec::new();
    for group in groups {
        let (kept, notes) = settle_place(group);
        for (id, verdict, reason) in notes {
            if let Some(row) = out.rows.iter_mut().find(|row| row.id == id) {
                row.verdict = verdict;
                row.reason = reason;
            }
        }
        seps.extend(kept);
    }
    seps.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    out.separations = seps;
}
