//! Audio-only fixture. No route, simulated crossing or career state.
use super::*;
use crate::audio::{Audio, AudioEngine, VolumeUpdate};
use ff_core::sim::trains::{scene::Source, scene_fixture::stopped_at_gated_crossing};
use hearken::audio::{GainCurve, KiraBackend, PanLaw};

const RATE: u32 = 48_000;
const BLOCK: usize = 2_432;

fn engine() -> AudioEngine {
    let mixer = KiraBackend::offline(RATE)
        .unwrap()
        .with_gain_curve(GainCurve::Linear)
        .with_pan_law(PanLaw::Balance);
    AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(mixer))))
}
fn source(kind: SourceKind, right_ft: f64) -> Source {
    Source {
        kind,
        owner: 1,
        place: Place {
            ahead_ft: 39.0,
            right_ft,
            ..Place::default()
        },
        effort: 0.58,
        line_source: kind == Cars,
    }
}
fn mix(window: f64, volume: f64) -> TrainMix {
    TrainMix {
        window,
        volume,
        ..Default::default()
    }
}
fn block(audio: &mut AudioEngine) -> Vec<[f32; 2]> {
    audio.update(BLOCK as f64 / f64::from(RATE));
    audio.hearken_mut().unwrap().audio.render(BLOCK).unwrap()
}
#[test]
fn distance_doppler_and_cover() {
    let mut s = source(Engine, 0.0);
    s.place.ahead_ft = 100.0;
    s.place.closing_mph = 180.0;
    let a = Position::new(&s.place, s.line_source).unwrap();
    assert_eq!(a.gain, 0.5);
    assert_eq!(a.pitch, 1.12);
    s.place.closing_mph = -180.0;
    s.line_source = true;
    let a = Position::new(&s.place, s.line_source).unwrap();
    assert_eq!(a.pitch, 0.88);
    assert!((a.gain - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
    s.place.cover = Cover::Town;
    assert!(Position::new(&s.place, s.line_source).unwrap().gain < a.gain);
    s.place.cover = Cover::Tunnel;
    assert!(Position::new(&s.place, s.line_source).is_none());
}

#[test]
fn warnings_win_and_abort_stops_shots_and_loops() {
    let mut audio = engine();
    let mut scene = stopped_at_gated_crossing(8.0, 8.1);
    let mut events = vec![
        Event {
            owner: 2,
            kind: Clack,
            effort: 1.0,
            place: Place::default()
        };
        LIMIT + 2
    ];
    events.push(Event {
        owner: 1,
        kind: GateDown,
        effort: 1.0,
        place: Place::default(),
    });
    scene.events.clear();
    audio.train_scene(&scene, &events, mix(0.4, 0.65));
    let active = &audio.hearken().unwrap().trains.active;
    assert_eq!(active.len(), LIMIT);
    for kind in [Bed(CrossingBell), Bed(Horn), Shot(GateDown)] {
        assert!(active.iter().any(|v| v.kind == kind));
    }
    for _ in 0..4 {
        block(&mut audio);
    }
    audio.stop_world();
    assert!(audio.hearken().unwrap().trains.active.is_empty());
    for _ in 0..5 {
        block(&mut audio);
    }
    assert!(block(&mut audio)
        .into_iter()
        .flatten()
        .all(|v| v.abs() < 1e-6));
}

#[test]
fn held_horn_reuses_handles_and_tracks_speech_and_window() {
    let mut audio = engine();
    let scene = SoundScene {
        sources: vec![source(Horn, 0.0)],
        ..Default::default()
    };
    let mut energy = [0.0; 3];
    let mut handles = Vec::new();
    for tick in 0..90 {
        if tick == 30 {
            audio.set_speech_duck(0.5);
        }
        if tick == 60 {
            audio.set_speech_duck(1.0);
        }
        audio.train_scene(&scene, &[], mix(if tick < 60 { 1.0 } else { 0.0 }, 0.7));
        let now: Vec<_> = audio
            .hearken()
            .unwrap()
            .trains
            .active
            .iter()
            .map(|v| v.sound)
            .collect();
        if tick == 0 {
            handles = now;
        } else {
            assert_eq!(handles, now);
        }
        let frames = block(&mut audio);
        if tick % 30 > 6 {
            energy[tick / 30] += frames.into_iter().flatten().map(|x| x * x).sum::<f32>();
        }
    }
    assert_eq!(handles.len(), 2);
    assert!(
        energy[0] > 0.1
            && energy[1] < 0.45 * energy[0]
            && energy[1] > 0.08 * energy[0]
            && energy[2] < 0.7 * energy[0],
        "{energy:?}"
    );
    audio.set_volumes(&VolumeUpdate::default().master(0.0));
    for _ in 0..6 {
        block(&mut audio);
    }
    assert!(block(&mut audio)
        .into_iter()
        .flatten()
        .all(|v| v.abs() < 1e-6));
    audio.train_scene(&scene, &[], mix(1.0, 0.0));
    assert!(audio.hearken().unwrap().trains.active.is_empty());
}

#[test]
fn every_master_and_filtered_variant_decodes_in_hearken() {
    let mut audio = engine();
    let backend = audio.hearken_mut().unwrap();
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/train-sound-manifest.json"
    ))
    .unwrap();
    for (key, meta) in manifest.as_object().unwrap() {
        let clip = backend
            .start_sfx(key, BUS, Start::ONCE)
            .unwrap_or_else(|| panic!("missing {key}"));
        let len = backend.audio.length_s(clip).unwrap();
        assert!(
            (len - meta["duration_s"].as_f64().unwrap()).abs() < 0.002,
            "{key} {len}"
        );
        let frames = backend.audio.render(BLOCK * 2).unwrap();
        assert!(
            frames.into_iter().flatten().any(|x| x.abs() > 0.001),
            "{key}"
        );
        backend.audio.stop(clip, 0);
    }
}

