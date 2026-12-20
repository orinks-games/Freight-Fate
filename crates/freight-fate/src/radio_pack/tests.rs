use std::sync::atomic::AtomicUsize;

use ff_core::radio_packs::install::{Event, Install, PackState};
use sha2::{Digest, Sha256};

use super::*;

const RAP: RadioPack = RadioPack::Rap;

/// A small stand-in for the pack: what the fake server sends.
const PACK: &[u8] = b"a rap pack, small enough for a test";

fn pin() -> Pin {
    Pin {
        url: "https://packs.example/radio-rap-test.pak".into(),
        sha256: hex::encode(Sha256::digest(PACK)),
        bytes: PACK.len() as u64,
    }
}

/// A fetch that sends `body` in small chunks, optionally failing after
/// `fail_after` chunks, and counts its calls.
fn fake_fetch(body: Vec<u8>, fail_after: Option<usize>, calls: Arc<AtomicUsize>) -> Fetch {
    Arc::new(move |_url, sink, cancel| {
        calls.fetch_add(1, Ordering::SeqCst);
        for (i, chunk) in body.chunks(4).enumerate() {
            if cancel.load(Ordering::SeqCst) {
                return Ok(());
            }
            if fail_after == Some(i) {
                return Err(Failure::Network);
            }
            if !sink(chunk) {
                return Ok(());
            }
        }
        Ok(())
    })
}

struct Rig {
    _dir: tempfile::TempDir,
    data: PathBuf,
    slot: Arc<PackSlot>,
    calls: Arc<AtomicUsize>,
    service: RadioPackService,
}

fn options(data: &Path, fetch: Fetch, threaded: bool, slot: &Arc<PackSlot>) -> RadioPackOptions {
    RadioPackOptions {
        data_dir: Some(data.to_path_buf()),
        pins: vec![(RAP, pin())],
        fetch,
        threaded,
        slots: vec![(RAP, Arc::clone(slot))],
        checkout_dir: None,
        beside_game: None,
    }
}

fn rig_with(body: Vec<u8>, fail_after: Option<usize>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let slot = Arc::new(PackSlot::new("rap/"));
    let calls = Arc::new(AtomicUsize::new(0));
    let service = RadioPackService::new(options(
        &data,
        fake_fetch(body, fail_after, Arc::clone(&calls)),
        false,
        &slot,
    ));
    Rig {
        _dir: dir,
        data,
        slot,
        calls,
        service,
    }
}

fn rig() -> Rig {
    rig_with(PACK.to_vec(), None)
}

fn install(rig: &Rig, bytes: &[u8], record: Option<&str>) {
    std::fs::create_dir_all(packs_dir(&rig.data)).unwrap();
    std::fs::write(installed_path(&rig.data, RAP), bytes).unwrap();
    if let Some(record) = record {
        std::fs::write(digest_record_path(&rig.data, RAP), record).unwrap();
    }
}

