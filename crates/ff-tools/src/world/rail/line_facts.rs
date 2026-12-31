//! A line's facts where a leg meets it: its traffic word, its trains by day
//! and night, its speed and passenger trains, each with how it is known.
//! Split out of `matching.rs`.

use super::export::{Confidence, Crossing, Position, Segment};
use super::matching::{line_key, usage_default, LineOut};

fn kmh_to_mph(kmh: f64) -> f64 {
    // Timetable speeds are whole miles an hour; the export carries km/h.
    (kmh / 1.609_344).round()
}

/// A Transport Canada row its own `Location` marks for removal: "Hwy 4 Sb -
/// Remove", "Removed", "duplicate to be removed" (READ). Its trains are
/// not trusted, so it is stored out of use with the conflict
/// `tc_marked_remove` (director, 2026-12-31, Milk River tc:51126 and
/// tc:51127): no newer source shows trains there.
pub fn marked_remove(c: &Crossing) -> bool {
    c.id.starts_with("tc:")
        && c.road
            .name
            .as_deref()
            .is_some_and(|n| n.to_lowercase().contains("remove"))
}

/// A line's facts, from the crossing's own counts where it has them.
pub fn line_facts(seg: &Segment, at: Option<&Crossing>) -> LineOut {
    let (dd, dn, dmph) = usage_default(seg.usage);
    let counts = at
        .and_then(|c| c.trains_per_day.as_ref())
        .filter(|t| t.day.is_some() || t.night.is_some())
        .or(seg
            .trains_per_day
            .as_ref()
            .filter(|t| t.day.is_some() || t.night.is_some()));
    let own = at
        .and_then(|c| c.trains_per_day.as_ref())
        .is_some_and(|t| t.day.is_some() || t.night.is_some());
    let (mut day, mut night, mut trains_kind) = match counts {
        Some(t) => (t.day.unwrap_or(0.0), t.night.unwrap_or(0.0), t.kind),
        None => (dd, dn, Confidence::Assumed),
    };
    // A Transport Canada row with no count of its own takes its line's
    // median of the rows that have one: DERIVED, its day and night split
    // assumed (director, 2026-12-31, Huron Central tc:49129).
    let tc_median =
        !own && counts.is_some_and(|t| t.source.contains("median of the Transport Canada"));
    if tc_median {
        trains_kind = Confidence::Derived;
    }
    // Passenger trains are kept apart from through trains: the row's own
    // figure where it states one, else the line's.
    let pass = at
        .and_then(|c| c.trains_per_day.as_ref())
        .filter(|t| t.passenger.is_some())
        .or(seg
            .trains_per_day
            .as_ref()
            .filter(|t| t.passenger.is_some()));
    let passenger = pass.and_then(|t| t.passenger);
    let passenger_kind = pass
        .and_then(|t| t.passenger_kind)
        .unwrap_or(Confidence::Read);
    // An assumed count never makes a crossing at grade block: it blocks on
    // its own row's count, or one derived from counted rows on its line
    // (director's ruling, 2026-12-30). Transport Canada's counts are
    // assumed only in their day and night split, so they stand.
    let class_assumed = counts
        .is_none_or(|t| t.kind == Confidence::Assumed && !t.source.contains("Transport Canada"));
    let zeroed = at.is_some_and(|c| c.position == Position::AtGrade) && !own && class_assumed;
    if zeroed {
        day = 0.0;
        night = 0.0;
    }
    // FRA's through counts include passenger trains (FRA Form 6180.71
    // guide, Part II Item 1.A), so the total is at least the passenger
    // figure; its day and night split is then assumed. Never where the
    // count was set to 0 above: a crossing decides its own verdict.
    let mut split_kind = counts
        .and_then(|t| t.split_kind)
        .or(tc_median.then_some(Confidence::Assumed));
    if let Some(p) = passenger.filter(|p| !zeroed && *p > day + night) {
        day = p / 2.0;
        night = p / 2.0;
        split_kind = Some(Confidence::Assumed);
    }
    let speed = at
        .and_then(|c| c.max_speed_kmh)
        .filter(|v| *v > 0.0)
        .map(|v| (v, Confidence::Read))
        .or(seg
            .max_speed_kmh
            .as_ref()
            .and_then(|s| s.freight.or(s.passenger))
            .filter(|v| *v > 0.0)
            .map(|v| (v, seg.confidence)));
    let (speed_mph, speed_kind) = match speed {
        Some((kmh, k)) => (kmh_to_mph(kmh), k),
        None => (dmph, Confidence::Assumed),
    };
    // A heritage or tourist line runs no simulated trains; the record stays,
    // its line out of use with the source named, like a disused one.
    let tourist_only = super::tourist::tourist_only(seg);
    let (traffic, conflict) = match &seg.heritage {
        _ if at.is_some_and(marked_remove) => ("out_of_use", Some("tc_marked_remove".to_string())),
        Some(h) => ("out_of_use", Some(h.clone())),
        None if tourist_only => ("out_of_use", Some("tourist_passenger_only".to_string())),
        None => (seg.traffic.name(), None),
    };
    // Where FRA's counts are read or derived, the traffic word follows
    // them (director, 2026-12-30): no passenger trains is freight, some is
    // shared, all is passenger only. The word another source gave is named.
    let fra_counted =
        counts.is_some_and(|t| t.kind != Confidence::Assumed && t.source.contains("FRA"));
    let mut traffic_conflict = seg.traffic_conflict.clone();
    let traffic = if fra_counted && conflict.is_none() && seg.traffic.carries_trains() && !zeroed {
        let word = super::fra_passenger::traffic_of_counts(day + night, passenger);
        if word != traffic {
            let source = if seg.id.starts_with("ov") {
                "locomotive"
            } else {
                "narn"
            };
            traffic_conflict = Some(format!("{source}_{traffic}"));
        }
        word
    } else {
        traffic
    };
    LineOut {
        track: line_key(seg),
        segment: seg.id.clone(),
        traffic,
        traffic_kind: seg.traffic_kind,
        traffic_confidence: seg.traffic_confidence.clone(),
        tracks: at
            .and_then(|c| c.main_tracks)
            .filter(|&t| t > 0)
            .unwrap_or(seg.tracks.max(1)),
        day,
        night,
        trains_kind,
        split_kind,
        passenger,
        passenger_kind,
        traffic_conflict,
        speed_mph,
        speed_kind,
        operator: seg.operator.clone().unwrap_or_default(),
        probe: (0.0, 0.0),
        conflict,
    }
}
