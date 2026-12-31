//! How `rail-layer` writes a leg's railways: the stored `corridor.rail`
//! value and the table row of every record. Split from `layer.rs` to keep
//! each file under 1000 lines; `layer` re-exports every item.

use super::export::Confidence;
use super::matching::{BesideOut, CrossingOut, LegRail, LineOut, SeparationOut};
use crate::pyjson::{Object, Value};
use crate::world::layers::round;

/// A line's facts in one compact string, the way `corridor.pavement`
/// writes its runs: `"<segment> <traffic> tracks=N day=D night=N
/// trains=<kind> mph=S speed=<kind> [op=<operator>]"`.
pub fn line_text(l: &LineOut) -> String {
    let mut t = format!(
        "{} {} tracks={} day={} night={} trains={} mph={} speed={}",
        l.segment,
        l.traffic,
        l.tracks,
        num(l.day),
        num(l.night),
        l.trains_kind.name(),
        num(l.speed_mph),
        l.speed_kind.name()
    );
    if let Some(p) = l.passenger {
        t.push_str(&format!(
            " passenger={} passenger_kind={}",
            num(p),
            l.passenger_kind.name()
        ));
    }
    if let Some(k) = l.split_kind.filter(|k| *k != l.trains_kind) {
        t.push_str(&format!(" split={}", k.name()));
    }
    if let Some(c) = &l.traffic_conflict {
        t.push_str(&format!(" traffic_conflict={c}"));
    }
    if l.traffic_kind != Confidence::Read {
        t.push_str(&format!(" traffic_kind={}", l.traffic_kind.name()));
    }
    if let Some(c) = &l.traffic_confidence {
        t.push_str(&format!(" traffic_confidence={c}"));
    }
    if let Some(c) = &l.conflict {
        t.push_str(&format!(" conflict={c}"));
    }
    if !l.operator.is_empty() && !l.operator.contains(char::is_whitespace) {
        t.push_str(&format!(" op={}", l.operator));
    }
    t
}

fn line_value(l: &LineOut) -> Value {
    Value::from(line_text(l))
}

fn crossing_value(c: &CrossingOut) -> Value {
    let mut o = Object::new();
    o.insert("at_mi", Value::from(round(c.at_mi, 2)));
    o.insert("id", Value::from(c.id.as_str()));
    o.insert("warning", Value::from(c.warning));
    o.insert("horn", Value::from(c.horn));
    o.insert("angle_deg", Value::from(c.angle_deg));
    o.insert("road", Value::from(c.road.as_str()));
    o.insert("line", line_value(&c.line));
    o.insert("matched", Value::from(c.matched.as_str()));
    if let Some(why) = &c.conflict {
        o.insert("conflict", Value::from(why.as_str()));
    }
    Value::Object(o)
}

/// A separation in one string: `"<at_mi> <id> over|under <angle_deg>
/// <line>"`. There are many, and each says little.
fn separation_value(s: &SeparationOut) -> Value {
    Value::from(format!(
        "{} {} {} {} {}",
        num(round(s.at_mi, 2)),
        s.id,
        if s.rail_over { "over" } else { "under" },
        num(s.angle_deg),
        line_text(&s.line)
    ))
}

/// `"<from_mi> <to_mi> left|right <offset_ft> | <line> | <side crossings>"`:
/// one string, since a stretch is the layer's commonest record (the size
/// budget). Each side crossing is `"<at_mi> <warning> <horn>"`, joined by
/// `"; "`; the last part is left out when there are none.
fn beside_value(b: &BesideOut) -> Value {
    let sides: Vec<String> = b
        .side_crossings
        .iter()
        .map(|s| format!("{} {} {}", num(s.at_mi), s.warning, s.horn))
        .collect();
    let mut t = format!(
        "{} {} {} {} | {}",
        num(b.from_mi),
        num(b.to_mi),
        if b.left { "left" } else { "right" },
        num(b.offset_ft),
        line_text(&b.line)
    );
    if !sides.is_empty() {
        t.push_str(" | ");
        t.push_str(&sides.join("; "));
    }
    Value::from(t)
}

