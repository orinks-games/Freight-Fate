//! Train counts the federal rows do not give: which rows say nothing, and
//! what a line no counted row speaks for is assumed to carry.

use super::sample::traffic_of;

/// A US line no at-grade row counts, by the rail layer's class: `(day,
/// night, passenger trains a day, source)`. No class carries an assumed
/// passenger figure (director 2026-12-30: passenger trains only where FRA
/// reads them, see [`super::fra_passenger`]). ASSUMED for that line; each
/// figure is the median at the at-grade rows of lines of the same class in
/// Nebraska, Kansas, New Jersey, Pennsylvania and Delaware, measured once
/// on 2026-12-30 and frozen here, so a run's states never change another
/// state's figures. A passenger line is one whose `PASSNGR` code names
/// intercity or commuter service; its passenger figure is the median of
/// FRA's "number of passenger trains per day" at those rows.
pub const ASSUMED_COUNTS: [(&str, f64, f64, Option<f64>, &str); 5] = [
    ("main", 9.0, 9.0, None, "the median FRA inventory count at 599 at-grade rows on NARN main lines (NTAD Railroad Grade Crossings 2026-10-09; NE, KS, NJ, PA, DE)"),
    ("passenger", 3.0, 3.0, None, "the median FRA inventory count at 334 at-grade rows on lines NARN marks with intercity or commuter service (NTAD Railroad Grade Crossings 2026-10-09; NE, KS, NJ, PA, DE)"),
    ("branch", 1.0, 0.0, None, "the median FRA inventory count at 1,644 at-grade rows on NARN branch lines (NTAD Railroad Grade Crossings 2026-10-09; NE, KS, NJ, PA, DE)"),
    ("industrial", 0.0, 0.0, None, "the median FRA inventory count at 928 at-grade rows on NARN industrial lines (NTAD Railroad Grade Crossings 2026-10-09; NE, KS, NJ, PA, DE)"),
    ("yard", 0.0, 0.0, None, "the median FRA inventory count at 75 at-grade rows on NARN yard tracks (NTAD Railroad Grade Crossings 2026-10-09; NE, KS, NJ, PA, DE)"),
];

/// The assumed counts for a US line of this class.
pub fn assumed_counts(
    usage: &str,
    passenger: &[&str],
) -> &'static (&'static str, f64, f64, Option<f64>, &'static str) {
    let class = if passenger
        .iter()
        .any(|p| *p == "intercity" || *p == "commuter")
    {
        "passenger"
    } else {
        usage
    };
    ASSUMED_COUNTS
        .iter()
        .find(|r| r.0 == class)
        .unwrap_or(&ASSUMED_COUNTS[2])
}

/// A grade-separated row that reports 0 through trains by day and by
/// night says nothing: FRA rows on passenger lines mostly report 0 there
/// (Northeast Corridor rows give their trains as passenger trains, which
/// this layer does not carry). Director's ruling 2026-12-30.
pub fn silent_count(position: &str, day: f64, night: f64) -> bool {
    position != "At Grade" && day == 0.0 && night == 0.0
}

/// Whether NARN's `PASSNGR` marks intercity or commuter service. On such
/// a line an FRA row's through-train counts leave the passenger trains out
/// (the Northeast Corridor's 531574F reads 0 through trains and, in FRA's
/// own inventory, 173 passenger trains a day), so a row there reading 0
/// and 0 does not speak for the line's count.
pub fn carries_passengers(passngr: &str) -> bool {
    traffic_of("M", passngr)
        .is_some_and(|(_, _, p)| p.iter().any(|p| *p == "intercity" || *p == "commuter"))
}
