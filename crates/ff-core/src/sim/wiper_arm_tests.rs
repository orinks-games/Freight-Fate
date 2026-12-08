use super::*;

fn tick(dt_s: f64, wipers: Wipers, engine_on: bool) -> ArmTick {
    ArmTick {
        dt_s,
        wipers,
        speed_mps: 0.0,
        engine_on,
    }
}

fn edges(turns: u32, parks: u32, relays: u32) -> ArmEdges {
    ArmEdges {
        turns,
        parks,
        relays,
    }
}

fn close(a: WiperArm, b: WiperArm) -> bool {
    match (a, b) {
        (WiperArm::Sweeping { phase: x }, WiperArm::Sweeping { phase: y })
        | (WiperArm::Stalled { phase: x }, WiperArm::Stalled { phase: y })
        | (WiperArm::Waiting { left_s: x }, WiperArm::Waiting { left_s: y }) => {
            (x - y).abs() < 1e-9
        }
        _ => a == b,
    }
}

/// Every edge of the table in the module doc: from, tick, to, edges.
#[test]
fn transition_table() {
    let low = WIPER_LOW_SWEEP_S;
    let high = WIPER_HIGH_SWEEP_S;
    let wait = intermittent_wait_s(0.0);
    let cases: Vec<(&str, WiperArm, ArmTick, WiperArm, ArmEdges)> = vec![
        (
            "parked, switch off",
            WiperArm::Parked,
            tick(0.1, Wipers::Off, true),
            WiperArm::Parked,
            edges(0, 0, 0),
        ),
        (
            "parked, engine off",
            WiperArm::Parked,
            tick(0.1, Wipers::Low, false),
            WiperArm::Parked,
            edges(0, 0, 0),
        ),
        (
            "parked, low starts",
            WiperArm::Parked,
            tick(low * 0.25, Wipers::Low, true),
            WiperArm::Sweeping { phase: 0.25 },
            edges(0, 0, 0),
        ),
        (
            "parked, intermittent starts with the relay",
            WiperArm::Parked,
            tick(low * 0.1, Wipers::Intermittent, true),
            WiperArm::Sweeping { phase: 0.1 },
            edges(0, 0, 1),
        ),
        (
            "sweeping, turn at the far end",
            WiperArm::Sweeping { phase: 0.4 },
            tick(low * 0.2, Wipers::Low, true),
            WiperArm::Sweeping { phase: 0.6 },
            edges(1, 0, 0),
        ),
        (
            "sweeping, engine off stalls in place",
            WiperArm::Sweeping { phase: 0.3 },
            tick(0.5, Wipers::Low, false),
            WiperArm::Stalled { phase: 0.3 },
            edges(0, 0, 0),
        ),
        (
            "sweeping, switch off finishes and parks",
            WiperArm::Sweeping { phase: 0.9 },
            tick(low * 0.5, Wipers::Off, true),
            WiperArm::Parked,
            edges(0, 1, 0),
        ),
        (
            "sweeping, intermittent parks then waits",
            WiperArm::Sweeping { phase: 0.9 },
            tick(low * 0.1 + 0.5, Wipers::Intermittent, true),
            WiperArm::Waiting { left_s: wait - 0.5 },
            edges(0, 1, 0),
        ),
        (
            "sweeping, low parks and goes again",
            WiperArm::Sweeping { phase: 0.9 },
            tick(low * 0.2, Wipers::Low, true),
            WiperArm::Sweeping { phase: 0.1 },
            edges(0, 1, 0),
        ),
        (
            "sweeping, high keeps the place at high speed",
            WiperArm::Sweeping { phase: 0.1 },
            tick(high * 0.2, Wipers::High, true),
            WiperArm::Sweeping { phase: 0.3 },
            edges(0, 0, 0),
        ),
        (
            "waiting, time runs out: relay and a new sweep",
            WiperArm::Waiting { left_s: 0.2 },
            tick(0.2 + low * 0.1, Wipers::Intermittent, true),
            WiperArm::Sweeping { phase: 0.1 },
            edges(0, 0, 1),
        ),
        (
            "waiting, still waiting",
            WiperArm::Waiting { left_s: 1.0 },
            tick(0.25, Wipers::Intermittent, true),
            WiperArm::Waiting { left_s: 0.75 },
            edges(0, 0, 0),
        ),
        (
            "waiting, low starts at once",
            WiperArm::Waiting { left_s: 1.0 },
            tick(low * 0.1, Wipers::Low, true),
            WiperArm::Sweeping { phase: 0.1 },
            edges(0, 0, 0),
        ),
        (
            "waiting, switch off parks",
            WiperArm::Waiting { left_s: 1.0 },
            tick(0.1, Wipers::Off, true),
            WiperArm::Parked,
            edges(0, 0, 0),
        ),
        (
            "waiting, engine off parks",
            WiperArm::Waiting { left_s: 1.0 },
            tick(0.1, Wipers::Intermittent, false),
            WiperArm::Parked,
            edges(0, 0, 0),
        ),
        (
            "stalled, engine still off",
            WiperArm::Stalled { phase: 0.3 },
            tick(1.0, Wipers::Low, false),
            WiperArm::Stalled { phase: 0.3 },
            edges(0, 0, 0),
        ),
        (
            "stalled, engine on carries on from there",
            WiperArm::Stalled { phase: 0.3 },
            tick(low * 0.1, Wipers::Low, true),
            WiperArm::Sweeping { phase: 0.4 },
            edges(0, 0, 0),
        ),
        (
            "stalled, engine on with the switch off finishes and parks",
            WiperArm::Stalled { phase: 0.7 },
            tick(low * 0.5, Wipers::Off, true),
            WiperArm::Parked,
            edges(0, 1, 0),
        ),
        (
            "no time passes, nothing moves",
            WiperArm::Sweeping { phase: 0.3 },
            tick(0.0, Wipers::Low, false),
            WiperArm::Sweeping { phase: 0.3 },
            edges(0, 0, 0),
        ),
    ];
    for (name, from, t, want, want_edges) in cases {
        let (got, got_edges) = from.next(t);
        assert!(close(got, want), "{name}: got {got:?}, want {want:?}");
        assert_eq!(got_edges, want_edges, "{name}");
    }
}