fn leftovers(rig: &Rig) -> Vec<String> {
    std::fs::read_dir(packs_dir(&rig.data))
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".download"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn adding_downloads_verifies_mounts_and_says_one_line() {
    let rig = rig();
    rig.service.start(&[(RAP, Choice::Undecided)]);
    assert_eq!(rig.service.state(RAP).install, Install::NotInstalled);
    rig.service.add(RAP);
    let lines = rig.service.poll();
    assert_eq!(
        lines,
        vec![Spoken {
            pack: RAP,
            line: Line::Installed
        }]
    );
    assert!(rig.service.installed(RAP));
    assert_eq!(rig.service.take_choice_changes(), vec![(RAP, Choice::Yes)]);
    assert_eq!(rig.service.take_choice_changes(), vec![], "taken once");
    assert_eq!(std::fs::read(installed_path(&rig.data, RAP)).unwrap(), PACK);
    assert_eq!(
        std::fs::read_to_string(digest_record_path(&rig.data, RAP)).unwrap(),
        pin().sha256
    );
    assert!(rig.slot.is_pointed());
    assert!(leftovers(&rig).is_empty());
}

#[test]
fn a_wrong_digest_fails_and_leaves_the_installed_copy_alone() {
    let mut body = PACK.to_vec();
    body[0] ^= 1;
    let rig = rig_with(body, None);
    // An older pack is installed and checked against its own pin: stale now.
    install(&rig, b"an older pack of another size", Some("feed"));
    rig.service.start(&[(RAP, Choice::Undecided)]);
    rig.service.add(RAP);
    assert_eq!(
        rig.service.poll(),
        vec![Spoken {
            pack: RAP,
            line: Line::Failed
        }]
    );
    assert_eq!(
        rig.service.state(RAP).install,
        Install::Failed(Failure::Digest)
    );
    assert_eq!(
        std::fs::read(installed_path(&rig.data, RAP)).unwrap(),
        b"an older pack of another size",
        "a failed download never replaces what is there"
    );
    assert!(leftovers(&rig).is_empty());
    assert!(!rig.slot.is_pointed());
}

#[test]
fn a_dropped_connection_fails_and_leaves_nothing() {
    let rig = rig_with(PACK.to_vec(), Some(3));
    rig.service.start(&[(RAP, Choice::Undecided)]);
    rig.service.add(RAP);
    assert_eq!(
        rig.service.poll(),
        vec![Spoken {
            pack: RAP,
            line: Line::Failed
        }]
    );
    assert_eq!(
        rig.service.state(RAP).install,
        Install::Failed(Failure::Network)
    );
    assert!(!installed_path(&rig.data, RAP).exists());
    assert!(leftovers(&rig).is_empty());
}

#[test]
fn a_download_longer_than_the_pin_stops_at_the_pinned_size() {
    let mut body = PACK.to_vec();
    body.extend_from_slice(b" and then some more bytes");
    let rig = rig_with(body, None);
    rig.service.start(&[(RAP, Choice::Undecided)]);
    rig.service.add(RAP);
    assert_eq!(
        rig.service.poll(),
        vec![Spoken {
            pack: RAP,
            line: Line::Failed
        }]
    );
    assert_eq!(
        rig.service.state(RAP).install,
        Install::Failed(Failure::Digest)
    );
    assert!(!installed_path(&rig.data, RAP).exists());
}

#[test]
fn removing_cancels_a_download_and_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let started = Arc::new(AtomicBool::new(false));
    let release = Arc::new(AtomicBool::new(false));
    let (s, r) = (Arc::clone(&started), Arc::clone(&release));
    // A server that sends one chunk, then waits until it is let go.
    let fetch: Fetch = Arc::new(move |_url, sink, cancel| {
        sink(&PACK[..4]);
        s.store(true, Ordering::SeqCst);
        while !r.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    });
    let service = RadioPackService::new(options(
        &data,
        fetch,
        true,
        &Arc::new(PackSlot::new("rap/")),
    ));
    service.start(&[(RAP, Choice::Undecided)]);
    service.add(RAP);
    while !started.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    service.remove(RAP);
    assert_eq!(service.state(RAP).install, Install::NotInstalled);
    assert_eq!(service.state(RAP).choice, Choice::No);
    service.shutdown();
    assert!(
        service.poll().is_empty(),
        "a cancelled download says nothing"
    );
    assert_eq!(service.state(RAP).install, Install::NotInstalled);
    assert!(!installed_path(&data, RAP).exists());
    let temp: Vec<_> = std::fs::read_dir(packs_dir(&data))
        .unwrap()
        .filter_map(Result::ok)
        .collect();
    assert!(temp.is_empty(), "the temporary file is gone");
    release.store(true, Ordering::SeqCst);
}

