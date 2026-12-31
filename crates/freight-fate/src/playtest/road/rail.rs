//! Railways on a staged drive: the `rail_crossing`, `rail_beside` and
//! `rail_bridge` features, and the `rail` stage `start_at` can add to any
//! other feature (a crossing a mile past a customs booth).
//!
//! A route the map has railway records for offers those, in route order.
//! Elsewhere, or when `rail` names a mile, the railway is hand-made
//! (`ff_core::sim::trains::staged`) and put on the staged trip, at a mile
//! with no weigh station or customs booth within reach, so the fairness rule
//! that keeps trains away from enforcement does not decide the drive.

use ff_core::sim::trains::route::{DeviceKind, Warning, WarningDevice};
use ff_core::sim::trains::staged::{
    staged_rail, warning_named, BESIDE_MI, STAGED_FEATURES, UNDER_AFTER_MI,
};
use ff_core::sim::trip::Trip;
use serde_json::Value;

use super::{Hit, DEFAULT_LEAD_MI};

/// A railway put on the staged trip.
#[derive(Debug, Clone, PartialEq)]
pub struct RailStage {
    /// One of [`STAGED_FEATURES`].
    pub feature: String,
    /// Miles past the start, or `None` for the hit's own mile.
    pub ahead_mi: Option<f64>,
    pub warning: Warning,
    /// The first railway the truck reaches comes up with a train. A crossing
    /// still applies every fairness rule.
    pub train_due: bool,
    /// Hand-made warning devices for the crossing, in the frame of a record
    /// driven its own way: along the road past the track, right of travel.
    pub devices: Vec<WarningDevice>,
    /// Drive the crossing against its record's direction: the devices are
    /// turned the way a trip driving the leg backwards turns them.
    pub against: bool,
}

/// Whether `feature` is a staged railway.
pub fn is_rail_feature(feature: &str) -> bool {
    STAGED_FEATURES.contains(&feature)
}

/// How far from a weigh station or a booth a staged railway keeps, in miles
/// (assumed: two real minutes at 60 mph and some).
const CLEAR_OF_ENFORCEMENT_MI: f64 = 3.0;

/// The route's own railway records of the feature's kind, in route order,
/// or, on a route the map has none for, the first quiet mile with room for a
/// hand-made one.
pub fn rail_hits(trip: &mut Trip, origin: &str, destination: &str, feature: &str) -> Vec<Hit> {
    let total = trip.total_miles();
    let rail = &trip.trains.sim.rail;
    let real: Vec<(f64, f64, String)> = match feature {
        "rail_crossing" => rail
            .crossings
            .iter()
            .map(|c| {
                let warning = format!("{:?}", c.warning).to_lowercase();
                (c.at_mi, 0.0, format!("{} ({warning})", c.id))
            })
            .collect(),
        "rail_beside" => rail
            .beside
            .iter()
            .map(|b| {
                (
                    b.from_mi,
                    b.to_mi - b.from_mi,
                    format!(
                        "{} beside the road, {} side crossing(s)",
                        b.line.segment,
                        b.side_crossings.len()
                    ),
                )
            })
            .collect(),
        "rail_bridge" => rail
            .separations
            .iter()
            .map(|s| {
                let how = if s.rail_over {
                    "track over the road"
                } else {
                    "track under the road"
                };
                (s.at_mi, 0.0, format!("{} {how}", s.id))
            })
            .collect(),
        _ => Vec::new(),
    };
    if !real.is_empty() {
        return real
            .into_iter()
            .map(|(at, run, label)| {
                let (limit, _) = trip.speed_limit_at((at - DEFAULT_LEAD_MI).max(0.0));
                Hit {
                    origin: origin.to_string(),
                    destination: destination.to_string(),
                    at_mi: at,
                    total_mi: total,
                    magnitude: 0.0,
                    run_mi: run,
                    limit_mph: limit,
                    label,
                    trip_seed: None,
                    origin_location: None,
                }
            })
            .collect();
    }
    let after = match feature {
        "rail_beside" => BESIDE_MI + 1.0,
        "rail_bridge" => UNDER_AFTER_MI + 1.0,
        _ => 1.0,
    };
    let busy: Vec<f64> = trip
        .stops
        .iter()
        .filter(|s| s.stop_type == "weigh_station")
        .map(|s| s.at_mi)
        .chain(trip.border_booths.iter().map(|b| b.at_mi))
        .collect();
    let mut at = 4.0;
    while at + after < total {
        if busy
            .iter()
            .all(|b| (b - at).abs() > CLEAR_OF_ENFORCEMENT_MI)
        {
            let (limit, _) = trip.speed_limit_at((at - DEFAULT_LEAD_MI).max(0.0));
            return vec![Hit {
                origin: origin.to_string(),
                destination: destination.to_string(),
                at_mi: at,
                total_mi: total,
                magnitude: 0.0,
                run_mi: if feature == "rail_beside" {
                    BESIDE_MI
                } else {
                    0.0
                },
                limit_mph: limit,
                label: format!("staged {}", feature.replace('_', " ")),
                trip_seed: None,
                origin_location: None,
            }];
        }
        at += 0.5;
    }
    Vec::new()
}

