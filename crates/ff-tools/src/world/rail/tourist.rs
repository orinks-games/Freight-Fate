//! Tourist railroads (director, 2026-12-30). A line a source marks tourist
//! whose every train is a passenger train is a tourist railway, and the
//! verdict spreads along the railroad: every piece of the same railroad,
//! the segment's `operator`, that carries the tourist mark runs no trains
//! too. The Durango and Silverton is the case: one of its thirteen pieces
//! counts passenger trains equal to its total, the rest read "freight" or
//! "shared" with no passenger count.
//!
//! A railroad with a piece that reads more trains than passenger trains
//! runs freight, so nothing spreads there (director, 2026-12-30; this
//! replaced a share of pieces, which spared Delaware-Lackawanna by one
//! piece in 39). BNSF lends two pieces near Duluth to the North Shore Scenic
//! but counts freight on the rest, and Delaware-Lackawanna runs Steamtown
//! trips but reads 8 trains against 4 passenger on a piece: both keep their
//! trains by the counts, and only a piece that counts passenger trains alone
//! is quiet. A count read from the federal inventory or derived from it is
//! evidence, where it states the passenger trains; an assumed count is not.
//!
//! A federal row at grade whose newest inventory revision states Freight
//! among its types of train service, on a piece with no tourist mark, is
//! freight evidence too (director, 2026-12-30, batch 5 review: the Arkansas
//! and Missouri runs excursions and freight, and US 412 at Springdale,
//! fra:667177L, counts 2 trains a night on a quiet piece).
//!
//! Such a row is evidence only on the railroad's own line, a main or
//! branch piece, not on an industry spur or in a yard (director,
//! 2026-12-31, after the review of cface055: read from the figures). The
//! Cumbres and Toltec's one such row, East 2nd Avenue in Antonito
//! (fra:253849U), lies on a 450 m industrial piece and counts 0 trains;
//! its four rows on the line count 2 trains a day, all passenger trains,
//! and state no Freight service. The railroad is a heritage line whose
//! freight cars are kept "for display and use in nostalgic railtours"
//! (<https://en.wikipedia.org/wiki/Cumbres_and_Toltec_Scenic_Railroad>,
//! read 2026-12-31), so it stays quiet. The Great Smoky Mountains
//! Railroad's 75 rows stating Freight all lie on its branch pieces and
//! count 0 trains, as 97 of its 147 rows do, so a count is not asked for.
//!
//! Evidence of freight counts only from a piece that carries no tourist
//! mark (director, 2026-12-30, batch 3): Conway Scenic's one such piece,
//! 3 trains against 2 passenger, is itself marked tourist and derived, so
//! Conway Scenic runs no trains. BNSF and Maine Central keep theirs by
//! their unmarked pieces.

use std::collections::BTreeMap;

use super::export::{Confidence, Crossing, Export, Segment, Usage};

/// A federal row stating Freight service on a main or branch piece:
/// freight evidence (module docs).
fn states_freight(c: &Crossing, on: Option<&Segment>) -> bool {
    c.freight_service && on.is_some_and(|s| matches!(s.usage, Usage::Main | Usage::Branch))
}

/// The tourist mark.
fn marked(s: &Segment) -> bool {
    s.passenger.iter().any(|p| p == "tourist")
}

/// Freight on a piece: a read or derived count above the passenger trains
/// it states, on a piece with no tourist mark. A piece that states no passenger figure says nothing of the
/// split: the Durango and Silverton's federal rows count 4 to 8 through
/// trains a day and no passenger figure, and every one is a tourist train.
fn reads_freight(s: &Segment) -> bool {
    s.trains_per_day.as_ref().is_some_and(|t| {
        let all = t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0);
        t.kind != Confidence::Assumed && t.passenger.is_some_and(|p| all > p)
    }) && !marked(s)
}