#[test]
fn a_checked_copy_is_mounted_at_launch_without_a_download() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    rig.service.start(&[(RAP, Choice::Yes)]);
    assert!(rig.service.installed(RAP));
    assert!(rig.slot.is_pointed());
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_copy_with_no_record_is_hashed_once_and_then_recorded() {
    let rig = rig();
    install(&rig, PACK, None);
    rig.service.start(&[(RAP, Choice::Undecided)]);
    rig.service.poll();
    assert!(rig.service.installed(RAP));
    assert_eq!(rig.service.state(RAP).choice, Choice::Yes);
    assert_eq!(
        std::fs::read_to_string(digest_record_path(&rig.data, RAP)).unwrap(),
        pin().sha256
    );
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_stale_copy_is_replaced_without_a_word_when_the_choice_is_yes() {
    let rig = rig();
    install(&rig, b"x".repeat(PACK.len()).as_slice(), Some("old digest"));
    rig.service.start(&[(RAP, Choice::Yes)]);
    let lines = rig.service.poll();
    assert!(lines.is_empty(), "a launch download is not announced");
    assert!(rig.service.installed(RAP));
    assert_eq!(std::fs::read(installed_path(&rig.data, RAP)).unwrap(), PACK);
}

#[test]
fn a_no_stays_quiet_and_deletes_what_is_left() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    rig.service.start(&[(RAP, Choice::No)]);
    assert!(!rig.service.installed(RAP));
    assert!(!installed_path(&rig.data, RAP).exists());
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn removing_an_installed_pack_unmounts_and_deletes_it() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    rig.service.start(&[(RAP, Choice::Yes)]);
    rig.service.remove(RAP);
    assert!(!rig.slot.is_pointed());
    assert!(!installed_path(&rig.data, RAP).exists());
    assert!(!digest_record_path(&rig.data, RAP).exists());
    assert_eq!(rig.service.take_choice_changes(), vec![(RAP, Choice::No)]);
}

#[test]
fn a_delete_that_failed_is_finished_at_the_next_launch() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    std::fs::write(
        ff_core::radio_packs::pending_delete_path(&rig.data, RAP),
        b"",
    )
    .unwrap();
    rig.service.start(&[(RAP, Choice::No)]);
    assert!(!installed_path(&rig.data, RAP).exists());
    assert!(!ff_core::radio_packs::pending_delete_path(&rig.data, RAP).exists());
}

#[test]
fn the_offer_answer_is_saved_and_starts_nothing_now() {
    let rig = rig();
    rig.service.start(&[(RAP, Choice::Undecided)]);
    rig.service.offer_answered(true);
    assert_eq!(rig.service.take_choice_changes(), vec![(RAP, Choice::Yes)]);
    assert_eq!(rig.service.state(RAP).install, Install::NotInstalled);
    assert_eq!(
        rig.calls.load(Ordering::SeqCst),
        0,
        "the download waits for the restart"
    );
    rig.service.offer_answered(false);
    assert_eq!(rig.service.state(RAP).choice, Choice::Yes, "asked once");
}

#[test]
fn staging_installs_from_a_local_file_and_takes_it_away() {
    let rig = rig();
    rig.service.start(&[(RAP, Choice::Undecided)]);
    let source = rig.data.join("local.pak");
    std::fs::write(&source, PACK).unwrap();
    rig.service.stage(RAP, Some(&source)).unwrap();
    rig.service.poll();
    assert!(rig.service.installed(RAP));
    rig.service.stage(RAP, None).unwrap();
    assert!(!rig.service.installed(RAP));
    assert_eq!(rig.service.state(RAP).choice, Choice::Undecided);
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn an_offline_address_is_never_sent() {
    let before = crate::net::refused_requests().len();
    let mut sink = |_: &[u8]| true;
    let result = http_fetch(
        "https://sandbox-offline.invalid/radio-rap.pak",
        &mut sink,
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(Failure::Network));
    assert_eq!(crate::net::refused_requests().len(), before);
}

// -- several packs ----------------------------------------------------------

const COUNTRY: RadioPack = RadioPack::Country;

/// A real (small) pack file holding one clip, and its pin at `url`.
fn real_pack(dir: &Path, name: &str, clip: &[u8], url: &str) -> (Vec<u8>, Pin) {
    let src = dir.join(format!("{name}_src"));
    std::fs::create_dir_all(src.join("music")).unwrap();
    std::fs::write(src.join("music").join("clip.opus"), clip).unwrap();
    let path = ff_core::assets_pack::write_pack(&src, &dir.join(name), None, None).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let pin = Pin {
        url: url.to_string(),
        sha256: hex::encode(Sha256::digest(&bytes)),
        bytes: bytes.len() as u64,
    };
    (bytes, pin)
}

/// A fetch that serves `files` by URL, and fails any URL in `broken`.
fn serve(files: Vec<(String, Vec<u8>)>, broken: &'static [&'static str]) -> Fetch {
    Arc::new(move |url, sink, _cancel| {
        if broken.iter().any(|b| url.contains(b)) {
            return Err(Failure::Network);
        }
        let (_, body) = files
            .iter()
            .find(|(u, _)| u == url)
            .ok_or(Failure::Network)?;
        for chunk in body.chunks(64) {
            if !sink(chunk) {
                break;
            }
        }
        Ok(())
    })
}

