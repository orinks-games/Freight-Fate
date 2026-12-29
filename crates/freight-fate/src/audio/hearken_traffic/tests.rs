use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
use ff_core::wav::pcm16_wav;
use hearken::audio::{KiraBackend, PanLaw, RecordingBackend};

use super::*;
use crate::audio::CH_TRAFFIC_BED;

#[test]
fn fixed_pass_edits_keep_the_lane_and_leave_mono_on_the_dry_source() {
    use ListeningMode::{Headphones, Mono, Speakers};
    let patrol = "traffic/trooper_pass";
    let car = "traffic/car_pass";
    assert_eq!(
        pass_field(patrol, -0.55, Headphones),
        Some("traffic/field/patrol_headphones")
    );
    assert_eq!(
        pass_field(car, 0.5, Speakers),
        Some("traffic/field/overtake_speakers")
    );
    assert_eq!(pass_field(patrol, 0.0, Headphones), None);
    assert_eq!(pass_field(patrol, 0.5, Speakers), None);
    assert_eq!(pass_field(car, -0.5, Headphones), None);
    assert_eq!(pass_field(patrol, -0.55, Mono), None);
    assert_eq!(pass_field(car, 0.5, Mono), None);
}

fn probe(key: &str) {
    let signal: Vec<i16> = (0..8192)
        .map(|i| ((i * 7919) % 5000 - 2500) as i16)
        .collect();
    register_generated_sound(key, pcm16_wav(&signal, 1, 48000), "wav");
}

fn source(engine: &HearkenBackend, i: usize) -> HeadphoneSource {
    let Some(Insert::Headphones(source)) = engine.pool().bus_insert(BUSES[i]) else {
        panic!("missing traffic insert on slot {i}")
    };
    source.clone()
}

#[test]
fn only_the_three_nearby_vehicles_follow_their_own_angles() {
    let (backend, log) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    let keys = [
        "probe/left",
        "probe/front",
        "probe/right",
        "probe/road",
        "probe/new",
    ];
    for key in keys {
        probe(key);
    }
    for (i, angle) in [-90.0, 0.0, 150.0].into_iter().enumerate() {
        let channel = CH_TRAFFIC_SOUNDS[i];
        engine.start_loop(channel, keys[i], 0.4, 0);
        engine.position_traffic(channel, 0.0, Some(angle));
        assert!(log.inserted(log.channel_of(keys[i]).unwrap()));
    }
    engine.start_loop(CH_TRAFFIC_BED, keys[3], 0.5, 0);
    assert!(traffic_bus(CH_TRAFFIC_BED).is_none());
    assert!(matches!(
        engine
            .pool()
            .bus_insert(crate::audio::hearken_powertrain::EXTERIOR_BUS),
        Some(Insert::CabSpeakers(_))
    ));
    let departing = source(&engine, 0);
    let slot = CH_TRAFFIC_SOUNDS[0];
    engine.start_loop(slot, keys[4], 0.4, 150);
    assert_eq!(source(&engine, 0).azimuth(), None);
    engine.position_traffic(slot, 0.5, Some(40.0));
    assert_eq!(departing.azimuth(), Some(-90.0));
    assert_eq!(source(&engine, 0).azimuth(), Some(40.0));
    assert_eq!(source(&engine, 1).azimuth(), Some(0.0));
    assert_eq!(source(&engine, 2).azimuth(), Some(150.0));
    for key in keys {
        unregister_generated_sound(key);
    }
}

#[test]
fn a_live_vehicle_can_switch_from_balance_to_headphones_and_back() {
    let key = "probe/moving_car";
    probe(key);
    let backend = KiraBackend::offline(48000)
        .unwrap()
        .with_pan_law(PanLaw::Balance);
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    let slot = CH_TRAFFIC_SOUNDS[0];
    engine.start_loop(slot, key, 0.65, 0);
    let sound = engine.loops[&slot].sound;
    let mut listen = |pan, angle| {
        engine.position_traffic(slot, pan, angle);
        let frames = engine.audio.render(8192).unwrap();
        assert_eq!(engine.loops[&slot].sound, sound);
        let energy = |ear: usize| frames[2048..].iter().map(|x| x[ear].powi(2)).sum::<f32>();
        assert!(energy(0) > 0.001 && energy(1) > 0.001);
        energy(0) / energy(1)
    };
    // The far ear must hear the simulated head shadow once. Leaving the
    // previous balance in the chain would attenuate it by another 12 dB.
    let stereo = listen(-0.75, None);
    assert!((15.5..16.5).contains(&stereo), "{stereo}");
    let left = listen(-0.75, Some(-90.0));
    let right = listen(0.75, Some(90.0));
    assert!(left > 2.0 && right < 0.5, "{left}, {right}");
    assert!((left * right - 1.0).abs() < 0.08, "{left}, {right}");
    assert!((listen(0.75, None) * stereo - 1.0).abs() < 0.02);
    assert!((listen(0.0, Some(f64::NAN)) - 1.0).abs() < 0.001);
    unregister_generated_sound(key);
}

#[test]
fn wildlife_is_a_finite_positioned_voice_on_outside_volume_and_stops_with_the_world() {
    use crate::audio::{Audio as _, AudioEngine, VolumeUpdate};
    use hearken::audio::Call;

    let key = "probe/roadside_wildlife";
    probe(key);
    let (backend, log) = RecordingBackend::new();
    let mut engine =
        AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(backend))));
    engine.start_tracked_once(CH_WILDLIFE, key, 0.6);
    engine.set_traffic_position(CH_WILDLIFE, -0.5, Some(-40.0));
    let channel = log.channel_of(key).expect("played wildlife");
    assert!(log.inserted(channel));
    assert!(log.calls().iter().any(|call| matches!(call, Call::Play { channel: played, looping: false, .. } if *played == channel)));
    let backend = engine.hearken().unwrap();
    let Some(Insert::Headphones(source)) =
        backend.pool().bus_insert(traffic_bus(CH_WILDLIFE).unwrap())
    else {
        panic!("wildlife has its own positional insert");
    };
    let source = source.clone();
    engine.set_traffic_position(CH_WILDLIFE, -0.5, Some(-135.0));
    assert_eq!(source.azimuth(), Some(-135.0));
    assert_eq!(log.channel_of(key), Some(channel));
    engine.set_volumes(&VolumeUpdate::default().outside(0.0));
    assert_eq!(log.last_mix(channel).unwrap().gain, 0.0);
    engine.stop_world();
    assert!(engine.hearken().unwrap().loop_sound(CH_WILDLIFE).is_none());
    assert!(log
        .calls()
        .iter()
        .any(|call| matches!(call, Call::Stop { channel: stopped, .. } if *stopped == channel)));
    unregister_generated_sound(key);
}