/// Every train a passenger train, on a piece marked tourist, and no
/// federal row on the piece stating Freight service (director, 2026-12-30:
/// the Arkansas and Missouri's piece through Springdale counts 2 passenger
/// trains by its median, and its US 412 row states Freight).
pub fn tourist_only(s: &Segment) -> bool {
    !s.freight_stated
        && marked(s)
        && s.trains_per_day.as_ref().is_some_and(|t| {
            let all = t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0);
            t.passenger.is_some_and(|p| p > 0.0 && p >= all)
        })
}

/// Mark every tourist piece of each tourist railroad as heritage, named
/// `tourist_passenger_only`. Returns `(operator, pieces marked)` for each
/// railroad touched, and the railroads left alone.
pub fn spread(export: &mut Export) -> (Vec<(String, usize)>, Vec<String>) {
    let by_id: BTreeMap<&str, &Segment> =
        export.segments.iter().map(|s| (s.id.as_str(), s)).collect();
    let stating: std::collections::BTreeSet<String> = export
        .crossings
        .iter()
        .filter(|c| states_freight(c, by_id.get(c.segment.as_str()).copied()))
        .map(|c| c.segment.clone())
        .collect();
    for s in export.segments.iter_mut() {
        s.freight_stated = stating.contains(&s.id);
    }
    // (pieces reading freight, pieces marked tourist, any tourist-only)
    let mut pieces: BTreeMap<String, (usize, usize, bool)> = BTreeMap::new();
    for s in &export.segments {
        let Some(op) = s.operator.clone() else {
            continue;
        };
        let e = pieces.entry(op).or_default();
        e.0 += usize::from(reads_freight(s));
        e.1 += usize::from(marked(s));
        e.2 |= tourist_only(s);
    }
    // Federal rows stating Freight, on unmarked pieces, by railroad.
    let pieces_by_id: BTreeMap<&str, &Segment> =
        export.segments.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut stated: BTreeMap<String, usize> = BTreeMap::new();
    for c in export.crossings.iter() {
        let on = pieces_by_id.get(c.segment.as_str()).copied();
        if !states_freight(c, on) {
            continue;
        }
        if let Some(s) = on.filter(|s| !marked(s)) {
            if let Some(op) = &s.operator {
                *stated.entry(op.clone()).or_default() += 1;
            }
        }
    }
    let mut touched = Vec::new();
    let mut left = Vec::new();
    for (op, (freight, tourist, any_only)) in &pieces {
        if !any_only {
            continue;
        }
        let rows = stated.get(op).copied().unwrap_or(0);
        if *freight > 0 || rows > 0 {
            left.push(format!(
                "{op} ({freight} unmarked pieces read more trains than passenger \
                 trains; {rows} federal rows on unmarked pieces state Freight service; \
                 {tourist} marked tourist)"
            ));
            continue;
        }
        let mut n = 0;
        for s in export.segments.iter_mut() {
            if s.operator.as_deref() == Some(op.as_str()) && marked(s) && s.heritage.is_none() {
                s.heritage = Some("tourist_passenger_only".into());
                n += 1;
            }
        }
        touched.push((op.clone(), n));
    }
    (touched, left)
}

/// The figures that decide a railroad's verdict, for the batch reports:
/// each piece that states a passenger figure, as `trains/passenger kind`,
/// grouped with a count, and how many pieces state none.
pub fn figures(export: &Export, op: &str) -> String {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut none = 0;
    for s in export
        .segments
        .iter()
        .filter(|s| s.operator.as_deref() == Some(op))
    {
        match s.trains_per_day.as_ref() {
            Some(t) if t.passenger.is_some() => {
                let all = t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0);
                let p = t.passenger.unwrap_or(0.0);
                let kind = format!("{:?}", t.kind).to_lowercase();
                let mark = if marked(s) { " tourist" } else { "" };
                *seen.entry(format!("{all}/{p} {kind}{mark}")).or_default() += 1;
            }
            _ => none += 1,
        }
    }
    let mut out: Vec<String> = seen
        .into_iter()
        .map(|(k, n)| format!("{n} x {k}"))
        .collect();
    out.push(format!("{none} state no passenger figure"));
    out.join("; ")
}
