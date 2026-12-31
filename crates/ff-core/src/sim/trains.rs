//! Trains along the road: the railways a trip passes, and the trains on them.
//!
//! Design: `docs/train-activity-design.md`. Nothing here is wired into a
//! trip yet. These two modules are the contract the three parts of the build
//! share:
//!
//! * [`route`] is what a trip knows about the railways on its route. The map
//!   layer (`corridor.rail`, written by `cargo tools rail-layer`) is resolved
//!   into it once per trip, for the trip's direction, the way
//!   `river_crossing::RouteRiver` is resolved from the water landmarks.
//! * [`scene`] is what the sound side is told: every train sound that can be
//!   heard, where it is from the cab, and which train or crossing makes it.
//!   It is the contract in `docs/train-sound-handoff.md`.
//! * [`scene_fixture`] is one scripted pass in that shape, for building and
//!   measuring sound before the simulation exists.
//!
//! The simulation between them (the crossing signal, the train and the
//! truck-at-the-crossing state machines) is built on these types.

pub mod route;
pub mod scene;
pub mod scene_fixture;

pub mod approach;
pub mod horn;
pub mod schedule;
pub mod signal;
pub mod signal_place;
pub mod sim;
pub mod staged;
pub mod train;
