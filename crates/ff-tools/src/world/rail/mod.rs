//! The railways along the trucking map's roads (`docs/train-activity-design.md`).
//!
//! * [`export`] reads the rail export, schema `rail-road-export/1`
//!   (`docs/rail-road-export-proposal.md`).
//! * [`sample`] builds a small real export from the federal layers, for the
//!   regions the Locomotive map worker has not delivered
//!   (`cargo tools rail-export-sample`).
//! * [`matching`] and [`roads`] are the rule that decides which records a
//!   leg takes; [`layer`] runs it over the map (`cargo tools rail-layer`).

pub mod across;
mod beside;
mod carriageway;
pub mod codes;
pub mod counts;
pub mod export;
pub mod federal_link;
pub mod follow;
mod follow_calib;
pub mod fra_passenger;
pub mod geom;
pub mod layer;
pub mod layer_values;
mod leg_road;
pub mod line_facts;
pub mod loco_copy;
mod loco_report;
pub mod loco_v13;
#[cfg(test)]
mod loco_v13_tests;
pub mod locomotive;
#[cfg(test)]
mod locomotive_tests;
pub mod matching;
pub mod matching_types;
pub mod osm_cut;
pub mod osm_state;
pub mod roads;
pub mod sample;
pub mod settle;
#[cfg(test)]
mod settle_tests;
pub mod stops;
pub mod tc;
#[cfg(test)]
mod tests;
pub mod totals;
pub mod tourist;
pub mod way_tags;
pub mod weak;
