//! One simulated train: its consist, where its track runs, where it is on
//! it, and the sounds it makes.
//!
//! A track is a straight line in the road's frame. For a crossing or a
//! separation it passes through the crossing point at the record's angle;
//! beside the road it runs parallel at the record's offset. That is all the
//! map gives, so the line is exact at the crossing and an approximation away
//! from it.

use super::horn::Horn;
use super::route::{LineFacts, Traffic};
use super::scene::{
    self, Cover, Event, EventKind, HornModel, Place, Service, Source, SourceKind, TrainFacts,
};

pub const FT_PER_MI: f64 = 5_280.0;
pub const FPS_PER_MPH: f64 = 5_280.0 / 3_600.0;
/// A train is in hearing while any part of it is this close to the cab:
/// the horn's listing distance (`SourceKind::hearing_ft`).
pub const HEARING_FT: f64 = 7_920.0;

/// Where one train is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrainPhase {
    /// Drawn, not yet in hearing.
    #[default]
    Scheduled,
    Approaching,
    /// The head is level with the truck, or on the crossing.
    Passing,
    /// The last car is past.
    Departing,
    /// Out of hearing: removed.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseEvent {
    InHearing,
    HeadLevel,
    LastCarPast,
    OutOfHearing,
}

impl TrainPhase {
    pub fn next(self, event: PhaseEvent) -> Self {
        use PhaseEvent::*;
        use TrainPhase::*;
        match (self, event) {
            (Scheduled, InHearing) => Approaching,
            (Scheduled | Approaching, HeadLevel) => Passing,
            (Passing, LastCarPast) => Departing,
            (Departing, OutOfHearing) => Gone,
            // A train drawn already across, or one that never came into
            // hearing, ends without passing through every phase.
            (Scheduled | Approaching, OutOfHearing) => Gone,
            _ => self,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Approaching => "approaching",
            Self::Passing => "passing",
            Self::Departing => "departing",
            Self::Gone => "gone",
        }
    }
}

/// The kind of train, which sets its length, its engine's effort and how
/// fast it may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consist {
    Intermodal,
    /// Unit coal or grain.
    Unit,
    Mixed,
    /// A short local.
    Local,
    Passenger,
}

/// A row of the consist table. Lengths are assumed, from common practice on
/// North American class I lines; car length is a 60-foot average car.
pub struct ConsistRow {
    pub consist: Consist,
    pub name: &'static str,
    pub min_cars: u32,
    pub max_cars: u32,
    pub car_ft: f64,
    pub locos: u32,
    /// Engine effort at steady speed, 0 to 1 (assumed).
    pub effort: f64,
    /// Default speed where the record has none (assumed).
    pub default_mph: f64,
}

pub const LOCO_FT: f64 = 74.0;

pub const CONSISTS: [ConsistRow; 5] = [
    ConsistRow {
        consist: Consist::Intermodal,
        name: "intermodal",
        min_cars: 40,
        max_cars: 110,
        car_ft: 70.0,
        locos: 3,
        effort: 0.8,
        default_mph: 55.0,
    },
    ConsistRow {
        consist: Consist::Unit,
        name: "unit",
        min_cars: 90,
        max_cars: 125,
        car_ft: 55.0,
        locos: 3,
        effort: 0.9,
        default_mph: 45.0,
    },
    ConsistRow {
        consist: Consist::Mixed,
        name: "mixed",
        min_cars: 40,
        max_cars: 100,
        car_ft: 60.0,
        locos: 2,
        effort: 0.7,
        default_mph: 45.0,
    },
    ConsistRow {
        consist: Consist::Local,
        name: "local",
        min_cars: 5,
        max_cars: 30,
        car_ft: 60.0,
        locos: 1,
        effort: 0.5,
        default_mph: 25.0,
    },
    ConsistRow {
        consist: Consist::Passenger,
        name: "passenger",
        min_cars: 4,
        max_cars: 10,
        car_ft: 85.0,
        locos: 1,
        effort: 0.6,
        default_mph: 79.0,
    },
];