#[test]
fn render_train_audition() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bridge, cover, traction) in [
        ("grade", false, Cover::Open, Traction::TwoStroke),
        ("overhead", true, Cover::Open, Traction::FourStroke),
        ("below", false, Cover::Below, Traction::FourStroke),
        ("passenger", false, Cover::Open, Traction::Electric),
    ] {
        let mut audio = engine();
        audio.set_listening_mode(ListeningMode::Headphones);
        let grade = name == "grade";
        let mut pcm = vec![];
        let mut peak = 0.0_f32;
        let mut sums = [0.0; 3];
        let mut count = [0; 3];
        let dt = BLOCK as f64 / f64::from(RATE);
        for tick in 0..1480 {
            let t = tick as f64 * dt;
            let mut scene = stopped_at_gated_crossing(t, t + dt);
            if !grade {
                scene.crossings.clear();
                scene.sources.retain(|s| {
                    matches!(s.kind, Engine | Cars) || (name == "passenger" && s.kind == Horn)
                });
                scene.events.retain(|e| e.kind == Clack);
                for train in &mut scene.trains {
                    train.crossing = None;
                    if name == "passenger" {
                        train.service = Service::Passenger;
                        train.horn = HornModel::NathanK3la;
                    }
                }
                for place in scene
                    .sources
                    .iter_mut()
                    .map(|s| &mut s.place)
                    .chain(scene.events.iter_mut().map(|e| &mut e.place))
                {
                    place.cover = cover;
                    place.on_bridge = bridge;
                    place.up_ft += if bridge {
                        26.0
                    } else if cover == Cover::Below {
                        -26.0
                    } else {
                        0.0
                    };
                }
            }
            let events = scene.take_events();
            for e in &events {
                match e.kind {
                    GateDown => count[0] += 1,
                    Clack => count[1] += 1,
                    GateUp => count[2] += 1,
                    _ => {}
                }
            }
            audio.train_scene(
                &scene,
                &events,
                TrainMix {
                    traction,
                    ..mix(0.86, 0.65)
                },
            );
            for v in block(&mut audio).into_iter().flatten() {
                assert!(v.is_finite());
                peak = peak.max(v.abs());
                if t < 8.0 {
                    sums[0] += v * v
                }
                if (23.0..31.0).contains(&t) {
                    sums[1] += v * v
                }
                if (66.0..74.0).contains(&t) {
                    sums[2] += v * v
                }
                pcm.push((v * 32767.0) as i16);
            }
        }
        assert_eq!(count, if grade { [1, 64, 1] } else { [0, 64, 0] });
        assert!(
            peak > 0.01 && peak < 0.89 && sums[1] > sums[0] && sums[1] > sums[2],
            "{name} {peak} {sums:?}"
        );
        std::fs::write(
            dir.join(format!("{name}.wav")),
            ff_core::wav::pcm16_wav(&pcm, 2, RATE),
        )
        .unwrap();
        eprintln!("{name} {peak} {sums:?}");
    }
}

#[test]
fn horn_release_and_crossing_variants_follow_scene_facts() {
    let mut audio = engine();
    let mut scene = stopped_at_gated_crossing(9.0, 9.1);
    scene.crossings[0].warning = Warning::Lights;
    scene.crossings[0].bell = BellKind::Mechanical;
    for model in [
        HornModel::NathanK5la,
        HornModel::NathanK3la,
        HornModel::LeslieS3l,
        HornModel::LeslieS5t,
        HornModel::WabcoE2,
    ] {
        scene.trains[0].horn = model;
        let (key, _) = horn_keys(model);
        audio.train_scene(&scene, &[], mix(1.0, 0.65));
        let voices = &audio.hearken().unwrap().trains.active;
        assert!(voices.iter().any(|v| v.key == key && v.gain > 0.0));
        assert!(voices
            .iter()
            .any(|v| v.key == "train/crossing_mechanical_loop"));
        let mut gap = scene.clone();
        gap.sources.retain(|s| s.kind != Horn);
        audio.train_scene(&gap, &[], mix(1.0, 0.65));
        let voices = &audio.hearken().unwrap().trains.active;
        assert!(!voices.iter().any(|v| v.kind == Bed(Horn)));
        assert!(voices.iter().any(|v| Some(v.key) == release(key)));
        audio.stop_world();
        block(&mut audio);
    }
    scene.crossings[0].warning = Warning::Passive;
    scene.sources.retain(|s| s.kind == CrossingBell);
    audio.train_scene(
        &scene,
        &[Event {
            kind: GateDown,
            owner: 1,
            place: Place::default(),
            effort: 1.0,
        }],
        mix(1.0, 0.65),
    );
    assert!(audio.hearken().unwrap().trains.active.is_empty());
}

