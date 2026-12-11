//! The words that mark a sign as a roadside stop's, not a road's. They are
//! compared against sign text and never spoken, so the string extractor
//! skips this file.

/// A destination that names a stop along the highway rather than a road or
/// a town: what an unnumbered ramp signed this way leads to is the stop.
pub(crate) fn signs_a_roadside_stop(destination: &str) -> bool {
    let d = destination.to_lowercase();
    [
        "rest area",
        "service area",
        "service plaza",
        "travel plaza",
        "scenic",
        "overlook",
        "viewpoint",
        "weigh station",
        "inspection station",
        "welcome center",
        "visitor center",
        "trailers",
        "parking",
    ]
    .iter()
    .any(|stop| d.contains(stop))
}
