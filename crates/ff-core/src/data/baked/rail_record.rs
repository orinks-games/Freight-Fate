//! The baked mirror of a leg's railways (`data::rail::LegRail`). The model
//! holds the shared `sim::trains::route` types, which carry no serde, so
//! the wire form spells each record out with its enums as their names and
//! a line's facts as the same string `corridor.rail` stores.

use serde::{Deserialize, Serialize};

use crate::data::rail::{
    horn_from, horn_name, line_text, parse_line, warning_from, warning_name, LegRail,
};
use crate::sim::trains::route::{
    LineFacts, RouteBeside, RouteCrossing, RouteRail, RouteSeparation, SideCrossing,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedRailCrossing {
    pub at_mi: f64,
    pub id: String,
    pub warning: String,
    pub horn: String,
    pub line: String,
    pub angle_deg: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedRailSeparation {
    pub at_mi: f64,
    pub id: String,
    pub rail_over: bool,
    pub line: String,
    pub angle_deg: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedSideCrossing {
    pub at_mi: f64,
    pub warning: String,
    pub horn: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BakedRailBeside {
    pub from_mi: f64,
    pub to_mi: f64,
    pub left: bool,
    pub offset_ft: f64,
    pub line: String,
    pub side_crossings: Vec<BakedSideCrossing>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BakedRail {
    pub crossings: Vec<BakedRailCrossing>,
    pub separations: Vec<BakedRailSeparation>,
    pub beside: Vec<BakedRailBeside>,
    pub screened: u32,
    /// Passenger trains a day by line segment (`LegRail::passenger`).
    pub passenger: Vec<(String, f64)>,
}

/// A line the bake wrote always reads back; anything else reads as the
/// default line rather than failing a drive.
fn line_back(text: &str) -> LineFacts {
    parse_line(text).ok().flatten().unwrap_or_default()
}

impl From<&LegRail> for BakedRail {
    fn from(r: &LegRail) -> Self {
        BakedRail {
            crossings: r
                .rail
                .crossings
                .iter()
                .map(|c| BakedRailCrossing {
                    at_mi: c.at_mi,
                    id: c.id.clone(),
                    warning: warning_name(c.warning).into(),
                    horn: horn_name(c.horn).into(),
                    line: line_text(&c.line),
                    angle_deg: c.angle_deg,
                })
                .collect(),
            separations: r
                .rail
                .separations
                .iter()
                .map(|s| BakedRailSeparation {
                    at_mi: s.at_mi,
                    id: s.id.clone(),
                    rail_over: s.rail_over,
                    line: line_text(&s.line),
                    angle_deg: s.angle_deg,
                })
                .collect(),
            beside: r
                .rail
                .beside
                .iter()
                .map(|b| BakedRailBeside {
                    from_mi: b.from_mi,
                    to_mi: b.to_mi,
                    left: b.left,
                    offset_ft: b.offset_ft,
                    line: line_text(&b.line),
                    side_crossings: b
                        .side_crossings
                        .iter()
                        .map(|s| BakedSideCrossing {
                            at_mi: s.at_mi,
                            warning: warning_name(s.warning).into(),
                            horn: horn_name(s.horn).into(),
                        })
                        .collect(),
                })
                .collect(),
            screened: u32::try_from(r.screened).unwrap_or(u32::MAX),
            passenger: r.passenger.iter().map(|(k, v)| (k.clone(), *v)).collect(),
        }
    }
}

impl From<BakedRail> for LegRail {
    fn from(b: BakedRail) -> Self {
        LegRail {
            rail: RouteRail {
                crossings: b
                    .crossings
                    .into_iter()
                    .map(|c| RouteCrossing {
                        at_mi: c.at_mi,
                        id: c.id,
                        warning: warning_from(&c.warning).unwrap_or_default(),
                        horn: horn_from(&c.horn).unwrap_or_default(),
                        line: line_back(&c.line),
                        angle_deg: c.angle_deg,
                    })
                    .collect(),
                separations: b
                    .separations
                    .into_iter()
                    .map(|s| RouteSeparation {
                        at_mi: s.at_mi,
                        id: s.id,
                        rail_over: s.rail_over,
                        line: line_back(&s.line),
                        angle_deg: s.angle_deg,
                    })
                    .collect(),
                beside: b
                    .beside
                    .into_iter()
                    .map(|x| RouteBeside {
                        from_mi: x.from_mi,
                        to_mi: x.to_mi,
                        left: x.left,
                        offset_ft: x.offset_ft,
                        line: line_back(&x.line),
                        side_crossings: x
                            .side_crossings
                            .into_iter()
                            .map(|s| SideCrossing {
                                at_mi: s.at_mi,
                                warning: warning_from(&s.warning).unwrap_or_default(),
                                horn: horn_from(&s.horn).unwrap_or_default(),
                            })
                            .collect(),
                    })
                    .collect(),
            },
            screened: b.screened as usize,
            passenger: b.passenger.into_iter().collect(),
        }
    }
}
