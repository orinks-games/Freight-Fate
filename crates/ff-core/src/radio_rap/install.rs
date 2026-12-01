//! The Sticky's pack runs the same state machine as every station pack:
//! `crate::radio_packs::install`. These names stay for the code that
//! speaks of the rap pack alone (its update offer).

pub use crate::radio_packs::install::*;

/// The rap pack's state.
pub type RapPack = PackState;
