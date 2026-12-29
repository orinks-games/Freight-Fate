//! A gap that opens after the warning (#1135).
use ff_core::sim::traffic_manager::TrafficVehicle;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::base::Key;

use crate::states_driving_debris_pass_called_off::on_the_bench;
use crate::transcript_cruise_support::*;

fn change(h: &mut PlaytestHarness, key: Key, lane: i64) {
    h.press_key(key, None);
    assert_eq!(
        h.read_drive(|d| d.lane_change_target),
        Some(lane),
        "{:?}",
        spoken(h)
    );
    frames(h, 180, DT);
    assert_eq!(h.read_drive(|d| d.lane.lane), lane, "{:?}", spoken(h));
}

fn boxed_in(braking: bool) -> PlaytestHarness {
    let mut h = on_the_bench("Late Gap", 1.0);
    h.app.ctx.settings.automatic_emergency_braking = braking;
    // Actually leave the left lane so the mirror is watching it.
    change(&mut h, Key::Left, 1);
    change(&mut h, Key::Right, 0);
    h.clear_speech();
    h.with_drive(|d, _| {
        assert_eq!(d.lane_gap_watch, Some(1));
        let at = d.trip.position_mi - 0.005;
        d.trip.set_npc_vehicles(vec![TrafficVehicle::new(
            "bench:beside",
            at,
            65.0,
            65.0,
            0,
            "cruising",
            "car",
        )
        .with_lane(1)]);
        d.trip.stage_hazard("lane closure").unwrap();
    });
    frames(&mut h, 120, DT);
    assert!(
        said_any(&h, "Brake! A sudden lane closure. No lane open."),
        "{:?}",
        spoken(&h)
    );
    h.with_drive(|d, _| {
        assert!(d.hazard_in_lane && !d.hazard_dodgeable);
        assert_eq!(d.hazard_lane, 0);
        assert_eq!(d.lane_gap_blocker_key.as_deref(), Some("bench:beside"));
        assert!(d.hazard_deadline.is_some());
    });
    h
}

fn open_left(h: &mut PlaytestHarness) {
    h.with_drive(|d, _| d.trip.set_npc_vehicles(Vec::new()));
    frames(h, 60, DT);
    assert!(said_any(h, "Open on your left."), "{:?}", spoken(h));
    assert!(h.read_drive(|d| d.lane_gap_said_keys.contains("bench:beside")));
}

#[test]
fn a_completed_move_through_a_late_gap_clears_the_closure() {
    let mut h = boxed_in(false);
    open_left(&mut h);
    let remaining = h.read_drive(|d| d.hazard_deadline.unwrap());
    assert!(remaining > 3.0);
    change(&mut h, Key::Left, 1);
    let cleared = h.read_drive(|d| d.hazard_deadline.is_none());
    frames(&mut h, (remaining / DT).ceil() as usize, DT);
    assert!(!said_any(&h, "Collision"), "{:?}", spoken(&h));
    assert!(
        cleared && said_any(&h, "Clear of the lane closure."),
        "{:?}",
        spoken(&h)
    );
    assert_eq!(
        h.read_drive(|d| (d.truck().damage_pct, d.truck().cargo_damage_pct)),
        (0.0, 0.0)
    );
}

#[test]
fn a_gap_alone_does_not_cancel_automatic_braking() {
    let mut h = boxed_in(true);
    open_left(&mut h);
    frames(&mut h, 180, DT);
    assert!(
        h.read_drive(|d| d.aeb_brake > 0.0 && d.hazard_deadline.is_some()),
        "{:?}",
        spoken(&h)
    );
    assert!(h.read_drive(|d| d.automatic_braking_announced));
    change(&mut h, Key::Left, 1);
    assert!(h.read_drive(|d| d.hazard_deadline.is_none() && d.aeb_brake == 0.0 && !d.aeb_emergency));
    assert!(
        said_any(&h, "Clear of the lane closure."),
        "{:?}",
        spoken(&h)
    );
}

#[test]
fn a_closure_with_an_open_lane_still_gets_an_automatic_pass() {
    let mut h = on_the_bench("Open Gap", 1.0);
    h.with_drive(|d, _| {
        d.trip.stage_hazard("lane closure").unwrap();
    });
    frames(&mut h, 240, DT);
    assert!(said_any(&h, "Passing on the left."), "{:?}", spoken(&h));
    assert!(h.read_drive(|d| d.lane.lane == 1 && d.hazard_deadline.is_none()));
}

#[test]
fn moving_left_cannot_clear_stopped_traffic_across_the_road() {
    let mut h = boxed_in(false);
    h.with_drive(|d, _| {
        d.trip.stage_hazard("stopped traffic").unwrap();
    });
    frames(&mut h, 30, DT);
    assert!(h.read_drive(|d| d.hazard_names.len() == 2 && d.hazard_in_lane && !d.hazard_dodgeable));
    open_left(&mut h);
    change(&mut h, Key::Left, 1);
    let remaining = h.read_drive(|d| d.hazard_deadline.unwrap());
    frames(&mut h, (remaining / DT).ceil() as usize + 60, DT);
    assert!(said_any(&h, "Collision!"), "{:?}", spoken(&h));
    assert!(h.read_drive(|d| d.truck().damage_pct > 0.0));
}

#[test]
fn quiet_confirms_the_late_dodge_once_by_sound() {
    let mut h = boxed_in(false);
    open_left(&mut h);
    h.app.ctx.settings.driving_speech = "quiet".to_string();
    let log = h.app.record_audio();
    change(&mut h, Key::Left, 1);
    assert!(h.read_drive(|d| d.hazard_deadline.is_none()));
    assert!(!said_any(&h, "Clear of"));
    assert_eq!(
        log.borrow()
            .played
            .iter()
            .filter(|(key, _, _)| key == "events/hazard_clear")
            .count(),
        1
    );
}

#[test]
fn staying_in_the_closing_lane_still_costs_a_collision() {
    let mut h = boxed_in(false);
    open_left(&mut h);
    let remaining = h.read_drive(|d| d.hazard_deadline.unwrap());
    frames(&mut h, (remaining / DT).ceil() as usize + 60, DT);
    assert!(said_any(&h, "Collision!"), "{:?}", spoken(&h));
    assert!(h.read_drive(|d| d.truck().damage_pct > 0.0));
}
