//! Hand-made railways for staged drives: the agent server's `start_at` and
//! the playtest tools put one on a route until the map layer supplies real
//! records. Every value here is assumed, and each record's id says so.

use super::route::{
    Horn, LineFacts, RouteBeside, RouteCrossing, RouteRail, RouteSeparation, SideCrossing, Traffic,
    Warning,
};

/// The staged railway kinds `start_at` accepts as features.
pub const STAGED_FEATURES: [&str; 3] = ["rail_crossing", "rail_beside", "rail_bridge"];

/// How far a staged railway runs beside the road, in miles (assumed: the
/// brief's five-mile drive).
pub const BESIDE_MI: f64 = 5.0;

/// The gap between the bridge over the road and the track under it on a
/// `rail_bridge` stage, in miles (assumed).
pub const UNDER_AFTER_MI: f64 = 1.0;

/// A busy two-track freight main (assumed): enough trains that a crossing's
/// chance sits at its cap, at a usual 50 mph timetable speed.
pub fn staged_line(segment: &str) -> LineFacts {
    LineFacts {
        segment: format!("staged:{segment}"),
        traffic: Traffic::Freight,
        tracks: 2,
        trains_day: 40.0,
        trains_night: 30.0,
        speed_mph: 50.0,
        ..Default::default()
    }
}

/// Reads a warning name: `gates`, `lights` or `passive`.
pub fn warning_named(name: &str) -> Option<Warning> {
    match name.trim().to_ascii_lowercase().as_str() {
        "gates" | "gated" => Some(Warning::Gates),
        "lights" | "flashers" => Some(Warning::Lights),
        "passive" | "crossbucks" => Some(Warning::Passive),
        _ => None,
    }
}

/// The railway a `feature` stage puts on the route, its main record at
/// `at_mi`. `None` for a name that is not a staged feature.
pub fn staged_rail(feature: &str, at_mi: f64, warning: Warning) -> Option<RouteRail> {
    let rail = match feature {
        "rail_crossing" => RouteRail {
            crossings: vec![RouteCrossing {
                at_mi,
                id: "staged:crossing".into(),
                warning,
                horn: Horn::Sounded,
                line: staged_line("crossing"),
                angle_deg: 90.0,
                devices: Vec::new(),
            }],
            ..Default::default()
        },
        "rail_beside" => RouteRail {
            beside: vec![RouteBeside {
                from_mi: at_mi,
                to_mi: at_mi + BESIDE_MI,
                left: false,
                offset_ft: 120.0,
                line: staged_line("beside"),
                side_crossings: vec![
                    SideCrossing {
                        at_mi: at_mi + 1.5,
                        warning: Warning::Gates,
                        horn: Horn::Sounded,
                    },
                    SideCrossing {
                        at_mi: at_mi + 3.5,
                        warning: Warning::Passive,
                        horn: Horn::Sounded,
                    },
                ],
            }],
            ..Default::default()
        },
        "rail_bridge" => RouteRail {
            separations: vec![
                RouteSeparation {
                    at_mi,
                    id: "staged:over".into(),
                    rail_over: true,
                    line: staged_line("over"),
                    angle_deg: 80.0,
                },
                RouteSeparation {
                    at_mi: at_mi + UNDER_AFTER_MI,
                    id: "staged:under".into(),
                    rail_over: false,
                    line: staged_line("under"),
                    angle_deg: 90.0,
                },
            ],
            ..Default::default()
        },
        _ => return None,
    };
    Some(rail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_staged_feature_builds_a_railway() {
        for feature in STAGED_FEATURES {
            let rail = staged_rail(feature, 3.0, Warning::Gates).expect(feature);
            assert!(!rail.is_empty(), "{feature}");
        }
        assert!(staged_rail("river", 3.0, Warning::Gates).is_none());
        let bridge = staged_rail("rail_bridge", 3.0, Warning::Gates).unwrap();
        assert!(bridge.crossings.is_empty(), "a bridge never blocks");
    }
}
