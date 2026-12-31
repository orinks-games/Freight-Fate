//! The railways a leg meets (`corridor.rail`), in the leg's native frame.
//!
//! Written by `cargo tools rail-layer` from a rail export
//! (`docs/rail-road-export-proposal.md`; the rule is in
//! `docs/train-activity-design.md`, "Matching a railway to a road"):
//!
//! ```text
//! "rail": {
//!   "crossings":   [{"at_mi", "id", "warning", "horn", "angle_deg", "road", "line", "matched"}],
//!   "separations": ["<at_mi> <id> over|under <angle_deg> <line>"],
//!   "beside":      ["<from_mi> <to_mi> left|right <offset_ft> | <line> | <side crossings>"],
//!   "export", "source"
//! }
//! ```
//!
//! `line` is one string, `"<segment> <traffic> tracks=N day=D night=N
//! trains=<kind> mph=S speed=<kind> [op=<operator>]"`, and a side crossing
//! is `"<at_mi> <warning> <horn>"`, a stretch's side crossings joined by
//! `"; "` into one string. Separations and stretches beside the road are
//! strings because there are many of them (the size budget in the design);
//! a stretch written as an object, `{"from_mi", "to_mi", "side",
//! "offset_ft", "line", "side_crossings"}`, reads too. A line may also carry
//! `traffic_kind=<kind>`, how its traffic word is known; it is checked but
//! not kept, since the simulation's line facts have no place for it yet.
//! It may carry `passenger=<trains>`, how many of the day's trains carry
//! passengers, where the federal rail layer marks passenger service; that
//! is kept beside the line facts, in [`LegRail::passenger`].
//! A line a second source calls out of use is written with traffic
//! `out_of_use` and `conflict=<reading>`, and is screened here like any line
//! with no trains. A crossing object may carry `"conflict": "<reason>"`,
//! a record the layer keeps but that must never block (`motorway_at_grade`:
//! the map says the road there is a motorway, which has no crossing at
//! grade); it is screened here too. Angles are measured from the leg's
//! heading in its own direction, clockwise to the track, 0 to 180. `side`
//! is the track's side heading from the leg's `from` city.
//!
//! Screened on the way in, never edited in the bake (`CLAUDE.md`,
//! "Provenance"): a crossing whose line carries no trains (no through
//! trains by day or night), a stretch beside the road shorter than its own
//! offset, a record off the leg's miles, or a line whose traffic carries no
//! trains is dropped and counted in [`LegRail::screened`].

use serde_json::Value;

use crate::data::world_models::DataError;
use crate::sim::trains::route::{
    DeviceKind, Horn, Kind, LineFacts, RouteBeside, RouteCrossing, RouteRail, RouteSeparation,
    SideCrossing, Traffic, Warning, WarningDevice,
};

/// How far past the leg's ends a record may sit: the projection rounds.
const END_SLACK_MI: f64 = 0.02;

/// The farthest a warning device may stand from its crossing, in feet: the
/// 50 m radius the map census searches (director, brief 05). A device
/// farther than its own search radius contradicts the record it belongs
/// to, and is screened.
pub const DEVICE_RADIUS_FT: f64 = 50.0 / 0.3048;

/// A crossing's `devices`, read strictly: a malformed device fails the
/// load like any bad record; a device farther than [`DEVICE_RADIUS_FT`]
/// from its crossing is screened and counted.
fn parse_devices(c: &Value, screened: &mut usize) -> Result<Vec<WarningDevice>, String> {
    let Some(list) = c.get("devices") else {
        return Ok(Vec::new());
    };
    let list = list.as_array().ok_or("devices must be a list")?;
    let mut out = Vec::new();
    for d in list {
        let kind = DeviceKind::from_name(s(d, "kind"))
            .ok_or_else(|| format!("device kind {:?}", s(d, "kind")))?;
        let (Some(lat), Some(lon), Some(along_ft)) = (f(d, "lat"), f(d, "lon"), f(d, "along_ft"))
        else {
            return Err("a device needs lat, lon and along_ft".into());
        };
        let right_ft = match d.get("right_ft") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or("device right_ft must be a number or null")?,
            ),
        };
        let source = s(d, "source");
        if source.is_empty() {
            return Err("a device needs its source".into());
        }
        if along_ft.hypot(right_ft.unwrap_or(0.0)) > DEVICE_RADIUS_FT {
            *screened += 1;
            continue;
        }
        out.push(WarningDevice {
            kind,
            lat,
            lon,
            source: source.to_string(),
            read_on: s(d, "read").to_string(),
            along_ft,
            right_ft,
            derived: s(d, "derived").to_string(),
        });
    }
    Ok(out)
}

