//! `osm-lanes`: how many lanes the road carries along each leg
//! (`corridor.lane_segments`), from the OpenStreetMap `lanes` tags.
//!
//! A sample every quarter mile along the archived road reads the `lanes` tag
//! of the way the route is on there, chosen by the rules in
//! [`super::lanes_match`]: a road a truck may drive, running the route's
//! way, staying beside the route over the sample's stretch, a main road over
//! a ramp, the leg's route number first. Where that way has no `lanes` tag
//! the sample is a gap, never a neighbour's count. Samples collapse to a step
//! function. An untagged stretch is a gap, never a guess: the open segment
//! closes at its last matched sample. Segments under 0.3 mile are dropped
//! unless they sit within 0.4 mile of an exit, where lanes really do change
//! fast, and equal neighbours the drop left behind are merged. A leg with no
//! matched way loses its `lane_segments` key altogether.
//!
//! Each segment keeps the id of its first matched way (`osm_way`), so a
//! reviewer can check a reading. `lanes_forward` and `lanes_backward` are
//! stored in the leg's own direction, from its `from` city to its `to`
//! city, whichever way the OSM way is drawn; such a row says so with
//! `"lanes_sides": "leg"`.

use super::features::{self, tag, Select, Tags};
use super::lanes_match::{ref_matches, RoadIndex, RoadWay, ROAD_CLASSES};
use super::{corridor_mut, highway, leg_id, leg_miles, pbf_paths, round, Only, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::osm::geo::{self, LegLine, M_PER_MI};

const USAGE: &str = "usage: osm-lanes --pbf FILE [--pbf FILE ...] [--only from:to;from:to] \
                     [--extract-date YYYY-MM-DD] [--snapshot NAME] [--write]";

pub const MATCH_CORRIDOR_M: f64 = 90.0;
pub const SAMPLE_STEP_M: f64 = 402.0;
pub const MIN_SEG_MI: f64 = 0.3;
pub const INTERCHANGE_TOL_MI: f64 = 0.4;
const LANES_MIN: i64 = 1;
const LANES_MAX: i64 = 10;

fn source_note(snapshot: &str, date: &str) -> String {
    format!(
        "OpenStreetMap lanes tags on the road way the archived route follows, read from the \
         {snapshot} of {date}; total per the OSM lanes semantics (directional on oneway \
         carriageways), forward and backward in the leg's direction. ODbL, (c) OpenStreetMap \
         contributors."
    )
}

fn clean_int(raw: Option<&str>) -> Option<i64> {
    let s = raw?.trim();
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// What one way says about its lanes, or `None` when it has no usable count.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LaneValue {
    pub lanes: i64,
    pub forward: Option<i64>,
    pub backward: Option<i64>,
    pub oneway: bool,
}

impl LaneValue {
    /// The value seen from the other end of the way: forward and backward
    /// swap.
    pub fn reversed(&self) -> Self {
        Self {
            forward: self.backward,
            backward: self.forward,
            ..self.clone()
        }
    }
}

pub fn lanes_from_tags(tags: &Tags) -> Option<LaneValue> {
    let ok = |n: &i64| (LANES_MIN..=LANES_MAX).contains(n);
    let lanes = clean_int(tag(tags, "lanes")).filter(ok)?;
    // A motorway with no `oneway` tag is one-way (OSM's implied default);
    // its `lanes` count one carriageway (I-40 in the Pigeon River gorge read
    // one lane a side from `lanes=2` on each roadway).
    let oneway = super::lanes_match::one_way(tags).is_some();
    Some(LaneValue {
        lanes,
        forward: clean_int(tag(tags, "lanes:forward")).filter(ok),
        backward: clean_int(tag(tags, "lanes:backward")).filter(ok),
        oneway,
    })
}

pub fn digit_groups(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_ascii_digit(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(&text[s..i]);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(&text[s..]);
    }
    out
}

/// One sample along the road, as the matcher read it.
struct Sample {
    at_mi: f64,
    /// Some way passed the rules here (it may still have no `lanes` tag).
    picked: bool,
    read: Option<(LaneValue, i64)>,
    /// The `ref` of the way read, when it is a main road carrying one of the
    /// leg's route numbers.
    main_ref: Option<String>,
    /// The main road with the leg's route number beside the sample, same
    /// direction, whether or not the route stays beside it: its reading.
    beside: Option<Option<(LaneValue, i64)>>,
}

/// The longest dip off the road read as an off-and-on: Interstate
/// interchanges stand at least a mile apart (AASHTO, *A Policy on Geometric
/// Design of Highways and Streets*, minimum interchange spacing of 1 mile in
/// urban areas and 2 in rural), so a route that leaves its road and rejoins
/// it within a mile went through a single interchange.
pub const OFF_AND_ON_MAX_MI: f64 = 1.0;

/// Read an off-and-on through an interchange as the road it leaves and
/// rejoins. Where the archived route drops off the main road carrying the
/// leg's route number (onto a ramp, a ramp terminal or a frontage road) and
/// is back on that road, under the same `ref`, within
/// [`OFF_AND_ON_MAX_MI`], the truck never leaves the road in the game. Each
/// sample of the dip reads the main road where it lies beside the sample
/// within the corridor, and is a gap where it does not. Samples where no
/// way passed the rules are passed over to find the road either side. A
/// route that takes a ramp onto another road (a different `ref` after it,
/// or none), or stays off for longer, is read as the road it takes.
fn read_through_off_and_on(samples: &mut [Sample]) {
    let off = |s: &Sample| s.picked && s.main_ref.is_none();
    let mut i = 0;
    while i < samples.len() {
        if !off(&samples[i]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < samples.len() && (off(&samples[j]) || !samples[j].picked) {
            j += 1;
        }
        let last_off = samples[i..j]
            .iter()
            .rev()
            .find(|s| off(s))
            .map_or(0.0, |s| s.at_mi);
        let dip_mi = last_off - samples[i].at_mi;
        let before = samples[..i].iter().rev().find(|s| s.picked);
        let after = samples[j..].iter().find(|s| s.picked);
        let rejoins = match (before, after) {
            (Some(b), Some(a)) => {
                b.main_ref.is_some() && b.main_ref == a.main_ref && dip_mi <= OFF_AND_ON_MAX_MI
            }
            _ => false,
        };
        if rejoins {
            for s in &mut samples[i..j] {
                if off(s) {
                    s.read = s.beside.take().flatten();
                }
            }
        }
        i = j;
    }
}

/// Read the numbered road where the archived line strays from it. The
/// archive is simplified (Douglas-Peucker, 30 to 90 m), so in a tight valley
/// the line can run far enough off its own road that no way follows it for
/// a stretch. Where no way passed the rules at a run of samples, the road
/// read on both sides of the run is the main road with the same `ref`, and
/// that road lies beside a sample in the route's direction, the sample
/// reads it. Each sample checks the road beside it, so the run needs no
/// length bound; a sample with no such road beside it stays a gap.
fn read_where_the_line_strays(samples: &mut [Sample]) {
    let mut i = 0;
    while i < samples.len() {
        if samples[i].picked {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < samples.len() && !samples[j].picked {
            j += 1;
        }
        let before = i.checked_sub(1).map(|k| &samples[k]);
        let after = samples.get(j);
        let same_road = match (before, after) {
            (Some(b), Some(a)) => b.main_ref.is_some() && b.main_ref == a.main_ref,
            _ => false,
        };
        if same_road {
            for s in &mut samples[i..j] {
                if let Some(beside) = s.beside.take() {
                    s.read = beside;
                }
            }
        }
        i = j;
    }
}

/// One baked lane segment.
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub start_mi: f64,
    pub end_mi: f64,
    /// In the leg's direction.
    pub value: LaneValue,
    /// The OSM id of the segment's first matched way.
    pub way: i64,
}

/// Sample, step, drop slivers, merge. Returns the segments and the miles
/// they cover.
pub fn build_segments(
    line: &LegLine,
    leg_miles: f64,
    index: &RoadIndex,
    highway: &str,
    interchange_mi: &[f64],
) -> (Vec<Segment>, f64) {
    let raw_mi = line.length_m() / M_PER_MI;
    let scale = if leg_miles > 0.0 && raw_mi > 0.0 {
        leg_miles / raw_mi
    } else {
        1.0
    };
    let mile = |m: f64| round(m / M_PER_MI * scale, 1);
    let total_m = line.length_m();
    let total_mi = mile(total_m);
    let shield = digit_groups(highway);
    let mean_lat = line.points.iter().map(|p| p.0).sum::<f64>() / line.points.len() as f64;
    let coslat = mean_lat.to_radians().cos();

    // A sample every SAMPLE_STEP_M along the road, the last at its end. The
    // archive keeps few vertices on a straight, so the road is walked, not
    // its vertices.
    let steps = (total_m / SAMPLE_STEP_M).ceil() as usize;
    let mut samples: Vec<Sample> = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let at = (k as f64 * SAMPLE_STEP_M).min(total_m);
        let cands = index.candidates(line, at, coslat);
        let picked = index.pick(&cands, &shield);

        let main_ref = picked.and_then(|c| {
            let way = index.way(c);
            (!way.link && ref_matches(&way.route_ref, &shield)).then(|| way.route_ref.clone())
        });
        samples.push(Sample {
            at_mi: mile(at),
            picked: picked.is_some(),
            read: picked.and_then(|c| index.read(c)),
            main_ref,
            beside: index
                .mainline_beside(&cands, &shield)
                .map(|c| index.read(c)),
        });
    }
    read_through_off_and_on(&mut samples);
    read_where_the_line_strays(&mut samples);
    let samples: Vec<(f64, Option<(LaneValue, i64)>)> =
        samples.into_iter().map(|s| (s.at_mi, s.read)).collect();

    // Step function: a gap closes the open segment at its last matched
    // sample; a change closes it at the transition.
    let mut segs: Vec<Segment> = Vec::new();
    let mut cur: Option<(Segment, f64)> = None; // (segment, last matched mile)
    for (at_mi, read) in samples {
        let Some((val, way)) = read else {
            if let Some((mut s, last)) = cur.take() {
                s.end_mi = last;
                segs.push(s);
            }
            continue;
        };
        if let Some((s, last)) = cur.as_mut() {
            if s.value == val {
                *last = at_mi;
                continue;
            }
        }
        if let Some((mut s, _)) = cur.take() {
            s.end_mi = at_mi;
            segs.push(s);
        }
        cur = Some((
            Segment {
                start_mi: at_mi,
                end_mi: at_mi,
                value: val,
                way,
            },
            at_mi,
        ));
    }
    if let Some((mut s, _)) = cur {
        s.end_mi = total_mi;
        segs.push(s);
    }

    let kept: Vec<Segment> = segs
        .into_iter()
        .filter(|s| {
            let length = s.end_mi - s.start_mi;
            if length <= 0.0 {
                return false;
            }
            let at_exit = interchange_mi.iter().any(|m| {
                (s.start_mi - m).abs() <= INTERCHANGE_TOL_MI
                    || (s.end_mi - m).abs() <= INTERCHANGE_TOL_MI
            });
            length >= MIN_SEG_MI || at_exit
        })
        .collect();
    let mut merged: Vec<Segment> = Vec::new();
    for s in kept {
        if let Some(last) = merged.last_mut() {
            if last.value == s.value && (last.end_mi - s.start_mi).abs() <= 0.15 {
                last.end_mi = s.end_mi;
                continue;
            }
        }
        merged.push(s);
    }
    let covered = merged.iter().map(|s| s.end_mi - s.start_mi).sum::<f64>();
    for s in &mut merged {
        s.start_mi = round(s.start_mi, 1);
        s.end_mi = round(s.end_mi, 1);
    }
    (merged, round(covered, 1))
}

pub fn segment_row(s: &Segment, source: &str) -> Value {
    let mut row = Object::new();
    row.insert("start_mi", Value::Float(s.start_mi));
    row.insert("end_mi", Value::Float(s.end_mi));
    row.insert("lanes", Value::Int(i128::from(s.value.lanes)));
    if let Some(f) = s.value.forward {
        row.insert("lanes_forward", Value::Int(i128::from(f)));
    }
    if let Some(b) = s.value.backward {
        row.insert("lanes_backward", Value::Int(i128::from(b)));
    }
    if s.value.forward.is_some() || s.value.backward.is_some() {
        row.insert("lanes_sides", Value::Str("leg".into()));
    }
    if s.value.oneway {
        row.insert("oneway", Value::Bool(true));
    }
    row.insert("osm_way", Value::Int(i128::from(s.way)));
    row.insert("source", Value::Str(source.to_string()));
    Value::Object(row)
}

fn interchange_miles(leg: &Value) -> Vec<f64> {
    leg.get("corridor")
        .and_then(|c| c.get("interchanges"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|ic| ic.get("at_mi").and_then(Value::as_f64))
        .collect()
}

pub fn read_index(pbfs: &[std::path::PathBuf], lines: &[&LegLine]) -> Result<RoadIndex> {
    let keep = |t: &[(&str, &str)]| {
        t.iter()
            .any(|(k, v)| *k == "highway" && ROAD_CLASSES.contains(v))
    };
    let found = features::read(
        pbfs,
        &Select {
            node: None,
            way: Some(&keep),
            relation: None,
        },
    )?;
    let ways = found
        .ways
        .into_iter()
        .filter_map(|w| RoadWay::from_tags(w.id, &w.tags, w.coords))
        .collect();
    let cells = geo::corridor_cells(lines.iter().copied());
    Ok(RoadIndex::build(ways, &cells))
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "extract-date", "snapshot"],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let date = super::extract_date(&args, &pbfs)?;
    let snapshot = args.string("snapshot", "OpenStreetMap planet file");
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let ids: Vec<String> = run
        .world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(leg_id)
        .filter(|id| only.wants(id))
        .collect();
    let lines: Vec<&LegLine> = ids.iter().filter_map(|id| run.archive.get(id)).collect();
    let index = read_index(&pbfs, &lines)?;
    println!(
        "{} road ways open to trucks along the selected legs",
        index.len()
    );
    let note = source_note(&snapshot, &date);

    let archive = std::mem::take(&mut run.archive);
    let (mut changed, mut same, mut cleared, mut no_archive) = (0, 0, 0, 0);
    let (mut covered, mut total) = (0.0, 0.0);
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) {
            continue;
        }
        let Some(line) = archive.get(&id) else {
            no_archive += 1;
            continue;
        };
        let miles = leg_miles(leg);
        let (segs, cov) =
            build_segments(line, miles, &index, &highway(leg), &interchange_miles(leg));
        covered += cov;
        total += miles;
        let corridor = corridor_mut(leg)?;
        if segs.is_empty() {
            if corridor.remove("lane_segments").is_some() {
                cleared += 1;
            }
            continue;
        }
        let rows = Value::Array(segs.iter().map(|s| segment_row(s, &note)).collect());
        if corridor.get("lane_segments") == Some(&rows) {
            same += 1;
        } else {
            changed += 1;
            corridor.insert("lane_segments", rows);
        }
    }
    run.archive = archive;
    let pct = if total > 0.0 {
        100.0 * covered / total
    } else {
        0.0
    };
    println!(
        "{changed} legs changed, {same} the same, {cleared} lost a lane profile with no matched \
         way left, {no_archive} with no archived road kept. Lane tags cover {covered:.0} of \
         {total:.0} miles ({pct:.0}%)."
    );
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn lane_tags_parse_as_osm_means_them() {
        assert_eq!(lanes_from_tags(&tags(&[("lanes", "2;3")])), None);
        assert_eq!(lanes_from_tags(&tags(&[("lanes", "12")])), None);
        let v = lanes_from_tags(&tags(&[
            ("lanes", "3"),
            ("lanes:forward", "1"),
            ("lanes:backward", "2"),
        ]))
        .unwrap();
        assert_eq!(
            (v.lanes, v.forward, v.backward, v.oneway),
            (3, Some(1), Some(2), false)
        );
        assert!(
            lanes_from_tags(&tags(&[("lanes", "2"), ("oneway", "yes")]))
                .unwrap()
                .oneway
        );
        assert!(
            lanes_from_tags(&tags(&[("lanes", "2"), ("highway", "motorway")]))
                .unwrap()
                .oneway
        );
        assert!(
            !lanes_from_tags(&tags(&[
                ("lanes", "2"),
                ("highway", "motorway"),
                ("oneway", "no")
            ]))
            .unwrap()
            .oneway
        );
    }

    #[test]
    fn a_gap_closes_the_segment_and_a_sliver_goes() {
        // A ten-mile road due north; two-lane way for the first four miles,
        // nothing for a mile, three-lane way after.
        let mut pts = vec![];
        let n = 100;
        for i in 0..=n {
            pts.push((30.0 + (10.0 / 69.09) * i as f64 / n as f64, -97.0));
        }
        let line = LegLine::new(pts);
        let way = |id, lanes: &str, from: f64, to: f64| {
            RoadWay::from_tags(
                id,
                &tags(&[
                    ("highway", "motorway"),
                    ("lanes", lanes),
                    ("oneway", "yes"),
                    ("ref", "I 35"),
                ]),
                vec![
                    (30.0 + from / 69.09, -97.0003),
                    (30.0 + to / 69.09, -97.0003),
                ],
            )
            .unwrap()
        };
        let cells = geo::corridor_cells(std::iter::once(&line));
        let index = RoadIndex::build(vec![way(1, "2", 0.0, 4.0), way(2, "3", 5.0, 10.0)], &cells);
        let (segs, _) = build_segments(&line, 10.0, &index, "I-35", &[]);
        assert_eq!(segs.len(), 2, "{segs:?}");
        assert_eq!(segs[0].value.lanes, 2);
        assert!(segs[0].end_mi <= 4.1 && segs[1].start_mi >= 4.9, "{segs:?}");
        assert_eq!(segs[1].end_mi, 10.0);
    }

    // The matcher rules (`lanes_match`), each on a ten-mile road due north
    // at 30 degrees north. `east(m)` is a longitude `m` metres east of it.
    const LAT0: f64 = 30.0;
    const LON0: f64 = -97.0;

    fn north_line() -> LegLine {
        LegLine::new(
            (0..=100)
                .map(|i| (LAT0 + (10.0 / 69.09) * i as f64 / 100.0, LON0))
                .collect(),
        )
    }

    fn east(m: f64) -> f64 {
        LON0 + m / (111_320.0 * LAT0.to_radians().cos())
    }

    fn mi_lat(mi: f64) -> f64 {
        LAT0 + mi / 69.09
    }

    /// A way from mile `from` to mile `to` (drawn in that order), `m`
    /// metres east of the route.
    fn way_at(id: i64, pairs: &[(&str, &str)], from: f64, to: f64, m: f64) -> RoadWay {
        RoadWay::from_tags(
            id,
            &tags(pairs),
            vec![(mi_lat(from), east(m)), (mi_lat(to), east(m))],
        )
        .unwrap()
    }

    fn read(ways: Vec<RoadWay>, highway: &str) -> Vec<Segment> {
        let line = north_line();
        let cells = geo::corridor_cells(std::iter::once(&line));
        let index = RoadIndex::build(ways, &cells);
        build_segments(&line, 10.0, &index, highway, &[]).0
    }

    const MAIN2: &[(&str, &str)] = &[
        ("highway", "motorway"),
        ("lanes", "2"),
        ("oneway", "yes"),
        ("ref", "I 35"),
    ];

    #[test]
    fn the_road_the_line_is_on_wins_over_a_parallel_road_with_the_legs_number() {
        // A "US-40" leg on I-70, with the old US 40 two-way road 30 m off.
        let i70 = [
            ("highway", "motorway"),
            ("lanes", "3"),
            ("oneway", "yes"),
            ("ref", "I 70"),
        ];
        let us40 = [("highway", "secondary"), ("lanes", "3"), ("ref", "US 40")];
        let segs = read(
            vec![
                way_at(1, &i70, 0.0, 10.0, 0.0),
                way_at(2, &us40, 0.0, 10.0, 30.0),
            ],
            "US-40",
        );
        assert_eq!(segs.len(), 1, "{segs:?}");
        assert_eq!((segs[0].value.oneway, segs[0].way), (true, 1));
    }

    #[test]
    fn a_ramp_beside_the_road_is_not_read() {
        let ramp = [
            ("highway", "motorway_link"),
            ("lanes", "1"),
            ("oneway", "yes"),
        ];
        let segs = read(
            vec![
                way_at(1, MAIN2, 0.0, 10.0, 30.0),
                way_at(2, &ramp, 4.0, 5.0, 5.0),
            ],
            "I-35",
        );
        assert_eq!(segs.len(), 1, "{segs:?}");
        assert_eq!((segs[0].value.lanes, segs[0].way), (2, 1));
    }

    #[test]
    fn a_link_is_read_where_no_main_road_follows_the_route() {
        let ramp = [
            ("highway", "motorway_link"),
            ("lanes", "1"),
            ("oneway", "yes"),
        ];
        let segs = read(vec![way_at(2, &ramp, 0.0, 10.0, 5.0)], "I-35");
        assert_eq!(segs.len(), 1, "{segs:?}");
        assert_eq!(segs[0].value.lanes, 1);
    }

    #[test]
    fn the_opposite_carriageway_is_not_read() {
        // The other roadway, drawn south, is nearer the line than ours.
        let other = [
            ("highway", "motorway"),
            ("lanes", "3"),
            ("oneway", "yes"),
            ("ref", "I 35"),
        ];
        let segs = read(
            vec![
                way_at(1, MAIN2, 0.0, 10.0, 40.0),
                way_at(2, &other, 10.0, 0.0, 5.0),
            ],
            "I-35",
        );
        assert_eq!(segs.len(), 1, "{segs:?}");
        assert_eq!(segs[0].value.lanes, 2);
        // A one-way drawn against its traffic (`oneway=-1`) runs our way.
        let reversed = [
            ("highway", "primary"),
            ("lanes", "3"),
            ("oneway", "-1"),
            ("ref", "I 35"),
        ];
        let segs = read(vec![way_at(3, &reversed, 10.0, 0.0, 5.0)], "I-35");
        assert_eq!(segs[0].value.lanes, 3, "{segs:?}");
    }

    #[test]
    fn a_way_closed_to_trucks_is_not_read() {
        for closed in [
            [("hov", "designated"), ("lanes", "1")],
            [("hgv", "no"), ("lanes", "1")],
            [("access", "no"), ("lanes", "1")],
        ] {
            let mut pairs = vec![("highway", "motorway"), ("oneway", "yes"), ("ref", "I 35")];
            pairs.extend(closed);
            let way = RoadWay::from_tags(2, &tags(&pairs), vec![(30.0, -97.0), (30.1, -97.0)]);
            assert!(way.is_none(), "{closed:?}");
        }
        let open = [
            ("highway", "motorway"),
            ("access", "no"),
            ("hgv", "designated"),
            ("lanes", "2"),
        ];
        assert!(RoadWay::from_tags(3, &tags(&open), vec![(30.0, -97.0), (30.1, -97.0)]).is_some());
        // A reversible express roadway runs our way only by the clock.
        let reversible = [
            ("highway", "motorway"),
            ("oneway", "reversible"),
            ("lanes", "1"),
        ];
        assert!(
            RoadWay::from_tags(5, &tags(&reversible), vec![(30.0, -97.0), (30.1, -97.0)]).is_none()
        );
        // A carpool lane tagged on the open road keeps the road.
        let hov_lane = [
            ("highway", "motorway"),
            ("hov:lanes", "designated|yes"),
            ("lanes", "2"),
        ];
        assert!(
            RoadWay::from_tags(4, &tags(&hov_lane), vec![(30.0, -97.0), (30.1, -97.0)]).is_some()
        );
    }

    #[test]
    fn a_crossing_road_is_not_read() {
        let line = north_line();
        let cells = geo::corridor_cells(std::iter::once(&line));
        let cross = RoadWay::from_tags(
            9,
            &tags(&[("highway", "tertiary"), ("lanes", "2")]),
            vec![(mi_lat(5.0), east(-500.0)), (mi_lat(5.0), east(500.0))],
        )
        .unwrap();
        let index = RoadIndex::build(vec![cross], &cells);
        let (segs, _) = build_segments(&line, 10.0, &index, "I-35", &[]);
        assert!(segs.is_empty(), "{segs:?}");
    }

    #[test]
    fn an_untagged_main_road_is_a_gap_not_its_neighbours_count() {
        let untagged = [("highway", "motorway"), ("oneway", "yes"), ("ref", "I 35")];
        let street = [("highway", "tertiary"), ("lanes", "2")];
        let segs = read(
            vec![
                way_at(1, &untagged, 0.0, 10.0, 5.0),
                way_at(2, &street, 0.0, 10.0, 60.0),
            ],
            "I-35",
        );
        assert!(segs.is_empty(), "{segs:?}");
    }

    #[test]
    fn forward_and_backward_are_stored_in_the_legs_direction() {
        // A two-way road drawn south: its forward side is the leg's backward.
        let pairs = [
            ("highway", "primary"),
            ("lanes", "3"),
            ("lanes:forward", "2"),
            ("lanes:backward", "1"),
        ];
        let segs = read(vec![way_at(7, &pairs, 10.0, 0.0, 5.0)], "US-77");
        assert_eq!(segs.len(), 1, "{segs:?}");
        let v = &segs[0].value;
        assert_eq!((v.forward, v.backward), (Some(1), Some(2)));
        let row = segment_row(&segs[0], "x");
        assert_eq!(row.get("lanes_sides"), Some(&Value::Str("leg".into())));
        assert_eq!(row.get("osm_way"), Some(&Value::Int(7)));
    }

    #[test]
    fn a_line_that_strays_off_its_road_reads_the_road_beside_it() {
        let two = LaneValue {
            lanes: 2,
            forward: None,
            backward: None,
            oneway: true,
        };
        let sample = |at_mi: f64, on: Option<&str>, beside: bool| Sample {
            at_mi,
            picked: on.is_some(),
            read: on.map(|_| (two.clone(), 1)),
            main_ref: on.map(str::to_string),
            beside: beside.then(|| Some((two.clone(), 1))),
        };
        // I 70 either side; between, no way follows the line, and I 70 lies
        // beside it at the first two samples but not the third.
        let mut samples = vec![
            sample(0.0, Some("I 70"), true),
            sample(0.25, None, true),
            sample(0.5, None, true),
            sample(0.75, None, false),
            sample(1.0, Some("I 70"), true),
        ];
        read_where_the_line_strays(&mut samples);
        let read: Vec<bool> = samples.iter().map(|s| s.read.is_some()).collect();
        assert_eq!(read, [true, true, true, false, true]);
        // A run between two different roads stays a gap.
        let mut samples = vec![
            sample(0.0, Some("I 70"), true),
            sample(0.25, None, true),
            sample(0.5, Some("I 76"), true),
        ];
        read_where_the_line_strays(&mut samples);
        assert!(samples[1].read.is_none());
    }

    #[test]
    fn an_off_and_on_through_an_interchange_reads_the_road() {
        // The route line dips onto a ramp 70 m east from mile 4.6 to 5.4
        // and climbs back onto the same road.
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for i in 0..=100 {
            let mi = 10.0 * i as f64 / 100.0;
            let off = if (4.6..=5.4).contains(&mi) {
                120.0
            } else {
                0.0
            };
            pts.push((mi_lat(mi), east(off)));
        }
        let line = LegLine::new(pts);
        let cells = geo::corridor_cells(std::iter::once(&line));
        let ramp = [
            ("highway", "motorway_link"),
            ("lanes", "1"),
            ("oneway", "yes"),
        ];
        let index = RoadIndex::build(
            vec![
                way_at(1, MAIN2, 0.0, 10.0, 0.0),
                way_at(2, &ramp, 4.5, 5.5, 120.0),
            ],
            &cells,
        );
        let (segs, _) = build_segments(&line, 10.0, &index, "I-35", &[5.0]);
        assert!(segs.iter().all(|s| s.value.lanes == 2), "{segs:?}");
        // Where the road is out of reach of the line, the dip is a gap.
        assert!(
            segs.len() == 2 && segs[0].end_mi < 5.0 && segs[1].start_mi > 5.0,
            "{segs:?}"
        );
        // The same dip onto a ramp toward another road is read as the ramp.
        let other = [
            ("highway", "motorway"),
            ("lanes", "2"),
            ("oneway", "yes"),
            ("ref", "I 80"),
        ];
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for i in 0..=100 {
            let mi = 10.0 * i as f64 / 100.0;
            let off = if mi < 4.6 {
                0.0
            } else if mi <= 5.4 {
                120.0
            } else {
                300.0
            };
            pts.push((mi_lat(mi), east(off)));
        }
        let line = LegLine::new(pts);
        let cells = geo::corridor_cells(std::iter::once(&line));
        let index = RoadIndex::build(
            vec![
                way_at(1, MAIN2, 0.0, 10.0, 0.0),
                way_at(2, &ramp, 4.5, 5.5, 120.0),
                way_at(3, &other, 5.5, 10.0, 300.0),
            ],
            &cells,
        );
        let (segs, _) = build_segments(&line, 10.0, &index, "I-35", &[5.0]);
        assert!(segs.iter().any(|s| s.value.lanes == 1), "{segs:?}");
    }
}