struct Many {
    _dir: tempfile::TempDir,
    data: PathBuf,
    service: RadioPackService,
}

fn many(broken: &'static [&'static str]) -> Many {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (country, country_pin) = real_pack(dir.path(), "c.pak", b"country", "https://x/c.pak");
    let (rap, rap_pin) = real_pack(dir.path(), "r.pak", b"rap", "https://x/r.pak");
    let service = RadioPackService::new(RadioPackOptions {
        data_dir: Some(data.clone()),
        pins: vec![(COUNTRY, country_pin.clone()), (RAP, rap_pin.clone())],
        fetch: serve(vec![(country_pin.url, country), (rap_pin.url, rap)], broken),
        threaded: false,
        slots: vec![
            (COUNTRY, Arc::new(PackSlot::for_pack(COUNTRY))),
            (RAP, Arc::new(PackSlot::new("rap/"))),
        ],
        checkout_dir: None,
        beside_game: None,
    });
    service.start(&[]);
    Many {
        _dir: dir,
        data,
        service,
    }
}

fn spoken(pack: RadioPack, line: Line) -> Spoken {
    Spoken { pack, line }
}

#[test]
fn a_second_pack_waits_for_the_first_then_downloads() {
    let m = many(&[]);
    assert_eq!(m.service.download_packs(), vec![COUNTRY, RAP]);
    m.service.add(COUNTRY);
    m.service.add(RAP);
    assert!(m.service.state(RAP).queued());
    let lines = m.service.poll();
    assert_eq!(lines, vec![spoken(COUNTRY, Line::Installed)]);
    assert!(m.service.state(RAP).downloading());
    assert_eq!(m.service.poll(), vec![spoken(RAP, Line::Installed)]);
    assert!(m.service.installed(COUNTRY) && m.service.installed(RAP));
    assert!(installed_path(&m.data, COUNTRY).exists());
}

#[test]
fn download_all_fetches_every_pack_and_speaks_once() {
    let m = many(&[]);
    m.service.add_all();
    let mut lines = m.service.poll_lines(true);
    lines.extend(m.service.poll_lines(true));
    assert_eq!(lines, vec![spoken(RAP, Line::BatchDone { failed: 0 })]);
    assert!(m.service.installed(COUNTRY) && m.service.installed(RAP));
    let mut settings = ff_core::settings::Settings::default();
    assert!(m.service.save_choices(&mut settings));
    assert_eq!(settings.radio_rap_pack, "yes");
    assert_eq!(settings.radio_pack_choices, "country=yes");
}

#[test]
fn download_all_counts_what_failed() {
    let m = many(&["c.pak"]);
    m.service.add_all();
    let mut lines = m.service.poll_lines(true);
    lines.extend(m.service.poll_lines(true));
    assert_eq!(lines, vec![spoken(RAP, Line::BatchDone { failed: 1 })]);
    assert_eq!(
        line_text(lines[0]),
        "1 station pack could not download. Try again from Settings, Audio, Radio stations."
    );
}

#[test]
fn a_line_that_lands_during_a_drive_waits_for_it_to_end() {
    let m = many(&[]);
    m.service.add(RAP);
    assert!(m.service.poll_lines(false).is_empty());
    assert_eq!(
        m.service.poll_lines(true),
        vec![spoken(RAP, Line::Installed)]
    );
}

