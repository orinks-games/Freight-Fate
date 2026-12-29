use super::*;

fn correction(guide: &mut MonoGuidance, pan: f64, dt: f64) -> Option<Cue> {
    guide.correction(pan);
    guide.tick(dt)
}

#[test]
fn correction_repeats_without_chatter_and_never_overlaps_a_reversal() {
    let mut guide = MonoGuidance::default();
    assert_eq!(correction(&mut guide, -0.6, 0.04), None);
    assert_eq!(
        correction(&mut guide, -0.6, 0.05),
        Some(Cue::Correction(Side::Left)),
    );
    for i in 0..6 {
        let pan = if i % 2 == 0 { 0.8 } else { -0.8 };
        assert_eq!(correction(&mut guide, pan, 0.04), None);
    }
    assert_eq!(correction(&mut guide, 0.8, 0.10), None);
    assert_eq!(
        correction(&mut guide, 0.8, 0.03),
        Some(Cue::Correction(Side::Right)),
    );
    for _ in 0..7 {
        assert_eq!(correction(&mut guide, 0.8, 0.1), None);
    }
    assert_eq!(
        correction(&mut guide, 0.8, 0.1),
        Some(Cue::Correction(Side::Right)),
    );
    for pan in [0.09, 0.0, -0.09, f64::NAN] {
        assert_eq!(correction(&mut guide, pan, 1.0), None);
    }
}

#[test]
fn blind_spot_and_edge_take_one_turn_each_before_correction() {
    let mut guide = MonoGuidance::default();
    assert_eq!(
        correction(&mut guide, -0.75, 0.10),
        Some(Cue::Correction(Side::Left)),
    );
    guide.blind_spot(BlindSpotSide::Right);
    guide.edge(-0.9);
    guide.locator(-0.9);
    assert_eq!(correction(&mut guide, -0.75, 0.10), None);
    guide.edge(-0.9);
    assert_eq!(
        correction(&mut guide, -0.75, 0.28),
        Some(Cue::BlindSpot(Side::Right)),
    );
    guide.edge(-0.9);
    assert_eq!(
        correction(&mut guide, -0.75, 0.38),
        Some(Cue::Edge(Side::Left)),
    );
    assert_eq!(
        correction(&mut guide, -0.75, 0.38),
        Some(Cue::Correction(Side::Left)),
    );
}

#[test]
fn duplicate_hazard_expires_and_cleanup_drops_pending_signals() {
    let mut guide = MonoGuidance::default();
    guide.blind_spot(BlindSpotSide::Left);
    assert_eq!(guide.tick(0.01), Some(Cue::BlindSpot(Side::Left)));
    guide.blind_spot(BlindSpotSide::Left);
    assert_eq!(guide.tick(0.23), None);
    assert_eq!(guide.tick(0.23), None);
    assert_eq!(guide.tick(0.40), None);
    guide.blind_spot(BlindSpotSide::Right);
    assert_eq!(guide.clear(), Some(MONO_LEFT_KEY));
    assert_eq!(guide.tick(1.0), None);
    assert_eq!(guide.clear(), None);
}

#[test]
fn locator_has_a_neutral_tock_and_yields_to_a_steering_correction() {
    let mut guide = MonoGuidance::default();
    guide.locator(0.7);
    assert_eq!(guide.tick(0.01), Some(Cue::Locator(Some(Side::Right))));
    guide.locator(-0.7);
    assert_eq!(correction(&mut guide, 0.7, 0.01), None);
    assert_eq!(
        correction(&mut guide, 0.7, 0.37),
        Some(Cue::Correction(Side::Right)),
    );
    guide.locator(0.02);
    assert_eq!(guide.tick(0.90), Some(Cue::Locator(None)));
}