#[test]
fn ten_low_sweeps_make_ten_turns_and_ten_parks_at_any_frame_rate() {
    for dt in [1.0 / 240.0, 1.0 / 60.0, 0.05, 0.5] {
        let mut arm = WiperArm::Parked;
        let mut total = ArmEdges::default();
        let steps = (10.0 * WIPER_LOW_SWEEP_S / dt).round() as usize;
        for _ in 0..steps {
            let (next, e) = arm.next(tick(dt, Wipers::Low, true));
            arm = next;
            total.turns += e.turns;
            total.parks += e.parks;
        }
        // Float rounding can leave the tenth park a hair short.
        if total.parks == 9 {
            let (_, e) = arm.next(tick(1e-6, Wipers::Low, true));
            total.parks += e.parks;
        }
        assert_eq!((total.turns, total.parks), (10, 10), "dt {dt}");
    }
}

#[test]
fn intermittent_keeps_the_start_to_start_spacing() {
    for speed in [0.0, 15.0, 30.0] {
        let dt = 0.01;
        let mut arm = WiperArm::Parked;
        let mut starts = Vec::new();
        let mut t = 0.0;
        while t < 20.0 {
            let (next, e) = arm.next(ArmTick {
                dt_s: dt,
                wipers: Wipers::Intermittent,
                speed_mps: speed,
                engine_on: true,
            });
            if e.relays > 0 {
                starts.push(t);
            }
            arm = next;
            t += dt;
        }
        let want = intermittent_spacing_s(speed);
        for pair in starts.windows(2) {
            assert!(
                (pair[1] - pair[0] - want).abs() < 0.02,
                "speed {speed}: {starts:?}"
            );
        }
    }
}

#[test]
fn the_speeds_meet_the_federal_floor() {
    let low_cpm = 60.0 / WIPER_LOW_SWEEP_S;
    let high_cpm = 60.0 / WIPER_HIGH_SWEEP_S;
    assert!(high_cpm >= 45.0);
    assert!(low_cpm >= 20.0);
    assert!(high_cpm - low_cpm >= 15.0);
}

#[test]
fn names_for_the_agent_server() {
    assert_eq!(WiperArm::Parked.name(), "parked");
    assert_eq!(
        WiperArm::Sweeping { phase: 0.25 }.describe(),
        "sweeping 0.25"
    );
    assert_eq!(WiperArm::Waiting { left_s: 1.25 }.name(), "waiting");
    assert_eq!(WiperArm::Stalled { phase: 0.5 }.describe(), "stalled 0.50");
}