#[test]
fn an_update_keeps_the_old_copy_playing_then_swaps_it_in() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    // A different length: a copy the pin's size with no record is hashed.
    let (old, _) = real_pack(dir.path(), "old.pak", b"an old song", "https://x/old.pak");
    let (new, new_pin) = real_pack(dir.path(), "new.pak", b"new song", "https://x/new.pak");
    std::fs::create_dir_all(packs_dir(&data)).unwrap();
    std::fs::write(installed_path(&data, RAP), &old).unwrap();
    let slot = Arc::new(PackSlot::new("music/"));
    let service = RadioPackService::new(RadioPackOptions {
        data_dir: Some(data.clone()),
        pins: vec![(RAP, new_pin.clone())],
        fetch: serve(vec![(new_pin.url.clone(), new.clone())], &[]),
        threaded: false,
        slots: vec![(RAP, Arc::clone(&slot))],
        checkout_dir: None,
        beside_game: None,
    });
    service.start(&[(RAP, Choice::Yes)]);
    // The old copy is mounted and plays while the update downloads.
    assert!(matches!(
        service.state(RAP).install,
        Install::Updating { .. }
    ));
    assert!(service.installed(RAP));
    assert_eq!(slot.read("music/clip.opus").unwrap(), b"an old song");
    assert!(service.poll().is_empty(), "an update says nothing");
    assert_eq!(service.state(RAP).install, Install::Installed);
    assert_eq!(std::fs::read(installed_path(&data, RAP)).unwrap(), new);
    assert_eq!(slot.read("music/clip.opus").unwrap(), b"new song");
    assert_eq!(
        std::fs::read_to_string(digest_record_path(&data, RAP)).unwrap(),
        new_pin.sha256
    );
}

#[test]
fn a_failed_update_keeps_the_old_copy() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    // A different length: a copy the pin's size with no record is hashed.
    let (old, _) = real_pack(dir.path(), "old.pak", b"an old song", "https://x/old.pak");
    let (_, new_pin) = real_pack(dir.path(), "new.pak", b"new song", "https://x/new.pak");
    std::fs::create_dir_all(packs_dir(&data)).unwrap();
    std::fs::write(installed_path(&data, RAP), &old).unwrap();
    let slot = Arc::new(PackSlot::new("music/"));
    let service = RadioPackService::new(RadioPackOptions {
        data_dir: Some(data.clone()),
        pins: vec![(RAP, new_pin)],
        fetch: serve(vec![], &[]),
        threaded: false,
        slots: vec![(RAP, Arc::clone(&slot))],
        checkout_dir: None,
        beside_game: None,
    });
    service.start(&[(RAP, Choice::Yes)]);
    service.poll();
    assert_eq!(service.state(RAP).install, Install::InstalledStale);
    assert!(service.installed(RAP));
    assert_eq!(slot.read("music/clip.opus").unwrap(), b"an old song");
    assert_eq!(std::fs::read(installed_path(&data, RAP)).unwrap(), old);
}

#[test]
fn a_pack_inside_the_music_pack_is_installed_until_a_scenario_takes_it() {
    let m = many(&[]);
    let blues = RadioPack::Blues;
    assert!(!m.service.is_download(blues));
    assert!(m.service.installed(blues));
    m.service.stage(blues, None).unwrap();
    assert!(!m.service.installed(blues));
    assert!(m.service.status().contains("blues: absent"));
    m.service.stage_installed(blues).unwrap();
    assert!(m.service.installed(blues));
    assert!(m.service.status().contains("blues: in music pack"));
    assert!(m.service.status().contains("country: choice=undecided"));
}

#[test]
fn the_stickys_saved_answer_keeps_its_setting() {
    let mut settings = ff_core::settings::Settings {
        radio_rap_pack: "no".into(),
        radio_pack_choices: "country=yes".into(),
        ..Default::default()
    };
    let choices = saved_choices(&settings);
    assert!(choices.contains(&(RAP, Choice::No)));
    assert!(choices.contains(&(COUNTRY, Choice::Yes)));
    let m = many(&[]);
    m.service.start(&choices);
    m.service.add(RAP);
    m.service.remove(COUNTRY);
    m.service.save_choices(&mut settings);
    assert_eq!(settings.radio_rap_pack, "yes");
    assert_eq!(settings.radio_pack_choices, "country=no");
}