pub fn row(consist: Consist) -> &'static ConsistRow {
    CONSISTS
        .iter()
        .find(|r| r.consist == consist)
        .unwrap_or(&CONSISTS[2])
}

/// The freight consists a line may carry.
pub fn freight_consists(traffic: Traffic) -> &'static [Consist] {
    match traffic {
        Traffic::Shared | Traffic::PassengerOnly => {
            &[Consist::Intermodal, Consist::Unit, Consist::Mixed]
        }
        Traffic::Freight => &[
            Consist::Intermodal,
            Consist::Unit,
            Consist::Mixed,
            Consist::Local,
        ],
    }
}

/// The chance a train drawn on `line` is a passenger train. A passenger-only
/// line draws nothing else. Otherwise the read figure over the day's total,
/// capped at one; a line with no figure never draws one (owner rule:
/// passenger trains only where service is confirmed, and the read count is
/// the confirmation).
pub fn passenger_share(line: &LineFacts) -> f64 {
    if line.traffic == Traffic::PassengerOnly {
        return 1.0;
    }
    let Some(p) = line.passenger_per_day.filter(|p| *p > 0.0) else {
        return 0.0;
    };
    let total = line.trains_day + line.trains_night;
    if total <= 0.0 {
        1.0
    } else {
        (p / total).min(1.0)
    }
}

/// The consist of a train drawn on `line`, from one uniform draw `u` in
/// `[0, 1)`: a passenger train below the line's share, otherwise one of its
/// freight consists, evenly.
pub fn consist_for(line: &LineFacts, u: f64) -> Consist {
    let share = passenger_share(line);
    if u < share {
        return Consist::Passenger;
    }
    let kinds = freight_consists(line.traffic);
    let rest = ((u - share) / (1.0 - share)).clamp(0.0, 1.0);
    kinds[((rest * kinds.len() as f64) as usize).min(kinds.len() - 1)]
}

/// The straight line a train runs on, in the road's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    /// The route mile where the line crosses the road, or the mile the
    /// track's own distance is counted from when it runs beside.
    pub at_mi: f64,
    /// Feet to the driver's right of the road's centre where `s` is 0.
    pub right_ft: f64,
    /// The line's direction against the road's forward direction, degrees:
    /// 0 runs with the road, 90 crosses it square to the right.
    pub angle_deg: f64,
    /// Height of the rails above the road.
    pub up_ft: f64,
    pub cover: Cover,
    /// The track is on a bridge over the road.
    pub on_bridge: bool,
}

impl Track {
    /// The point `s` feet along the track, as (ahead of the cab, right of
    /// the cab), for a truck at `truck_mi`.
    pub fn point(&self, s: f64, truck_mi: f64) -> (f64, f64) {
        let rad = self.angle_deg.to_radians();
        let ahead0 = (self.at_mi - truck_mi) * FT_PER_MI;
        (ahead0 + s * rad.cos(), self.right_ft + s * rad.sin())
    }

    /// The track distance level with the cab: the foot of the
    /// perpendicular from the cab to the line.
    pub fn nearest_s(&self, truck_mi: f64) -> f64 {
        let rad = self.angle_deg.to_radians();
        let ahead0 = (self.at_mi - truck_mi) * FT_PER_MI;
        -(ahead0 * rad.cos() + self.right_ft * rad.sin())
    }

    /// The track direction as a unit vector (ahead, right).
    pub fn dir(&self) -> (f64, f64) {
        let rad = self.angle_deg.to_radians();
        (rad.cos(), rad.sin())
    }
}

/// One train on one track.
#[derive(Debug, Clone, PartialEq)]
pub struct Train {
    /// Stable for the train's life: the `owner` of its sound sources.
    pub id: u32,
    pub consist: Consist,
    pub phase: TrainPhase,
    pub track: Track,
    /// Track feet of the locomotive's front.
    pub head_s: f64,
    /// +1 when the train runs toward larger `s`.
    pub dir: f64,
    pub speed_mph: f64,
    pub length_ft: f64,
    /// Track feet of the crossings this train sounds its horn for, each with
    /// its horn. Empty where the horn is not used.
    pub horn_points: Vec<(f64, Horn)>,
    /// The track feet where axle hits are heard: the crossing for a crossing
    /// or separation, `None` beside the road (the nearest joint is used).
    pub clack_at_s: Option<f64>,
    /// The axle groups that had passed `clack_at_s` (or the nearest joint)
    /// last frame.
    pub axles_past: i64,
    pub horn_model: HornModel,
}

