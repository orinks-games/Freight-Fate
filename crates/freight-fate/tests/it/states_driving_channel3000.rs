//! Channel 3000 on 87.7, in the cab: tuning in by daypart, the schedule
//! running on while the radio is elsewhere, Shift+Y, and the station on
//! the dial only while its pack is installed: off without it, on when it
//! arrives mid-drive, and the radio landing with no line when it is removed
//! while tuned.
//!
//! The pack is the test app's stand-in (every clip name, one byte each);
//! the audio is a recorder. The pack's slot is the process's, so each test
//! holds `channel3000_pack_lock` while it adds or removes the pack.

use ff_core::channel3000::{
    clip_asset_key, default_manifest, ClipKind, Daypart, Schedule, CHANNEL_3000_ID,
};
use ff_core::data::world::get_world;
use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::radio::SAFE_ROUTE_PLAYLIST;

use ff_core::radio_packs::RadioPack;

use freight_fate::app::testing::{channel3000_pack_lock, AudioLog, RecordingAudio, TestApp};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY;
use freight_fate::states::driving_updates::radio_channel3000::channel3000_for_drive;

/// The Denver run, starting at `local_hour` on Denver's clock.
fn a_drive_at(app: &mut TestApp, local_hour: f64) -> DrivingState {
    let build = |app: &mut TestApp, start_hour: f64| {
        let world = get_world();
        app.ctx.profile = Some(Profile::named_in("Channel 3000", "Denver"));
        let route = world
            .route_from_cities(&["Denver", "Salt Lake City"])
            .expect("Denver to Salt Lake City routes");
        let job = Job::new(
            &CARGO_CATALOG["general"],
            12.0,
            "Denver",
            "Denver Dry Warehouse",
            "Salt Lake City",
            520.0,
            2400.0,
            14.0,
        );
        let mut drive = DrivingState::new(
            &mut app.ctx,
            job,
            route,
            Some(3000),
            DRIVE_PHASE_DELIVERY,
            Some(start_hour),
        );
        drive.trip.set_npc_vehicles(Vec::new());
        drive
    };
    // The drive's start hour is on the trip's reference clock; find Denver's
    // offset from it, then start where the local clock reads `local_hour`.
    let probe = build(app, 12.0);
    let offset = probe.trip.local_hour() - 12.0;
    let drive = build(app, (local_hour - offset).rem_euclid(24.0));
    assert!((drive.trip.local_hour() - local_hour).abs() < 1e-6);
    drive
}

fn install_audio(app: &mut TestApp) -> AudioLog {
    let audio = RecordingAudio::new();
    let log = audio.log();
    app.ctx.audio = Box::new(audio);
    log
}

/// A drive at `local_hour`, engine running, with Channel 3000's pack
/// installed and the radio tuned to it. The caller holds the pack lock.
fn tuned_at(app: &mut TestApp, local_hour: f64) -> (DrivingState, AudioLog) {
    app.add_channel3000();
    let mut d = a_drive_at(app, local_hour);
    let log = install_audio(app);
    d.trip.truck.start_engine();
    d.reset_cab_for_outside(&app.ctx);
    let said = d.tune_radio_to(&mut app.ctx, CHANNEL_3000_ID);
    assert!(said.contains("Channel 3000"), "{said}");
    (d, log)
}

fn last_track(log: &AudioLog) -> (String, f64) {
    let calls = log.borrow();
    let track = calls.music.last().expect("music played").0.clone();
    let start = *calls.music_start_s.last().unwrap();
    (track, start)
}

fn clip_for(d: &DrivingState, track: &str) -> &'static ff_core::channel3000::Clip {
    let key = track.strip_prefix("c3k/").expect("a Channel 3000 clip");
    d.channel3000
        .as_ref()
        .unwrap()
        .manifest()
        .clips
        .iter()
        .find(|c| c.key == key)
        .expect("the clip is in the manifest")
}

#[test]
fn a_regular_only_pack_runs_its_schedule_before_tuning_in() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let fixture = tempfile::tempdir().unwrap();
    let source = fixture.path().join("source");
    let manifest = default_manifest().unwrap();
    for clip in &manifest.clips {
        let entry = source.join(format!("{}.ogg", clip_asset_key(&clip.key)));
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(entry, b"x").unwrap();
    }
    let pack = fixture.path().join(RadioPack::Channel3000.file());
    ff_core::assets_pack::write_pack(&source, &pack, None, None).unwrap();
    app.ctx
        .services
        .radio_packs
        .mount_stand_in(RadioPack::Channel3000, &pack);

    let mut expected = Schedule::new(manifest, &format!("3000|{CHANNEL_3000_ID}"));
    expected.advance(1234.5, 10.0);
    let actual = channel3000_for_drive(3000, 10.0, 1234.5, false).unwrap();
    assert_eq!(actual.on_air(), expected.on_air());
    assert_eq!(actual.elapsed_s(), expected.elapsed_s());

    let mut drive = a_drive_at(&mut app, 10.0);
    drive.channel3000 = Some(actual);
    let log = install_audio(&mut app);
    drive.trip.truck.start_engine();
    drive.reset_cab_for_outside(&app.ctx);
    let schedule = drive.channel3000.as_ref().unwrap();
    let key = clip_asset_key(&schedule.on_air().unwrap().key);
    let elapsed = schedule.elapsed_s();
    drive.tune_radio_to(&mut app.ctx, CHANNEL_3000_ID);
    assert_eq!(last_track(&log), (key, elapsed));
}