#[test]
fn test_pin_urls_follow_the_base_url() {
    let pins = HashMap::from([(
        COUNTRY,
        Pin {
            url: "https://host/radio-country-1234abcd.pak".into(),
            sha256: "x".into(),
            bytes: 1,
        },
    )]);
    let pin = Pin::shipped(COUNTRY, &pins).unwrap();
    assert!(pin.url.ends_with("/radio-country-1234abcd.pak"));
    assert!(Pin::shipped(RadioPack::Blues, &HashMap::new()).is_some());
    assert!(Pin::shipped(RAP, &HashMap::new()).is_some());
}

#[test]
fn the_rows_read_each_state() {
    let at = |install| PackState {
        choice: Choice::Yes,
        install,
    };
    let mb = 73_900_000;
    assert_eq!(row_state(&at(Install::Installed), mb), "installed");
    assert_eq!(
        row_state(&at(Install::NotInstalled), mb),
        "not installed, 74 megabytes"
    );
    assert_eq!(
        row_state(&at(Install::Failed(Failure::Network)), mb),
        "download failed"
    );
    assert_eq!(
        row_state(
            &at(Install::Queued {
                player_started: true,
                batch: false,
                update: false
            }),
            mb
        ),
        "waiting"
    );
    assert_eq!(
        row_state(
            &at(Install::Downloading {
                done: 30,
                total: 100,
                player_started: true,
                batch: false
            }),
            mb
        ),
        "downloading, 30 percent"
    );
    assert_eq!(
        row_state(
            &at(Install::Updating {
                done: 50,
                total: 100
            }),
            mb
        ),
        "updating, 50 percent"
    );
    assert_eq!(row_state(&at(Install::Checking), mb), "checking");
}

#[test]
fn the_download_all_row_counts_what_it_would_add() {
    let at = |install| PackState {
        choice: Choice::Undecided,
        install,
    };
    let none = at(Install::NotInstalled);
    let failed = at(Install::Failed(Failure::Network));
    let done = at(Install::Installed);
    let busy = at(Install::Downloading {
        done: 0,
        total: 1,
        player_started: true,
        batch: true,
    });
    let row = |packs: &[PackState]| {
        let rows: Vec<(RadioPack, PackState, u64)> = packs
            .iter()
            .map(|state| (COUNTRY, *state, 40_500_000))
            .collect();
        download_all_value(&rows)
    };
    assert_eq!(row(&[none; 10]), "10 packs, 405 megabytes");
    assert_eq!(row(&[none, done]), "1 pack, 41 megabytes");
    assert_eq!(row(&[failed, busy]), "1 pack, 41 megabytes");
    assert_eq!(row(&[done, busy]), "downloading");
    assert_eq!(row(&[done, done]), "all installed");
}

#[test]
fn download_all_over_the_eleven_pinned_packs() {
    let rows: Vec<(RadioPack, PackState, u64)> = RadioPack::ALL
        .into_iter()
        .map(|pack| {
            let ff_core::radio_packs::Source::Download(pin) = pack.source() else {
                panic!("{pack:?} is a download");
            };
            (pack, PackState::default(), pin.bytes)
        })
        .collect();
    assert_eq!(download_all_value(&rows), "11 packs, 573 megabytes");
}

#[test]
fn channel_3000_reads_like_the_other_rows() {
    let c3k = RadioPack::Channel3000;
    let bytes = 166_235_377;
    assert_eq!(
        row_state(&PackState::default(), bytes),
        "not installed, 166 megabytes"
    );
    assert_eq!(
        row_help(c3k, bytes),
        "A television channel on 87.7, with shows, sketches and commercials."
    );
    assert_eq!(
        line_text(spoken(c3k, Line::Installed)),
        "Channel 3000 downloaded."
    );
    assert_eq!(
        line_text(spoken(c3k, Line::Failed)),
        "Channel 3000 could not download. Try again from Settings, Audio, Radio stations."
    );
}