impl Train {
    pub fn tail_s(&self) -> f64 {
        self.head_s - self.dir * self.length_ft
    }

    /// The track feet between the head and the tail, in increasing order.
    pub fn span(&self) -> (f64, f64) {
        let tail = self.tail_s();
        (self.head_s.min(tail), self.head_s.max(tail))
    }

    /// Whether any part of the train is over track foot `s`.
    pub fn covers(&self, s: f64) -> bool {
        let (lo, hi) = self.span();
        s >= lo && s <= hi
    }

    /// Feet from the cab to the nearest part of the train.
    pub fn distance_ft(&self, truck_mi: f64) -> f64 {
        let (lo, hi) = self.span();
        let s = self.track.nearest_s(truck_mi).clamp(lo, hi);
        let (a, r) = self.track.point(s, truck_mi);
        a.hypot(r)
    }

    /// Advance `dt` seconds on the clock the train runs on.
    pub fn advance(&mut self, dt: f64) {
        self.head_s += self.dir * self.speed_mph * FPS_PER_MPH * dt;
    }

    /// Move the phase machine on from where the train now is.
    pub fn update_phase(&mut self, truck_mi: f64) {
        let near = self.distance_ft(truck_mi) <= HEARING_FT;
        let level_s = self
            .clack_at_s
            .unwrap_or_else(|| self.track.nearest_s(truck_mi));
        let head_past = (self.head_s - level_s) * self.dir >= 0.0;
        let tail_past = (self.tail_s() - level_s) * self.dir >= 0.0;
        if near {
            self.phase = self.phase.next(PhaseEvent::InHearing);
        }
        if head_past {
            self.phase = self.phase.next(PhaseEvent::HeadLevel);
        }
        if tail_past {
            self.phase = self.phase.next(PhaseEvent::LastCarPast);
        }
        if !near && (tail_past || self.phase == TrainPhase::Departing) {
            self.phase = self.phase.next(PhaseEvent::OutOfHearing);
        }
    }

    fn velocity(&self) -> (f64, f64) {
        let (da, dr) = self.track.dir();
        let v = self.dir * self.speed_mph;
        (da * v, dr * v)
    }

    /// Where track foot `s` is, and how fast it closes on the cab.
    pub fn place_at(&self, s: f64, truck_mi: f64, truck_mph: f64) -> Place {
        let (ahead, right) = self.track.point(s, truck_mi);
        let (va, vr) = self.velocity();
        let (ra, rr) = (va - truck_mph, vr);
        let dist = ahead.hypot(right).max(1.0);
        Place {
            ahead_ft: ahead,
            right_ft: right,
            up_ft: self.track.up_ft,
            closing_mph: -(ahead * ra + right * rr) / dist,
            cover: self.track.cover,
            on_bridge: self.track.on_bridge,
        }
    }

    /// The phase as the scene names it; `None` while scheduled or gone.
    pub fn scene_phase(&self) -> Option<scene::TrainPhase> {
        match self.phase {
            TrainPhase::Approaching => Some(scene::TrainPhase::Approaching),
            TrainPhase::Passing => Some(scene::TrainPhase::Passing),
            TrainPhase::Departing => Some(scene::TrainPhase::Departing),
            TrainPhase::Scheduled | TrainPhase::Gone => None,
        }
    }

    /// What the scene says about this train.
    pub fn facts(&self, crossing: Option<u32>) -> Option<TrainFacts> {
        let r = row(self.consist);
        let cars = ((self.length_ft - f64::from(r.locos) * LOCO_FT) / r.car_ft)
            .round()
            .max(0.0);
        Some(TrainFacts {
            owner: self.id,
            service: if self.consist == Consist::Passenger {
                Service::Passenger
            } else {
                Service::Freight
            },
            horn: self.horn_model,
            locomotives: r.locos as u8,
            cars: cars.min(f64::from(u16::MAX)) as u16,
            length_ft: self.length_ft,
            speed_mph: self.speed_mph,
            phase: self.scene_phase()?,
            crossing,
        })
    }

