//! What a facility street chain knows about each street: the posted limit
//! and the kind of value it is, the traffic controls along it, where the
//! chain leaves the public street, and the chains that start at a ramp
//! terminal. Baked by `tools/street_chain.py`; the rules and sources are
//! there and in `facility_approaches.json`'s `generated.street_sources`.

/// A street's posted limit and the kind of value it is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StreetLimit {
    pub mph: f64,
    /// `read` (OSM maxspeed on this stretch), `derived` (filled from the
    /// readings beside it, `LimitChange`), `statutory` (a state
    /// default for an unposted road, which `basis` says), or `assumed`
    /// (neither: the old 25 named / 15 unnamed in town, the table's median
    /// rural default outside it, and every stretch past the driveway).
    pub source: String,
    /// Which statute a filled limit follows: `town` (the in-town district
    /// default, inside the Census boundary the state's code keys on) or
    /// `rural` (the default for an unposted road outside town), or
    /// `town_business_assumed` (the in-town figure is a business district's
    /// and the map cannot see the district); "" for a read or derived limit
    /// or a stretch past the driveway.
    pub basis: String,
}

/// A change of limit along one street (`limit_changes`): from `at_mi`
/// miles past the street's start to the next change or the street's end,
/// the street is posted `mph`, of the kind `source` says. A change inside a
/// street is driven as a change between two streets is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LimitChange {
    pub at_mi: f64,
    pub mph: f64,
    /// As [`StreetLimit::source`], plus `derived`: filled from the readings
    /// beside an untagged stretch, or a stretch under 420 feet folded into
    /// the lower limit beside it.
    pub source: String,
    pub basis: String,
}

impl LimitChange {
    pub fn limit(&self) -> StreetLimit {
        StreetLimit {
            mph: self.mph,
            source: self.source.clone(),
            basis: self.basis.clone(),
        }
    }
}

/// A READ traffic control on a street. Where OSM is silent there is none.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StreetControl {
    /// Miles from the start of the street; 0.0 is the junction ONTO it, the
    /// corner the truck turns to reach it.
    pub at_mi: f64,
    /// `signal`, `all_way_stop`, `stop` (facing the truck) or `give_way`.
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LocalGeometrySegment {
    pub road: String,
    pub miles: f64,
    pub cue: String,
    pub speed_mph: f64,
    /// Turn angle at the junction onto this segment, degrees; 0.0 unmeasured.
    pub turn_deg: f64,
    /// None on a chain baked before the street detail was.
    pub limit: Option<StreetLimit>,
    /// Each change of limit further along the street, in order.
    pub limit_changes: Vec<LimitChange>,
    pub controls: Vec<StreetControl>,
}

impl Default for LocalGeometrySegment {
    fn default() -> Self {
        LocalGeometrySegment {
            road: String::new(),
            miles: 0.0,
            cue: String::new(),
            speed_mph: 25.0,
            turn_deg: 0.0,
            limit: None,
            limit_changes: Vec::new(),
            controls: Vec::new(),
        }
    }
}

/// Where a chain leaves the public street for the facility's own way: the
/// first node of its final run of `highway=service` or private ways. Derived
/// from road class; OSM maps no property line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Driveway {
    /// Miles from the start of the chain.
    pub at_mi: f64,
    pub lat: f64,
    pub lon: f64,
    /// `service_road` or `private_road`.
    pub kind: String,
    pub source: String,
}

/// A facility's street chain from one ramp terminal, whole: the streets a
/// delivery arriving by that exit drives, from the node the ramp ends at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExitChain {
    /// The OSM node the ramp ends at: `Interchange::ramp_terminal_node_*`.
    pub terminal_node: i64,
    pub total_miles: f64,
    pub segments: Vec<LocalGeometrySegment>,
    pub driveway: Option<Driveway>,
}