#[test]
fn every_result_reads_as_written() {
    assert_eq!(
        line_text(spoken(COUNTRY, Line::Installed)),
        "Country downloaded."
    );
    assert_eq!(
        line_text(spoken(RAP, Line::Failed)),
        "The Sticky 89.9 could not download. Try again from Settings, Audio, Radio stations."
    );
    assert_eq!(
        line_text(spoken(RAP, Line::BatchDone { failed: 0 })),
        "Radio stations downloaded."
    );
    assert_eq!(
        line_text(spoken(RAP, Line::BatchDone { failed: 3 })),
        "3 station packs could not download. Try again from Settings, Audio, Radio stations."
    );
    assert_eq!(
        row_help(COUNTRY, 1),
        "The Rawhide 98.1, Big Wheel Country 104.5, Prairie Line 95.7 and Big Sky Country 99.3."
    );
}

#[test]
fn a_result_from_a_replaced_job_is_not_listened_to() {
    // A scenario restaged the pack while an old download was still on its
    // way; that download's result landed on the new job's update.
    let m = many(&[]);
    let dir = tempfile::tempdir().unwrap();
    let (old, _) = real_pack(dir.path(), "old.pak", b"an old rap", "https://x/old.pak");
    let old_path = dir.path().join("old.pak");
    std::fs::write(&old_path, &old).unwrap();
    m.service.stage(RAP, Some(&old_path)).unwrap();
    assert!(matches!(
        m.service.state(RAP).install,
        Install::Updating { .. }
    ));
    // The update ran and its result waits in the channel. A job it
    // replaced reports a failure, read first.
    let current = m
        .service
        .runtime(RAP)
        .map(|r| r.job.load(std::sync::atomic::Ordering::SeqCst))
        .unwrap();
    lock(&m.service.inner.overflow).push((RAP, current - 1, Event::Failed(Failure::Network)));
    m.service.poll();
    assert_eq!(m.service.state(RAP).install, Install::Installed);
    assert_ne!(
        std::fs::read(installed_path(&m.data, RAP)).unwrap(),
        old,
        "the update went in"
    );
}

// -- a source checkout's copies -------------------------------------------------

/// Country pinned and served nowhere; the checkout holds `copy` as its
/// `assets/radio-country.pak` when `checkout` is true.
fn checkout_rig(
    checkout: bool,
    copy: &[u8],
    choice: Choice,
) -> (tempfile::TempDir, RadioPackService, Arc<PackSlot>) {
    let dir = tempfile::tempdir().unwrap();
    let (bytes, pin) = real_pack(dir.path(), "c.pak", b"country", "https://x/c.pak");
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let body = if copy.is_empty() { &bytes[..] } else { copy };
    std::fs::write(assets.join(COUNTRY.file()), body).unwrap();
    let slot = Arc::new(PackSlot::for_pack(COUNTRY));
    let service = RadioPackService::new(RadioPackOptions {
        data_dir: Some(dir.path().join("data")),
        pins: vec![(COUNTRY, pin)],
        fetch: serve(vec![], &[]),
        threaded: false,
        slots: vec![(COUNTRY, Arc::clone(&slot))],
        checkout_dir: checkout.then_some(assets),
        beside_game: None,
    });
    service.start(&[(COUNTRY, choice)]);
    (dir, service, slot)
}

#[test]
fn a_checkout_plays_its_copy_without_the_network_and_keeps_the_choice() {
    let (dir, service, slot) = checkout_rig(true, &[], Choice::Undecided);
    assert!(service.installed(COUNTRY));
    assert!(slot.has("music/clip.opus"));
    assert_eq!(service.state(COUNTRY).choice, Choice::Undecided);
    assert!(service.take_choice_changes().is_empty());
    // Removing it lets the copy go and deletes nothing.
    service.remove(COUNTRY);
    assert!(!service.installed(COUNTRY));
    assert!(!slot.is_pointed());
    assert!(dir.path().join("assets").join(COUNTRY.file()).exists());
}

