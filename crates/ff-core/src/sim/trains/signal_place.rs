//! Where a crossing's signal sounds from (design rules, 2026-12-31).
//!
//! A crossing with no mapped device sounds from the crossing itself: on the
//! road's centre, at the track. That place is an approximation and is
//! labelled so. It is never put on the right, the left or a random side.
//!
//! A crossing with mapped devices sounds from one of them. Interface
//! version 1 carries one signal source per crossing, so the device is
//! chosen once, when the signal comes on for a pass: the device nearest the
//! cab whose side is known, or, with none of those, the nearest whose side
//! is not. The choice holds until the signal goes off, so the source never
//! jumps during a pass.

use super::route::{DeviceKind, RouteCrossing, WarningDevice};

// The data's names for the kinds, kept here with the other words only the
// data and the agent server use, never spoken.
impl DeviceKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Gate => "gate",
            Self::Lights => "lights",
            Self::Bell => "bell",
            Self::Signal => "signal",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "gate" => Self::Gate,
            "lights" => Self::Lights,
            "bell" => Self::Bell,
            "signal" => Self::Signal,
            _ => return None,
        })
    }
}

/// What the signal sounds from for one pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignalSource {
    /// No mapped device: the crossing itself, an approximation.
    #[default]
    Centre,
    /// The crossing's device at this index in `RouteCrossing::devices`.
    Device(usize),
}

/// The device to sound from for a pass starting with the cab
/// `track_ahead_ft` short of the track.
pub fn pick(crossing: &RouteCrossing, track_ahead_ft: f64) -> SignalSource {
    let distance =
        |d: &WarningDevice| (track_ahead_ft + d.along_ft).hypot(d.right_ft.unwrap_or(0.0));
    let nearest = |side_known: bool| {
        crossing
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d.right_ft.is_some() == side_known)
            .min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))
            .map(|(i, _)| i)
    };
    nearest(true)
        .or_else(|| nearest(false))
        .map_or(SignalSource::Centre, SignalSource::Device)
}

/// Where the source stands from the track: feet along the road past the
/// track, and feet to the right of the direction of travel.
pub fn offsets(crossing: &RouteCrossing, source: SignalSource) -> (f64, f64) {
    match source {
        SignalSource::Device(i) => crossing
            .devices
            .get(i)
            .map_or((0.0, 0.0), |d| (d.along_ft, d.right_ft.unwrap_or(0.0))),
        SignalSource::Centre => (0.0, 0.0),
    }
}

/// How the place is known: `mapped device`, `mapped device, side unknown`
/// or `approximate: crossing centre`.
pub fn kind_label(crossing: &RouteCrossing, source: SignalSource) -> &'static str {
    match source {
        SignalSource::Device(i) => match crossing.devices.get(i) {
            Some(d) if d.right_ft.is_some() => "mapped device",
            Some(_) => "mapped device, side unknown",
            None => "approximate: crossing centre",
        },
        SignalSource::Centre => "approximate: crossing centre",
    }
}

/// The agent server's and the tests' line: the label, the device's kind,
/// source and position, and where the signal sounds from for a cab
/// `track_ahead_ft` short of the track.
pub fn describe(crossing: &RouteCrossing, source: SignalSource, track_ahead_ft: f64) -> String {
    let (along, right) = offsets(crossing, source);
    let side = if right < 0.0 {
        format!("{:.0} ft left", -right)
    } else {
        format!("{right:.0} ft right")
    };
    let at = format!("{:.0} ft ahead, {side}", track_ahead_ft + along);
    match source {
        SignalSource::Device(i) if i < crossing.devices.len() => {
            let d = &crossing.devices[i];
            let read = if d.read_on.is_empty() {
                String::new()
            } else {
                format!(", read {}", d.read_on)
            };
            format!(
                "{} ({} {} at {:.6}, {:.6}{read}), {at}",
                kind_label(crossing, source),
                d.kind.name(),
                d.source,
                d.lat,
                d.lon
            )
        }
        _ => format!("{}, {at}", kind_label(crossing, source)),
    }
}

/// The status line for a crossing with mapped devices and no signal on:
/// no device is chosen, so none is named.
pub fn describe_idle(crossing: &RouteCrossing) -> String {
    format!(
        "{} {} mapped devices, no signal on",
        crossing.id,
        crossing.devices.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(along_ft: f64, right_ft: Option<f64>) -> WarningDevice {
        WarningDevice {
            kind: DeviceKind::Lights,
            source: "test:1".into(),
            along_ft,
            right_ft,
            ..Default::default()
        }
    }

    fn crossing(devices: Vec<WarningDevice>) -> RouteCrossing {
        RouteCrossing {
            devices,
            ..Default::default()
        }
    }

    #[test]
    fn no_device_is_the_crossing_centre() {
        let c = crossing(Vec::new());
        assert_eq!(pick(&c, 500.0), SignalSource::Centre);
        assert_eq!(offsets(&c, SignalSource::Centre), (0.0, 0.0));
        assert_eq!(
            describe(&c, SignalSource::Centre, 500.0),
            "approximate: crossing centre, 500 ft ahead, 0 ft right"
        );
    }

    #[test]
    fn a_side_known_device_beats_a_nearer_one_without_a_side() {
        let c = crossing(vec![device(-5.0, None), device(-30.0, Some(14.0))]);
        assert_eq!(pick(&c, 400.0), SignalSource::Device(1));
        // With no side known anywhere, the nearest to the cab: the gate
        // 25 ft short of the track, not the one 5 ft short.
        let only_centre_line = crossing(vec![device(-25.0, None), device(-5.0, None)]);
        assert_eq!(pick(&only_centre_line, 400.0), SignalSource::Device(0));
    }

    #[test]
    fn the_nearest_device_to_the_cab_is_chosen() {
        // One on each side of the track: the near one from short of it.
        let c = crossing(vec![device(30.0, Some(-14.0)), device(-30.0, Some(14.0))]);
        assert_eq!(pick(&c, 600.0), SignalSource::Device(1));
        assert_eq!(pick(&c, -10.0), SignalSource::Device(0));
    }

    #[test]
    fn the_left_reads_as_left() {
        let c = crossing(vec![device(-30.0, Some(-14.0))]);
        assert_eq!(
            describe(&c, SignalSource::Device(0), 530.0),
            "mapped device (lights test:1 at 0.000000, 0.000000), 500 ft ahead, 14 ft left"
        );
    }
}