    /// Advance the horns and list this frame's sources and one-shots. `dt`
    /// is the train's clock.
    pub fn sounds(
        &mut self,
        dt: f64,
        truck_mi: f64,
        truck_mph: f64,
        sources: &mut Vec<Source>,
        events: &mut Vec<Event>,
    ) {
        let head = self.head_s;
        let mut horn_on = false;
        let mut bell_on = false;
        for (at, horn) in &mut self.horn_points {
            let to_go = (*at - head) * self.dir;
            if horn.tick(dt, to_go, self.speed_mph) {
                horn_on = true;
            }
            if horn.call.active() || (-200.0..0.0).contains(&to_go) {
                bell_on = true;
            }
        }
        if self.track.cover == Cover::Tunnel || self.scene_phase().is_none() {
            return;
        }
        let r = row(self.consist);
        let mut push = |kind: SourceKind, s: f64, effort: f64| {
            let place = self.place_at(s, truck_mi, truck_mph);
            if place.distance_ft() <= kind.hearing_ft() {
                sources.push(Source {
                    kind,
                    owner: self.id,
                    place,
                    effort,
                    line_source: kind == SourceKind::Cars,
                });
            }
        };
        push(SourceKind::Engine, head, r.effort);
        if horn_on {
            push(SourceKind::Horn, head, 1.0);
        }
        if bell_on {
            push(SourceKind::LocoBell, head, 1.0);
        }
        let (lo, hi) = self.span();
        let near = self.track.nearest_s(truck_mi).clamp(lo, hi);
        let cars_effort = (self.speed_mph / 70.0).clamp(0.0, 1.0);
        push(SourceKind::Cars, near, cars_effort);
        // Axle groups: two trucks a car, at a tenth of the car from each end.
        let at = self.clack_at_s.unwrap_or(near);
        let behind = (head - at) * self.dir;
        let past = if behind < 0.0 {
            0
        } else {
            axle_count(behind.min(self.length_ft), r.car_ft)
        };
        let fresh = (past - self.axles_past).max(0);
        self.axles_past = past;
        let place = self.place_at(at, truck_mi, truck_mph);
        if place.distance_ft() <= SourceKind::Cars.hearing_ft() {
            for _ in 0..fresh.min(scene::MAX_EVENTS_PER_STEP as i64) {
                events.push(Event {
                    kind: EventKind::Clack,
                    owner: self.id,
                    place,
                    effort: cars_effort,
                });
            }
        }
    }
}

/// The horn a train carries: an assumption, because no source says. Road
/// power in the United States carries the five-chime, in Canada the
/// three-chime; a local takes one of the older horns.
pub fn horn_model(consist: Consist, canada: bool, id: u32) -> HornModel {
    match (consist, canada) {
        (Consist::Local, _) => match id % 3 {
            0 => HornModel::LeslieS3l,
            1 => HornModel::LeslieS5t,
            _ => HornModel::WabcoE2,
        },
        (_, true) => HornModel::NathanK3la,
        _ => HornModel::NathanK5la,
    }
}