/// Put the staged railway on the trip, the truck already at `start_mi`. A
/// hit on the route's own record keeps the route's railways.
pub fn stage(trip: &mut Trip, stage: &RailStage, hit: &Hit, start_mi: f64) {
    if stage.ahead_mi.is_none() && !hit.label.starts_with("staged") {
        trip.place_trains();
        if !stage.devices.is_empty() {
            let mut rail = trip.trains.sim.rail.clone();
            if let Some(c) = rail.crossings.iter_mut().min_by(|a, b| {
                (a.at_mi - hit.at_mi)
                    .abs()
                    .total_cmp(&(b.at_mi - hit.at_mi).abs())
            }) {
                c.devices = staged_devices(stage);
            }
            trip.set_route_rail(rail);
        }
        trip.trains.sim.force_draw = stage.train_due;
        return;
    }
    let at = stage.ahead_mi.map_or(hit.at_mi, |a| start_mi + a);
    let Some(mut rail) = staged_rail(&stage.feature, at, stage.warning) else {
        return;
    };
    if let Some(c) = rail.crossings.first_mut() {
        c.devices = staged_devices(stage);
    }
    trip.set_route_rail(rail);
    trip.trains.sim.force_draw = stage.train_due;
}

/// The stage's devices as the trip sees them.
fn staged_devices(stage: &RailStage) -> Vec<WarningDevice> {
    if stage.against {
        stage.devices.iter().map(WarningDevice::reversed).collect()
    } else {
        stage.devices.clone()
    }
}

/// One hand-made device: `kind`, `along_ft`, `right_ft` (a number, or null
/// for a side not known), and optionally `lat`, `lon` and `source`.
fn device_from(v: &Value) -> Result<WarningDevice, String> {
    let fields = v.as_object().ok_or("a rail device must be an object")?;
    for key in fields.keys() {
        if !["kind", "along_ft", "right_ft", "lat", "lon", "source"].contains(&key.as_str()) {
            return Err(format!(
                "a rail device has no field {key:?}; use kind, along_ft, right_ft, lat, lon, source"
            ));
        }
    }
    let kind = match fields.get("kind").and_then(Value::as_str) {
        None => DeviceKind::Signal,
        Some(k) => {
            DeviceKind::from_name(k).ok_or("device kind must be gate, lights, bell or signal")?
        }
    };
    let along_ft = fields
        .get("along_ft")
        .and_then(Value::as_f64)
        .ok_or("a rail device needs along_ft")?;
    let right_ft = match fields.get("right_ft") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_f64()
                .ok_or("device right_ft must be a number or null")?,
        ),
    };
    let num = |k: &str| fields.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    Ok(WarningDevice {
        kind,
        lat: num("lat"),
        lon: num("lon"),
        source: fields
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("staged:device")
            .to_string(),
        read_on: String::new(),
        along_ft,
        right_ft,
        derived: "assumed: hand-made for a staged drive".to_string(),
    })
}

/// The railway a `start_at` stages: the `rail` object, or the feature's
/// own when it is a rail feature. Read strictly.
pub fn from_json(feature: &str, rail: Option<&Value>) -> Result<Option<RailStage>, String> {
    let own = is_rail_feature(feature);
    let Some(rail) = rail else {
        return Ok(own.then(|| RailStage {
            feature: feature.to_string(),
            ahead_mi: None,
            warning: Warning::Gates,
            train_due: true,
            devices: Vec::new(),
            against: false,
        }));
    };
    let Some(fields) = rail.as_object() else {
        return Err("rail must be an object".to_string());
    };
    for key in fields.keys() {
        if ![
            "kind",
            "ahead_mi",
            "warning",
            "train_due",
            "devices",
            "against",
        ]
        .contains(&key.as_str())
        {
            return Err(format!(
                "rail has no field {key:?}; use kind, ahead_mi, warning, train_due, devices, \
                 against"
            ));
        }
    }
    let kind = match fields.get("kind").and_then(Value::as_str) {
        Some(kind) if is_rail_feature(kind) => kind.to_string(),
        Some(kind) => {
            return Err(format!(
                "rail kind {kind:?} must be one of {}",
                STAGED_FEATURES.join(", ")
            ))
        }
        None if own => feature.to_string(),
        None => return Err("rail needs kind on a feature that is not a railway".to_string()),
    };
    let ahead_mi = match fields.get("ahead_mi") {
        None => None,
        Some(v) => Some(
            v.as_f64()
                .filter(|mi| *mi >= 0.2)
                .ok_or("rail ahead_mi must be a number of at least 0.2")?,
        ),
    };
    if ahead_mi.is_none() && !own {
        return Err("rail needs ahead_mi on a feature that is not a railway".to_string());
    }
    let warning = match fields.get("warning").and_then(Value::as_str) {
        None => Warning::Gates,
        Some(name) => warning_named(name).ok_or("rail warning must be gates, lights or passive")?,
    };
    let train_due = fields
        .get("train_due")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let devices = match fields.get("devices") {
        None => Vec::new(),
        Some(v) => v
            .as_array()
            .ok_or("rail devices must be a list")?
            .iter()
            .map(device_from)
            .collect::<Result<_, _>>()?,
    };
    if !devices.is_empty() && kind != "rail_crossing" {
        return Err("rail devices belong to a rail_crossing".to_string());
    }
    let against = fields
        .get("against")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Some(RailStage {
        feature: kind,
        ahead_mi,
        warning,
        train_due,
        devices,
        against,
    }))
}