#[test]
fn a_packaged_build_a_wrong_size_or_a_no_ignores_the_checkout() {
    let (_d, service, slot) = checkout_rig(false, &[], Choice::Undecided);
    assert!(!service.installed(COUNTRY));
    assert!(!slot.is_pointed());
    let (_d, service, _) = checkout_rig(true, b"short", Choice::Undecided);
    assert!(!service.installed(COUNTRY));
    let (_d, service, _) = checkout_rig(true, &[], Choice::No);
    assert!(!service.installed(COUNTRY));
}

#[test]
fn a_scenario_can_take_a_checkout_pack_away_and_bring_it_back() {
    let (_d, service, slot) = checkout_rig(true, &[], Choice::Undecided);
    service.stage(COUNTRY, None).unwrap();
    assert!(!service.installed(COUNTRY));
    service.stage_installed(COUNTRY).unwrap();
    assert!(service.installed(COUNTRY));
    assert!(slot.has("music/clip.opus"));
}

// -- Channel 3000's copy from an older build ---------------------------------

const C3K: RadioPack = RadioPack::Channel3000;

struct Adoption {
    _dir: tempfile::TempDir,
    data: PathBuf,
    old: PathBuf,
    calls: Arc<AtomicUsize>,
    service: RadioPackService,
}

/// A service whose game folder holds `channel3000.pak`, the way a build
/// from before the download left it: the pinned pack, or `other` bytes.
fn adoption(other: Option<&[u8]>, beside_game: bool) -> (Adoption, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let game = dir.path().join("game").join("freight_fate");
    std::fs::create_dir_all(&game).unwrap();
    let (pack, pin) = real_pack(dir.path(), "c3k.pak", b"weigh in", "https://x/c3k.pak");
    let old = game.join("channel3000.pak");
    std::fs::write(&old, other.unwrap_or(&pack)).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let service = RadioPackService::new(RadioPackOptions {
        data_dir: Some(data.clone()),
        pins: vec![(C3K, pin)],
        fetch: fake_fetch(pack.clone(), None, Arc::clone(&calls)),
        threaded: false,
        slots: vec![(C3K, Arc::new(PackSlot::for_pack(C3K)))],
        checkout_dir: None,
        beside_game: beside_game.then(|| old.clone()),
    });
    (
        Adoption {
            _dir: dir,
            data,
            old,
            calls,
            service,
        },
        pack,
    )
}

#[test]
fn a_pinned_copy_beside_the_game_is_adopted_without_a_download() {
    let (pack, bytes) = adoption(None, true);
    pack.service.start(&[]);
    assert!(pack.service.state(C3K).install == Install::Checking);
    assert!(pack.service.poll().is_empty(), "adopted silently");
    assert!(pack.service.installed(C3K));
    assert!(!pack.old.exists(), "moved, not copied");
    assert_eq!(
        std::fs::read(installed_path(&pack.data, C3K)).unwrap(),
        bytes
    );
    assert!(digest_record_path(&pack.data, C3K).exists());
    assert_eq!(pack.calls.load(Ordering::SeqCst), 0, "nothing downloaded");
    let mut settings = ff_core::settings::Settings::default();
    assert!(pack.service.save_choices(&mut settings));
    assert_eq!(settings.radio_pack_choices, "channel3000=yes");
}

#[test]
fn a_copy_that_is_not_the_pin_is_deleted() {
    let (rig, _) = adoption(Some(b"a 1.9 build's older Channel 3000 pack"), true);
    rig.service.start(&[]);
    rig.service.poll();
    assert!(!rig.old.exists());
    assert!(!rig.service.installed(C3K));
    assert_eq!(rig.service.state(C3K).install, Install::NotInstalled);
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_source_checkout_never_touches_its_own_copy() {
    // In a checkout `beside_game` is None: assets/channel3000.pak is the
    // developer's.
    let (rig, _) = adoption(Some(b"the developer's copy"), false);
    rig.service.start(&[]);
    rig.service.poll();
    assert!(rig.old.exists());
    assert!(!rig.service.installed(C3K));
}
