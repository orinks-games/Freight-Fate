//! The source notes the exit read writes beside each record and ramp fact.

use super::ramps;

const OSM: &str = "https://www.openstreetmap.org/";

/// The source notes, worded once per run.
pub struct Sources {
    pub exit: String,
    /// For an exit found where its ramp leaves at a node with no junction tag.
    pub exit_untagged: String,
    pub control_terminal: String,
    pub control_wide: String,
    pub control_none: String,
    pub far_end: String,
    pub advisory: String,
    pub length: String,
    pub terminal: String,
    pub snapshot: String,
    pub date: String,
}

impl Sources {
    pub fn new(snapshot: &str, date: &str) -> Self {
        let from = format!("{snapshot} of {date}");
        Self {
            exit: format!(
                "Exit ref, name and destination signs read from OpenStreetMap \
                 highway=motorway_junction nodes on the carriageway of a motorway or trunk way \
                 that carries traffic along the leg's archived route in this record's way of \
                 travel (`ways`; none means both), and the destination, destination:street, \
                 destination:ref and destination:ref:to tags of the ramp leaving that \
                 junction, walked to its first fork, {from}. at_mi derived: the mean of the \
                 exit's junction nodes on that carriageway projected onto that route, \
                 rescaled to the leg's miles: {OSM}"
            ),
            exit_untagged: format!(
                "Exit found where a motorway_link or trunk_link way leaves, in this record's way \
                 of travel (`ways`; none means both), the carriageway of a motorway or trunk way \
                 that carries traffic along the leg's archived route, at a node OpenStreetMap \
                 does not tag highway=motorway_junction. The exit number, if any, is that \
                 ramp's own junction:ref; the signs are the destination, destination:street, \
                 destination:ref and destination:ref:to tags of that ramp, walked to its first \
                 fork, {from}. at_mi derived: the node projected onto that route, rescaled to \
                 the leg's miles: {OSM}"
            ),
            control_terminal: format!(
                "OpenStreetMap highway=traffic_signals/highway=stop/highway=give_way node within \
                 {:.0} m of the walked terminal node where this exit's ramp chain ends (read; \
                 the walk supplies the node, the tag supplies the control), {from}: {OSM}",
                ramps::TERMINAL_CONTROL_M
            ),
            control_wide: format!(
                "OpenStreetMap highway=traffic_signals/highway=stop node on a motorway_link way \
                 within {:.0} m of this exit's junctions, read from the {from}; no control \
                 stood at a walked terminal: {OSM}",
                ramps::WIDE_CONTROL_M
            ),
            control_none: format!(
                "derived from ramp_far_end=motorway: every exit-ramp chain merges onto another \
                 motorway, so nothing stops traffic at the far end. Free flow is inferred from \
                 read OSM link topology, not from a tag -- OSM does not tag the absence of a \
                 control. {from}"
            ),
            far_end: format!(
                "derived: this exit's motorway_link chains walked from every gore within {:.0} m \
                 of its junction nodes whose ramp leaves in this record's way of travel, in the \
                 {from}. 'motorway' means \
                 every chain merges onto a highway=motorway way; 'surface' means at least one \
                 chain ends off the motorway network: {OSM}",
                ramps::FAR_END_M
            ),
            advisory: format!(
                "OpenStreetMap maxspeed:advisory on the motorway_link ways of this exit's ramp, \
                 per direction of travel (read; a directional suffix resolved from the way's \
                 drawn direction), the lowest on any branch of the ramp, {from}: {OSM}"
            ),
            length: format!(
                "derived from OpenStreetMap geometry: summed node-to-node distance along this \
                 exit's motorway_link way(s), from the gore node where the ramp leaves the \
                 motorway to the nearest node where it ends (a public road -- trunk to \
                 residential, not a service or private way -- or a dead end, else a motorway \
                 merge). Per direction of travel: the gore nearest the exit's junction nodes \
                 whose first ramp edge runs that way. Starts at the OSM diverge, at or near the \
                 gore, so any deceleration lane before it is not included. Screened: under \
                 {:.0} ft or over 1.5 mi dropped, not clamped. {from}: {OSM}",
                ramps::RAMP_LENGTH_MIN_FT
            ),
            terminal: format!(
                "read from OpenStreetMap topology: the node where the same walk that measures \
                 ramp_length ends (the public crossroad or dead end the motorway_link way \
                 reaches), per direction of travel. Only baked beside a length that passed its \
                 screen, and never for a ramp that ends in a merge. {from}: {OSM}"
            ),
            snapshot: snapshot.to_string(),
            date: date.to_string(),
        }
    }
}