/// Axle groups within `behind_ft` of the head.
fn axle_count(behind_ft: f64, car_ft: f64) -> i64 {
    let cars = (behind_ft / car_ft).floor();
    let rem = behind_ft - cars * car_ft;
    let mut n = cars as i64 * 2;
    if rem >= 0.1 * car_ft {
        n += 1;
    }
    if rem >= 0.9 * car_ft {
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::PhaseEvent::*;
    use super::TrainPhase::*;
    use super::*;

    #[test]
    fn transition_table() {
        let table = [
            (Scheduled, InHearing, Approaching),
            (Scheduled, HeadLevel, Passing),
            (Scheduled, LastCarPast, Scheduled),
            (Scheduled, OutOfHearing, Gone),
            (Approaching, HeadLevel, Passing),
            (Approaching, InHearing, Approaching),
            (Approaching, LastCarPast, Approaching),
            (Approaching, OutOfHearing, Gone),
            (Passing, LastCarPast, Departing),
            (Passing, OutOfHearing, Passing),
            (Passing, InHearing, Passing),
            (Departing, OutOfHearing, Gone),
            (Departing, HeadLevel, Departing),
            (Gone, InHearing, Gone),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn a_square_crossing_runs_across_the_road() {
        let track = Track {
            at_mi: 1.0,
            right_ft: 0.0,
            angle_deg: 90.0,
            up_ft: 0.0,
            cover: Cover::Open,
            on_bridge: false,
        };
        let (a, r) = track.point(100.0, 0.0);
        assert!((a - FT_PER_MI).abs() < 1e-6 && (r - 100.0).abs() < 1e-6);
        assert!(track.nearest_s(0.0).abs() < 1e-6);
    }

    #[test]
    fn axle_groups_are_two_per_car() {
        assert_eq!(axle_count(0.0, 60.0), 0);
        assert_eq!(axle_count(6.0, 60.0), 1);
        assert_eq!(axle_count(54.0, 60.0), 2);
        assert_eq!(axle_count(600.0, 60.0), 20);
    }

    #[test]
    fn passenger_runs_only_where_the_record_says_so() {
        for t in [Traffic::Freight, Traffic::Shared, Traffic::PassengerOnly] {
            assert!(!freight_consists(t).contains(&Consist::Passenger));
        }
    }

    fn line(traffic: Traffic, day: f64, night: f64, p: Option<f64>) -> LineFacts {
        LineFacts {
            traffic,
            trains_day: day,
            trains_night: night,
            passenger_per_day: p,
            ..Default::default()
        }
    }

    #[test]
    fn the_passenger_share_table() {
        use Traffic::*;
        let table = [
            // No figure: never a passenger train, whatever the traffic word.
            (line(Shared, 30.0, 10.0, None), 0.0),
            (line(Freight, 30.0, 10.0, None), 0.0),
            // A figure below the day's total: its share.
            (line(Shared, 30.0, 10.0, Some(10.0)), 0.25),
            (line(Freight, 3.0, 1.0, Some(1.0)), 0.25),
            // Equal to the total, above it, or a total of none: all of them.
            (line(Shared, 30.0, 10.0, Some(40.0)), 1.0),
            (line(Shared, 30.0, 10.0, Some(173.0)), 1.0),
            (line(Shared, 0.0, 0.0, Some(2.0)), 1.0),
            // A figure of nought is no confirmation.
            (line(Shared, 30.0, 10.0, Some(0.0)), 0.0),
            // A passenger-only line: only passenger trains.
            (line(PassengerOnly, 30.0, 10.0, None), 1.0),
        ];
        for (l, share) in table {
            assert!(
                (passenger_share(&l) - share).abs() < 1e-12,
                "{:?} {:?}: {} not {share}",
                l.traffic,
                l.passenger_per_day,
                passenger_share(&l)
            );
        }
    }

    #[test]
    fn the_draw_follows_the_share() {
        let shared = line(Traffic::Shared, 30.0, 10.0, Some(10.0));
        assert_eq!(consist_for(&shared, 0.0), Consist::Passenger);
        assert_eq!(consist_for(&shared, 0.249), Consist::Passenger);
        assert_ne!(consist_for(&shared, 0.25), Consist::Passenger);
        assert_eq!(consist_for(&shared, 0.999_999), Consist::Mixed);
        let none = line(Traffic::Shared, 30.0, 10.0, None);
        assert!((0..1000).all(|i| consist_for(&none, f64::from(i) / 1000.0) != Consist::Passenger));
        let freight = line(Traffic::Freight, 3.0, 1.0, None);
        assert_eq!(consist_for(&freight, 0.999_999), Consist::Local);
        let only = line(Traffic::PassengerOnly, 0.0, 0.0, None);
        assert_eq!(consist_for(&only, 0.999_999), Consist::Passenger);
    }
}
