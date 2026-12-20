//! The facility street pipeline: endpoints, local approaches, local geometry
//! and facility street chains, written into the four `data/*.json` files the
//! game loads. This module holds what every stage shares; each stage is a
//! `cargo tools` command in a sibling module.

pub mod approaches;
pub mod approaches_coverage;
pub mod approaches_merge;
pub mod approaches_record;
#[cfg(test)]
mod approaches_tests;
// Later stages (the re-screen, the street chains) still need items here.
pub mod chain_match;
#[cfg(test)]
mod chain_match_tests;
#[allow(dead_code)]
pub mod clip;
pub mod common;
pub mod corner_geometry;
pub mod endpoints;
pub mod endpoints_curated;
pub mod endpoints_record;
pub mod endpoints_resweep;
#[cfg(test)]
mod endpoints_resweep_tests;
#[cfg(test)]
mod endpoints_tests;
pub mod limit_merge;
pub mod local_approaches;
#[cfg(test)]
mod local_approaches_tests;
pub mod local_geometry;
#[cfg(test)]
mod local_geometry_tests;
pub mod matcher;
#[cfg(test)]
mod matcher_canada_tests;
pub mod matcher_tables;
pub mod osm_router;
pub mod outbound;
// The chain build (the command's `OsmRouter`) is the first caller of the
// router, the segments and the yard-road rule.
#[allow(dead_code)]
pub mod router;
#[cfg(test)]
mod router_tests;
#[allow(dead_code)]
pub mod screen;
#[allow(dead_code)]
pub mod segments;
// The street-detail stage is its first caller.
pub mod replay;
#[allow(dead_code)]
pub mod street_chain;
#[cfg(test)]
mod street_chain_tests;
pub mod street_cost;
pub mod street_fill;
#[cfg(test)]
mod street_fill_tests;
pub mod street_names;
pub mod street_spans;
#[allow(dead_code)]
pub mod town;
pub mod town_census;
pub mod wheel_seconds;
#[allow(dead_code)]
pub mod yard_roads;