#[test]
fn packed_train_oggs_match_manifest_and_loop_within_the_normal_sample_step() {
    use ff_core::assets_pack::{default_pack_dir, SoundPack};
    use kira::sound::static_sound::StaticSoundData;
    use sha2::{Digest, Sha256};
    use std::io::Cursor;

    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../docs/train-sound-manifest.json"
    ))
    .unwrap();
    let pack = SoundPack::open(&default_pack_dir().join("sounds.pak")).unwrap();
    let assets = manifest.as_object().unwrap();
    let trains = pack.names().into_iter().filter(|n| n.starts_with("train/"));
    assert_eq!(trains.count(), assets.len());
    for (key, meta) in assets {
        let file = format!("{key}.ogg");
        assert_eq!(meta["filename"], file);
        let data = pack.read(&file).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&data)),
            meta["sha256"],
            "{key}"
        );
        let (runtime, ext) = crate::audio::assets::asset_bytes(key, &["ogg"]).unwrap();
        assert_eq!(ext, "ogg");
        assert!(runtime.as_ref() == data.as_slice(), "{key}");
        assert_eq!(&data[..4], b"OggS");
        let clip = StaticSoundData::from_cursor(Cursor::new(data)).unwrap();
        assert_eq!(clip.sample_rate, RATE);
        assert!(clip.frames.iter().all(|f| f.left == f.right), "{key}");
        let pcm: Vec<_> = clip.frames.iter().map(|f| f.left).collect();
        assert_eq!(
            pcm.len(),
            (meta["duration_s"].as_f64().unwrap() * f64::from(RATE)).round() as usize
        );
        assert!(pcm.iter().all(|x| x.abs() < 0.7153), "{key}");
        if let Some(frames) = meta["loop_frames_exclusive"].as_array() {
            let start = frames[0].as_u64().unwrap() as usize;
            let end = frames[1].as_u64().unwrap() as usize;
            assert_eq!(end, pcm.len());
            let seam = (pcm[end - 1] - pcm[start]).abs();
            let mut steps: Vec<_> = pcm.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
            let index = steps.len() * 99 / 100;
            let (_, p99, _) = steps.select_nth_unstable_by(index, f32::total_cmp);
            assert!(seam <= *p99, "{key} seam {seam}, p99 {p99}");
        }
    }
}

#[test]
fn moving_gate_and_horn_tail_follow_their_owners() {
    let mut audio = engine();
    let mut scene = stopped_at_gated_crossing(9.0, 9.1);
    let mast = scene
        .sources
        .iter_mut()
        .find(|s| s.kind == CrossingBell)
        .unwrap();
    mast.place.ahead_ft = 24.0;
    mast.place.right_ft = 12.0;
    let event = Event {
        owner: mast.owner,
        kind: GateDown,
        place: mast.place,
        effort: 1.0,
    };
    audio.train_scene(&scene, &[event], mix(0.0, 0.65));
    block(&mut audio);
    let gate = |engine: &AudioEngine| {
        let v = engine
            .hearken()
            .unwrap()
            .trains
            .active
            .iter()
            .find(|v| v.kind == Shot(GateDown))
            .unwrap();
        (v.sound, v.pos.degrees, v.gain)
    };
    let (id, angle, closed) = gate(&audio);
    assert!((angle - 26.565).abs() < 0.01);
    scene.sources.retain(|s| s.kind != Horn);
    for source in &mut scene.sources {
        source.place.ahead_ft = 0.0;
        source.place.right_ft = 12.0;
    }
    audio.train_scene(&scene, &[], mix(1.0, 0.65));
    let (same, angle, open) = gate(&audio);
    assert_eq!(id, same);
    assert!(open > closed && (angle - 90.0).abs() < 0.01);
    block(&mut audio);
    for source in &mut scene.sources {
        source.place.right_ft = -180.0;
    }
    audio.train_scene(&scene, &[], mix(0.25, 0.65));
    assert!(gate(&audio).2 < closed);
    let tails = &audio.hearken().unwrap().trains.active;
    assert!(tails
        .iter()
        .any(|v| v.kind == Release && v.gain > 0.0 && (v.pos.degrees + 90.0).abs() < 0.01));
}

#[test]
fn local_road_chime_uses_matching_cab_and_release_layers() {
    let (open, closed) = horn_keys(HornModel::WabcoE2);
    assert_eq!((open, closed), horn_keys(HornModel::NathanK5la));
    assert_eq!(release(open), Some("train/release_us"));
    assert_eq!(release(closed), Some("train/release_us_sealed"));
    assert_ne!(horn_keys(HornModel::NathanK3la), (open, closed));
}
