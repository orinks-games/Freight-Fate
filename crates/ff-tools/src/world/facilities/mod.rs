//! The facility street pipeline: endpoints, local approaches, local geometry
//! and facility street chains, written into the four `data/*.json` files the
//! game loads. This module holds what every stage shares; each stage is a
//! `cargo tools` command in a sibling module.

// Later stages consume these; until then the binary sees them as unused.
#[allow(dead_code)]
pub mod clip;
#[allow(dead_code)]
pub mod common;
#[allow(dead_code)]
pub mod matcher;
#[allow(dead_code)]
pub mod matcher_tables;
#[allow(dead_code)]
pub mod screen;