/// A leg's whole layer, native frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LegRail {
    pub rail: RouteRail,
    /// Records the load screens dropped.
    pub screened: usize,
    /// Passenger trains a day by line segment, where a line string says.
    pub passenger: std::collections::BTreeMap<String, f64>,
}

/// The `passenger=` count of a line string.
pub fn passenger_of(line: &str) -> Option<f64> {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix("passenger="))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
}

pub fn traffic_name(t: Traffic) -> &'static str {
    match t {
        Traffic::Freight => "freight",
        Traffic::Shared => "shared",
        Traffic::PassengerOnly => "passenger_only",
    }
}

pub fn traffic_from(s: &str) -> Option<Traffic> {
    Some(match s {
        "freight" => Traffic::Freight,
        "shared" => Traffic::Shared,
        "passenger_only" => Traffic::PassengerOnly,
        _ => return None,
    })
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Read => "read",
        Kind::Derived => "derived",
        Kind::Assumed => "assumed",
    }
}

pub fn kind_from(s: &str) -> Option<Kind> {
    Some(match s {
        "read" => Kind::Read,
        "derived" => Kind::Derived,
        "assumed" => Kind::Assumed,
        _ => return None,
    })
}

pub fn warning_name(w: Warning) -> &'static str {
    match w {
        Warning::Gates => "gates",
        Warning::Lights => "lights",
        Warning::Passive => "passive",
    }
}

pub fn warning_from(s: &str) -> Option<Warning> {
    Some(match s {
        "gates" => Warning::Gates,
        "lights" => Warning::Lights,
        "passive" => Warning::Passive,
        _ => return None,
    })
}

pub fn horn_name(h: Horn) -> &'static str {
    match h {
        Horn::Sounded => "sounded",
        Horn::QuietZone => "quiet_zone",
        Horn::Unknown => "unknown",
    }
}

pub fn horn_from(s: &str) -> Option<Horn> {
    Some(match s {
        "sounded" => Horn::Sounded,
        "quiet_zone" => Horn::QuietZone,
        "unknown" => Horn::Unknown,
        _ => return None,
    })
}

/// Why a line string did not read, or `Ok(None)` when its traffic carries
/// no trains (screened, not an error).
pub fn parse_line(text: &str) -> Result<Option<LineFacts>, String> {
    let mut words = text.split_whitespace();
    let segment = words.next().ok_or("an empty line")?.to_string();
    let traffic = words.next().ok_or("a line with no traffic")?;
    let Some(traffic) = traffic_from(traffic) else {
        return Ok(None);
    };
    let mut line = LineFacts {
        segment,
        traffic,
        ..LineFacts::default()
    };
    let num = |k: &str, v: &str| -> Result<f64, String> {
        v.parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .ok_or(format!("{k}={v} is not a count"))
    };
    let mut passenger = None;
    for w in words {
        let (k, v) = w.split_once('=').ok_or(format!("{w:?} is not key=value"))?;
        match k {
            "tracks" => line.tracks = num(k, v)?.min(f64::from(u8::MAX)) as u8,
            "day" => line.trains_day = num(k, v)?,
            "night" => line.trains_night = num(k, v)?,
            "trains" => line.trains_kind = kind_from(v).ok_or(format!("trains={v}"))?,
            "mph" => line.speed_mph = num(k, v)?,
            "speed" => line.speed_kind = kind_from(v).ok_or(format!("speed={v}"))?,
            "op" => line.operator = v.to_string(),
            // How the traffic word is known. Checked here; the simulation's
            // line facts do not carry it yet.
            "traffic_kind" => {
                kind_from(v).ok_or(format!("traffic_kind={v}"))?;
            }
            // A second source that says no trains run; such a line's
            // traffic is `out_of_use`, so it never reaches this loop.
            "conflict" => {}
            // How sure a cited source is about the traffic; not kept yet.
            "traffic_confidence" => {}
            // Passenger trains of the day's total: checked here, and kept
            // in `LegRail::passenger`, since the simulation's line facts
            // have no place for it yet.
            "passenger" => passenger = Some(num(k, v)?),
            // How the passenger figure is known: read, derived or assumed.
            "passenger_kind" => {
                kind_from(v).ok_or(format!("passenger_kind={v}"))?;
            }
            // How the day and night split is known (a passenger figure is
            // for the whole day), and the traffic word another source gave
            // where the counts set it. Checked here, not kept.
            "split" => {
                kind_from(v).ok_or(format!("split={v}"))?;
            }
            "traffic_conflict" => {}
            _ => return Err(format!("unknown key {k:?}")),
        }
    }
    // FRA counts passenger trains inside the day's total, so a line saying
    // more passenger trains than trains in all contradicts itself: it is
    // screened, never trusted (director, 2026-12-30).
    if passenger.is_some_and(|p| p > line.trains_day + line.trains_night) {
        return Ok(None);
    }
    Ok(Some(line))
}