/// A number as short as it reads: `21`, not `21.0`.
fn num(x: f64) -> String {
    let t = crate::pyjson::float_repr(x);
    t.strip_suffix(".0").map(String::from).unwrap_or(t)
}

/// The `corridor.rail` object for one leg's result.
pub fn rail_value(r: &LegRail, regions: &str) -> Value {
    let mut o = Object::new();
    let list = |v: Vec<Value>| Value::from(v);
    if !r.crossings.is_empty() {
        o.insert(
            "crossings",
            list(r.crossings.iter().map(crossing_value).collect()),
        );
    }
    if !r.separations.is_empty() {
        o.insert(
            "separations",
            list(r.separations.iter().map(separation_value).collect()),
        );
    }
    if !r.beside.is_empty() {
        o.insert("beside", list(r.beside.iter().map(beside_value).collect()));
    }
    o.insert("export", Value::from(regions));
    o.insert("source", Value::from(RAIL_SOURCE_SHORT));
    Value::Object(o)
}

/// One note for every leg's layer, so each record need not carry its own.
pub const RAIL_SOURCE: &str = "cargo tools rail-layer over the rail export named in `export`. \
     READ from each record: position (at grade, track over, track under), road, warning devices, \
     horn rule, and the crossing's train counts and timetable speed where it states them. \
     DERIVED: at_mi and angle_deg, where the record's track crosses the leg's archived road \
     (within 60 m of the record's point); a stretch beside the road, where a main or branch \
     line runs within 800 m of the road and within 30 degrees of its heading for 0.5 mi or \
     more (offset is the median). Each line's trains_kind and speed_kind say read, derived \
     or assumed; traffic_kind, where present, says how the traffic word is known (a map \
     tag is assumed). A crossing at grade is attached only where the record's road is the \
     leg's road at that mile; `matched` says how. From an export with no over or under \
     records (ff-rail-export), a place where the lines cross with no level crossing is a \
     separation, `d:`, only where the track's bridge or tunnel says which is on top \
     (derived); with neither, nothing is attached. A grade-separated federal row reporting 0 \
     and 0 through trains is no count; a line no counted row speaks for takes ASSUMED counts \
     by its class (the export manifest's `assumed_counts` table, each figure with its source), \
     with `passenger=` where the federal layer marks passenger service, and an assumed count \
     never makes a crossing at grade block. A line any source calls heritage or tourist runs \
     no trains (`conflict=` names the source).";

/// What each leg's layer carries in place of the whole note, which goes in
/// the world meta once.
pub const RAIL_SOURCE_SHORT: &str = "rail-layer; see meta rail_layer_bake.source";

pub const TABLE_HEADER: &str = "leg\tat_mi\tid\tposition\toff_m\troad\tverdict\treason\n";

pub fn table_rows(leg: &str, r: &LegRail) -> String {
    let mut s = String::new();
    for row in &r.rows {
        s.push_str(&format!(
            "{leg}\t{:.2}\t{}\t{}\t{:.0}\t{}\t{}\t{}\n",
            row.at_mi, row.id, row.position, row.off_m, row.road, row.verdict, row.reason
        ));
    }
    for u in &r.unexplained {
        s.push_str(&format!(
            "{leg}\t{:.2}\t{}\tunknown\t0\t\tno record\tthe lines cross at {:.5},{:.5} and no record says how\n",
            u.at_mi, u.segment, u.lat, u.lon
        ));
    }
    for b in &r.beside {
        s.push_str(&format!(
            "{leg}\t{:.2}\t{}\tbeside\t{:.0}\t\tbeside\tto mile {:.2} on the {}, {} tracks, {} side crossings\n",
            b.from_mi,
            b.line.segment,
            b.offset_ft * 0.3048,
            b.to_mi,
            if b.left { "left" } else { "right" },
            b.line.tracks,
            b.side_crossings.len()
        ));
    }
    s
}