#[test]
fn tuning_in_by_day_plays_a_daytime_clip_part_way_in() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (d, log) = tuned_at(&mut app, 10.0);
    let (track, start) = last_track(&log);
    let clip = clip_for(&d, &track);
    assert!(clip.airs_in(Daypart::Day), "{track} at 10:00");
    // Mid-clip, where the station has got to, like any other station.
    let schedule = d.channel3000.as_ref().unwrap();
    assert_eq!(schedule.on_air().unwrap().key, clip.key);
    assert!((0.0..clip.duration_s).contains(&start), "{start}");
    assert!((start - schedule.elapsed_s()).abs() < 1e-6);
}

#[test]
fn tuning_in_by_night_plays_a_late_night_clip() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (d, log) = tuned_at(&mut app, 23.5);
    let (track, _) = last_track(&log);
    assert!(
        clip_for(&d, &track).airs_in(Daypart::Late),
        "{track} at 23:30"
    );
}

#[test]
fn shift_y_names_the_programme_on_the_air() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (mut d, _log) = tuned_at(&mut app, 10.0);
    // Run the station on to its next programme.
    for _ in 0..20 {
        let schedule = d.channel3000.as_ref().unwrap();
        let clip = schedule.on_air().unwrap();
        if clip.kind == ClipKind::Programme {
            break;
        }
        let left = clip.duration_s - schedule.elapsed_s() + 0.01;
        d.advance_radio_airtime(left);
    }
    let clip = d.channel3000.as_ref().unwrap().on_air().unwrap();
    assert_eq!(clip.kind, ClipKind::Programme);
    let stop = if clip.title.ends_with(['.', '!', '?']) {
        ""
    } else {
        "."
    };
    assert_eq!(
        d.radio_now_playing_text(&mut app.ctx),
        format!("Now playing on Channel 3000: {}{stop}", clip.title)
    );
}

#[test]
fn shift_y_on_the_station_s_own_glue_says_its_name_once() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (mut d, _log) = tuned_at(&mut app, 10.0);
    for _ in 0..40 {
        let schedule = d.channel3000.as_ref().unwrap();
        let clip = schedule.on_air().unwrap();
        if matches!(clip.kind, ClipKind::Ident | ClipKind::Continuity) {
            break;
        }
        let left = clip.duration_s - schedule.elapsed_s() + 0.01;
        d.advance_radio_airtime(left);
    }
    assert_eq!(
        d.radio_now_playing_text(&mut app.ctx),
        "Now playing on Channel 3000."
    );
}

#[test]
fn each_new_clip_plays_as_the_schedule_reaches_it() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (mut d, log) = tuned_at(&mut app, 10.0);
    let (first, _) = last_track(&log);
    let schedule = d.channel3000.as_ref().unwrap();
    let left = schedule.on_air().unwrap().duration_s - schedule.elapsed_s();
    d.update_audio(&mut app.ctx, left + 0.05);
    let (next, start) = last_track(&log);
    assert_ne!(next, first);
    assert!(next.starts_with("c3k/"), "{next}");
    assert_eq!(
        d.channel3000.as_ref().unwrap().on_air().unwrap().key,
        next.trim_start_matches("c3k/")
    );
    assert!(start < 1.0, "a new clip starts from its top: {start}");
}

#[test]
fn the_station_keeps_broadcasting_while_the_radio_is_elsewhere() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let (mut d, log) = tuned_at(&mut app, 10.0);
    let before = d.channel3000.as_ref().unwrap().serial();
    d.tune_radio_to(&mut app.ctx, SAFE_ROUTE_PLAYLIST);
    // Half an hour on the Roadhouse, then half an hour with the radio off.
    for _ in 0..1800 {
        d.update_audio(&mut app.ctx, 1.0);
    }
    d.toggle_radio(&mut app.ctx);
    assert!(!d.radio.enabled);
    for _ in 0..1800 {
        d.update_audio(&mut app.ctx, 1.0);
    }
    let schedule = d.channel3000.as_ref().unwrap();
    assert!(schedule.serial() > before, "the schedule ran on");
    let on_air = schedule.on_air().unwrap().key.clone();
    d.tune_radio_to(&mut app.ctx, CHANNEL_3000_ID);
    let (track, _) = last_track(&log);
    assert_eq!(track, format!("c3k/{on_air}"));
}