/// The line string [`parse_line`] reads.
pub fn line_text(l: &LineFacts) -> String {
    let mut t = format!(
        "{} {} tracks={} day={} night={} trains={} mph={} speed={}",
        l.segment,
        traffic_name(l.traffic),
        l.tracks,
        l.trains_day,
        l.trains_night,
        kind_name(l.trains_kind),
        l.speed_mph,
        kind_name(l.speed_kind)
    );
    if !l.operator.is_empty() {
        t.push_str(&format!(" op={}", l.operator));
    }
    t
}

fn f(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite())
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// Parse `corridor.rail`; empty when the leg has none.
/// A stretch's string as the object form, so both read the same way.
fn beside_object(text: &str) -> Option<Value> {
    let mut parts = text.splitn(3, " | ");
    let head: Vec<&str> = parts.next()?.split_whitespace().collect();
    let line = parts.next()?;
    let sides = parts.next().unwrap_or_default();
    let [from, to, side, offset] = head.as_slice() else {
        return None;
    };
    let n = |t: &str| t.parse::<f64>().ok();
    Some(serde_json::json!({
        "from_mi": n(from)?, "to_mi": n(to)?, "side": side, "offset_ft": n(offset)?,
        "line": line, "side_crossings": sides,
    }))
}

pub fn parse_rail(
    raw: Option<&Value>,
    leg_miles: f64,
    from_city: &str,
    to_city: &str,
) -> Result<LegRail, DataError> {
    let mut out = LegRail::default();
    let Some(raw) = raw.filter(|v| !v.is_null()) else {
        return Ok(out);
    };
    let err = |what: String| DataError::value(format!("{from_city} to {to_city} rail: {what}"));
    if !raw.is_object() {
        return Err(err("must be an object".into()));
    }
    let on_leg = |m: f64| (-END_SLACK_MI..=leg_miles + END_SLACK_MI).contains(&m);
    let list = |k: &str| {
        raw.get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let line_of = |v: &Value| -> Result<Option<LineFacts>, DataError> {
        parse_line(s(v, "line")).map_err(|e| err(format!("{}: {e}", s(v, "id"))))
    };
    for c in list("crossings") {
        // A crossing the layer keeps but names as a conflict, such as one
        // at grade on a motorway, never blocks.
        if c.get("conflict").is_some_and(Value::is_string) {
            out.screened += 1;
            continue;
        }
        let Some(line) = line_of(&c)? else {
            out.screened += 1;
            continue;
        };
        if let Some(p) = passenger_of(s(&c, "line")) {
            out.passenger.insert(line.segment.clone(), p);
        }
        let at_mi =
            f(&c, "at_mi").ok_or_else(|| err(format!("crossing {} has no at_mi", s(&c, "id"))))?;
        let carries = line.trains_day + line.trains_night > 0.0;
        if !on_leg(at_mi) || !carries {
            out.screened += 1;
            continue;
        }
        let devices = parse_devices(&c, &mut out.screened)
            .map_err(|e| err(format!("crossing {}: {e}", s(&c, "id"))))?;
        out.rail.crossings.push(RouteCrossing {
            at_mi: at_mi.clamp(0.0, leg_miles),
            id: s(&c, "id").to_string(),
            warning: warning_from(s(&c, "warning"))
                .ok_or_else(|| err(format!("warning {:?}", s(&c, "warning"))))?,
            horn: horn_from(s(&c, "horn"))
                .ok_or_else(|| err(format!("horn {:?}", s(&c, "horn"))))?,
            line,
            angle_deg: f(&c, "angle_deg").unwrap_or(90.0),
            devices,
        });
    }
    for c in list("separations") {
        let text = c.as_str().unwrap_or_default();
        let mut w = text.splitn(5, ' ');
        let (Some(at), Some(id), Some(pos), Some(angle), Some(line)) =
            (w.next(), w.next(), w.next(), w.next(), w.next())
        else {
            return Err(err(format!("separation {text:?}")));
        };
        let rail_over = match pos {
            "over" => true,
            "under" => false,
            other => {
                return Err(err(format!(
                    "separation {id}: {other:?} is not over or under"
                )))
            }
        };
        let (Ok(at_mi), Ok(angle_deg)) = (at.parse::<f64>(), angle.parse::<f64>()) else {
            return Err(err(format!("separation {text:?}")));
        };
        let passenger = passenger_of(line);
        let Some(line) = parse_line(line).map_err(|e| err(format!("{id}: {e}")))? else {
            out.screened += 1;
            continue;
        };
        if let Some(p) = passenger {
            out.passenger.insert(line.segment.clone(), p);
        }
        if !on_leg(at_mi) {
            out.screened += 1;
            continue;
        }
        out.rail.separations.push(RouteSeparation {
            at_mi: at_mi.clamp(0.0, leg_miles),
            id: id.to_string(),
            rail_over,
            line,
            angle_deg,
        });
    }
    for b in list("beside") {
        let b = match b.as_str() {
            Some(text) => beside_object(text).ok_or_else(|| err(format!("beside {text:?}")))?,
            None => b,
        };
        let Some(line) = line_of(&b)? else {
            out.screened += 1;
            continue;
        };
        if let Some(p) = passenger_of(s(&b, "line")) {
            out.passenger.insert(line.segment.clone(), p);
        }
        let (Some(from_mi), Some(to_mi), Some(offset_ft)) =
            (f(&b, "from_mi"), f(&b, "to_mi"), f(&b, "offset_ft"))
        else {
            return Err(err(
                "a stretch beside the road lacks from_mi, to_mi or offset_ft".into(),
            ));
        };
        let left = match s(&b, "side") {
            "left" => true,
            "right" => false,
            other => return Err(err(format!("side {other:?} is not left or right"))),
        };
        // Self-contradiction: "beside" for less road than the track is far.
        let short = (to_mi - from_mi) * 5280.0 < offset_ft;
        if to_mi <= from_mi || !on_leg(from_mi) || !on_leg(to_mi) || short {
            out.screened += 1;
            continue;
        }
        let mut side_crossings = Vec::new();
        let joined = s(&b, "side_crossings");
        for text in joined.split(';').map(str::trim).filter(|t| !t.is_empty()) {
            let w: Vec<&str> = text.split_whitespace().collect();
            let parsed = match w.as_slice() {
                [at, warning, horn] => at
                    .parse::<f64>()
                    .ok()
                    .zip(warning_from(warning))
                    .zip(horn_from(horn))
                    .map(|((at_mi, warning), horn)| SideCrossing {
                        at_mi,
                        warning,
                        horn,
                    }),
                _ => None,
            };
            match parsed {
                Some(sc)
                    if sc.at_mi >= from_mi - END_SLACK_MI && sc.at_mi <= to_mi + END_SLACK_MI =>
                {
                    side_crossings.push(sc)
                }
                Some(_) => out.screened += 1,
                None => return Err(err(format!("side crossing {text:?}"))),
            }
        }
        out.rail.beside.push(RouteBeside {
            from_mi: from_mi.max(0.0),
            to_mi: to_mi.min(leg_miles),
            left,
            offset_ft,
            line,
            side_crossings,
        });
    }
    out.rail
        .crossings
        .sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.rail
        .separations
        .sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.rail
        .beside
        .sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
    Ok(out)
}

/// The leg's railways for a trip heading `forward` (from the leg's `a`
/// city), starting at route mile `start`: miles moved to the route and
/// sides turned for a reverse trip. The angle needs no turn: a skewed
/// crossing looks the same from either way along the road. A crossing's
/// devices turn with the trip: on a reverse trip, past the track becomes
/// short of it, and right becomes left.
pub fn for_direction(rail: &RouteRail, leg_miles: f64, forward: bool, start: f64) -> RouteRail {
    let at = |m: f64| start + if forward { m } else { leg_miles - m };
    let mut out = RouteRail {
        crossings: rail
            .crossings
            .iter()
            .map(|c| RouteCrossing {
                at_mi: at(c.at_mi),
                devices: if forward {
                    c.devices.clone()
                } else {
                    c.devices.iter().map(WarningDevice::reversed).collect()
                },
                ..c.clone()
            })
            .collect(),
        separations: rail
            .separations
            .iter()
            .map(|s| RouteSeparation {
                at_mi: at(s.at_mi),
                ..s.clone()
            })
            .collect(),
        beside: rail
            .beside
            .iter()
            .map(|b| {
                let (x, y) = (at(b.from_mi), at(b.to_mi));
                let mut sides: Vec<SideCrossing> = b
                    .side_crossings
                    .iter()
                    .map(|s| SideCrossing {
                        at_mi: at(s.at_mi),
                        ..s.clone()
                    })
                    .collect();
                sides.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
                RouteBeside {
                    from_mi: x.min(y),
                    to_mi: x.max(y),
                    left: if forward { b.left } else { !b.left },
                    side_crossings: sides,
                    ..b.clone()
                }
            })
            .collect(),
    };
    out.crossings.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.separations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.beside.sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw() -> Value {
        json!({
            "crossings": [
                {"at_mi": 10.0, "id": "fra:1", "warning": "gates", "horn": "sounded", "angle_deg": 80.0,
                 "line": "narn:1 freight tracks=2 day=18 night=17 trains=read mph=60 speed=read op=UP"},
                {"at_mi": 20.0, "id": "fra:2", "warning": "lights", "horn": "sounded", "angle_deg": 90.0,
                 "line": "narn:2 freight tracks=1 day=0 night=0 trains=read mph=10 speed=read"}
            ],
            "separations": [
                "30 fra:3 over 60 narn:3 shared tracks=2 day=16 night=16 trains=read mph=70 speed=read"
            ],
            "beside": [
                "40 60 right 150 | narn:4 freight tracks=2 day=21 night=21 trains=derived mph=70 \
                 speed=derived traffic_kind=assumed | 45.5 gates sounded; 50.25 passive quiet_zone",
                {"from_mi": 70.0, "to_mi": 70.1, "side": "left", "offset_ft": 2000.0,
                 "line": "narn:7 freight tracks=1 day=2 night=1 trains=derived mph=25 speed=assumed"}
            ]
        })
    }

    #[test]
    fn the_layer_reads_and_screens() {
        let r = parse_rail(Some(&raw()), 100.0, "a", "b").unwrap();
        // fra:2 carries no trains; the 0.1 mi stretch is shorter than its
        // own 2,000 ft offset.
        assert_eq!(r.screened, 2);
        assert_eq!(r.rail.crossings.len(), 1);
        let c = &r.rail.crossings[0];
        assert_eq!(c.warning, Warning::Gates);
        assert_eq!(c.line.trains_day, 18.0);
        assert_eq!(c.line.operator, "UP");
        assert_eq!(c.line.trains_kind, Kind::Read);
        assert!(r.rail.separations[0].rail_over);
        assert_eq!(r.rail.separations[0].line.traffic, Traffic::Shared);
        let b = &r.rail.beside[0];
        assert!(!b.left);
        assert_eq!(b.side_crossings.len(), 2);
        assert_eq!(b.side_crossings[1].horn, Horn::QuietZone);
        assert_eq!(b.line.speed_kind, Kind::Derived);
    }

    /// A record at grade on a motorway is kept in the layer, named, and
    /// never blocks.
    #[test]
    fn a_crossing_named_as_a_conflict_never_blocks() {
        let mut v = raw();
        v["crossings"][0]["conflict"] = json!("motorway_at_grade");
        let r = parse_rail(Some(&v), 100.0, "a", "b").unwrap();
        assert!(r.rail.crossings.is_empty());
        assert_eq!(r.screened, 3);
    }

    #[test]
    fn a_reverse_trip_turns_miles_and_sides() {
        let r = parse_rail(Some(&raw()), 100.0, "a", "b").unwrap().rail;
        let back = for_direction(&r, 100.0, false, 5.0);
        assert_eq!(back.crossings[0].at_mi, 95.0);
        assert_eq!(back.crossings[0].angle_deg, 80.0);
        assert_eq!(back.separations[0].at_mi, 75.0);
        let b = &back.beside[0];
        assert_eq!((b.from_mi, b.to_mi), (45.0, 65.0));
        assert!(b.left);
        assert_eq!(b.side_crossings[0].at_mi, 54.75);
        let fwd = for_direction(&r, 100.0, true, 5.0);
        assert_eq!(fwd.crossings[0].at_mi, 15.0);
        assert_eq!(fwd.crossings[0].angle_deg, 80.0);
    }

    /// A crossing written before devices existed reads as it did, with no
    /// device; one with devices reads them, and a device farther from its
    /// crossing than the census radius is screened.
    #[test]
    fn a_crossing_reads_its_devices_and_an_old_one_reads_none() {
        let old = parse_rail(Some(&raw()), 100.0, "a", "b").unwrap();
        assert!(old.rail.crossings[0].devices.is_empty());
        let mut v = raw();
        v["crossings"][0]["devices"] = json!([
            {"kind": "lights", "lat": 39.84, "lon": -96.65, "source": "osm:node/1",
             "read": "2026-12-31", "along_ft": -28.5, "right_ft": 13.0,
             "derived": "derived: projected on the leg's way through the crossing node"},
            {"kind": "gate", "lat": 39.84, "lon": -96.65, "source": "osm:node/2",
             "read": "2026-12-31", "along_ft": -40.0, "right_ft": null, "derived": "derived"},
            {"kind": "bell", "lat": 39.85, "lon": -96.65, "source": "osm:node/3",
             "read": "2026-12-31", "along_ft": 400.0, "right_ft": 10.0, "derived": "derived"}
        ]);
        let r = parse_rail(Some(&v), 100.0, "a", "b").unwrap();
        let d = &r.rail.crossings[0].devices;
        assert_eq!(d.len(), 2, "the bell 400 ft off is screened");
        assert_eq!(r.screened, old.screened + 1);
        assert_eq!(d[0].kind, DeviceKind::Lights);
        assert_eq!(d[0].right_ft, Some(13.0));
        assert_eq!(d[0].source, "osm:node/1");
        assert_eq!(d[1].right_ft, None, "a centre-line gate has no side");
        let back = for_direction(&r.rail, 100.0, false, 0.0);
        let devices = &back.crossings[0].devices;
        assert_eq!(
            (devices[0].along_ft, devices[0].right_ft),
            (28.5, Some(-13.0))
        );
        assert_eq!((devices[1].along_ft, devices[1].right_ft), (40.0, None));
        // Malformed: an unknown kind, or no source.
        let mut bad = v.clone();
        bad["crossings"][0]["devices"][0]["kind"] = json!("mast");
        assert!(parse_rail(Some(&bad), 100.0, "a", "b").is_err());
        let mut bad = v;
        bad["crossings"][0]["devices"][0]["source"] = json!("");
        assert!(parse_rail(Some(&bad), 100.0, "a", "b").is_err());
    }

    #[test]
    fn a_bad_record_fails_the_load() {
        let bad = json!({"crossings": [{"at_mi": 1.0, "id": "x", "warning": "flags", "horn": "sounded",
            "line": "s freight tracks=1 day=1 night=1 trains=read mph=10 speed=read"}]});
        assert!(parse_rail(Some(&bad), 10.0, "a", "b").is_err());
        let line = json!({"crossings": [{"at_mi": 1.0, "id": "x", "warning": "gates", "horn": "sounded",
            "line": "s freight colour=blue"}]});
        assert!(parse_rail(Some(&line), 10.0, "a", "b").is_err());
    }

    #[test]
    fn the_line_string_round_trips() {
        let l = parse_line(
            "narn:9 shared tracks=2 day=3.5 night=1 trains=derived mph=79 speed=read op=BNSF",
        )
        .unwrap()
        .unwrap();
        assert_eq!(parse_line(&line_text(&l)).unwrap().unwrap(), l);
        assert!(parse_line("narn:9 out_of_use tracks=1").unwrap().is_none());
        // More passenger trains than trains in all: screened.
        let over =
            "narn:9 shared tracks=2 day=8 night=8 trains=read mph=79 speed=read passenger=173";
        assert!(parse_line(over).unwrap().is_none());
    }
}