fn on_the_dial(d: &DrivingState) -> bool {
    d.radio
        .receivable_stations()
        .iter()
        .any(|r| r.station.id == CHANNEL_3000_ID)
}

#[test]
fn without_its_pack_the_station_is_off_the_dial() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let mut d = a_drive_at(&mut app, 10.0);
    let log = install_audio(&mut app);
    d.trip.truck.start_engine();
    assert!(!app
        .ctx
        .services
        .radio_packs
        .installed(RadioPack::Channel3000));
    assert!(!on_the_dial(&d));
    d.tune_radio_to(&mut app.ctx, CHANNEL_3000_ID);
    assert!(log
        .borrow()
        .music
        .iter()
        .all(|(track, _)| !track.starts_with("c3k/")));
}

#[test]
fn a_pack_added_mid_drive_joins_a_station_already_on_the_air() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    let mut d = a_drive_at(&mut app, 10.0);
    let log = install_audio(&mut app);
    d.trip.truck.start_engine();
    // The schedule runs without the pack.
    let before = d.channel3000.as_ref().unwrap().serial();
    for _ in 0..1800 {
        d.update_audio(&mut app.ctx, 1.0);
    }
    assert!(d.channel3000.as_ref().unwrap().serial() > before);
    assert!(!on_the_dial(&d));

    app.add_channel3000();
    d.sync_station_packs(&mut app.ctx);
    assert!(on_the_dial(&d), "on the dial without a restart");
    d.tune_radio_to(&mut app.ctx, CHANNEL_3000_ID);
    let (track, _) = last_track(&log);
    let on_air = d
        .channel3000
        .as_ref()
        .unwrap()
        .on_air()
        .unwrap()
        .key
        .clone();
    assert_eq!(track, format!("c3k/{on_air}"));
}

#[test]
fn removing_the_pack_while_tuned_lands_the_radio_with_no_line() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    app.ctx.settings.radio_streamer_safe = false;
    let (mut d, log) = tuned_at(&mut app, 10.0);
    assert_eq!(d.radio.tuned_station().id, CHANNEL_3000_ID);
    app.clear_speech();
    let plays = log.borrow().music.len();

    app.ctx.services.radio_packs.remove(RadioPack::Channel3000);
    assert!(!app
        .ctx
        .services
        .radio_packs
        .installed(RadioPack::Channel3000));
    d.sync_station_packs(&mut app.ctx);
    for _ in 0..5 {
        d.update_audio(&mut app.ctx, 1.0);
    }

    assert!(!on_the_dial(&d));
    let on_air = d.radio.tuned_station();
    assert_ne!(on_air.id, CHANNEL_3000_ID);
    assert!(d.radio.landing.landed(), "{:?}", d.radio.landing);
    // Whatever the radio landed on, no Channel 3000 clip was asked for again.
    assert!(log.borrow().music[plays..]
        .iter()
        .all(|(track, _)| !track.starts_with("c3k/")));
    let said = app.event_lines();
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn a_clip_that_will_not_read_takes_the_station_off_rather_than_dead_air() {
    let _pack = channel3000_pack_lock();
    let mut app = TestApp::new();
    app.ctx.settings.radio_streamer_safe = false;
    let (mut d, log) = tuned_at(&mut app, 10.0);
    // The pack's file goes from under the game (the slot is let go while
    // the pack still reads as installed): the next clip will not read.
    RadioPack::Channel3000.slot().clear();
    let plays = log.borrow().music.len();
    let schedule = d.channel3000.as_ref().unwrap();
    let left = schedule.on_air().unwrap().duration_s - schedule.elapsed_s();
    d.update_audio(&mut app.ctx, left + 0.05);
    d.update_audio(&mut app.ctx, 0.1);
    assert_ne!(d.radio.tuned_station().id, CHANNEL_3000_ID);
    assert!(!on_the_dial(&d));
    assert!(log.borrow().music[plays..]
        .iter()
        .all(|(track, _)| !track.starts_with("c3k/")));
}

#[test]
fn on_the_dial_the_station_sits_with_the_freight_fate_stations() {
    let mut app = TestApp::new();
    let mut d = a_drive_at(&mut app, 10.0);
    d.set_channel3000_on_dial(true);
    let reception = d
        .radio
        .receivable_stations()
        .into_iter()
        .find(|r| r.station.id == CHANNEL_3000_ID)
        .expect("on the dial");
    assert_eq!(ff_core::radio::dial_group(&reception.station), 1);
    assert_eq!(reception.station.frequency_mhz, 87.7);
    assert_eq!(reception.signal_label(), "always available");
}
