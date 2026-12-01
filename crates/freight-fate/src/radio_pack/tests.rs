use std::sync::atomic::AtomicUsize;

use super::*;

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
    service: RapPackService,
}

fn rig_with(body: Vec<u8>, fail_after: Option<usize>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let slot = Arc::new(PackSlot::new("rap/"));
    let calls = Arc::new(AtomicUsize::new(0));
    let service = RapPackService::new(RapPackOptions {
        data_dir: Some(data.clone()),
        pin: pin(),
        fetch: fake_fetch(body, fail_after, Arc::clone(&calls)),
        threaded: false,
        slot: Arc::clone(&slot),
    });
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
    std::fs::write(installed_pack_path(&rig.data), bytes).unwrap();
    if let Some(record) = record {
        std::fs::write(digest_record_path(&rig.data), record).unwrap();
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
    rig.service.start(Choice::Undecided);
    assert_eq!(rig.service.state().install, Install::NotInstalled);
    rig.service.add();
    let lines = rig.service.poll();
    assert_eq!(lines, vec![Line::Installed]);
    assert!(rig.service.installed());
    assert_eq!(rig.service.take_choice_change(), Some(Choice::Yes));
    assert_eq!(rig.service.take_choice_change(), None, "taken once");
    assert_eq!(std::fs::read(installed_pack_path(&rig.data)).unwrap(), PACK);
    assert_eq!(
        std::fs::read_to_string(digest_record_path(&rig.data)).unwrap(),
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
    rig.service.start(Choice::Undecided);
    rig.service.add();
    assert_eq!(rig.service.poll(), vec![Line::Failed]);
    assert_eq!(
        rig.service.state().install,
        Install::Failed(Failure::Digest)
    );
    assert_eq!(
        std::fs::read(installed_pack_path(&rig.data)).unwrap(),
        b"an older pack of another size",
        "a failed download never replaces what is there"
    );
    assert!(leftovers(&rig).is_empty());
    assert!(!rig.slot.is_pointed());
}

#[test]
fn a_dropped_connection_fails_and_leaves_nothing() {
    let rig = rig_with(PACK.to_vec(), Some(3));
    rig.service.start(Choice::Undecided);
    rig.service.add();
    assert_eq!(rig.service.poll(), vec![Line::Failed]);
    assert_eq!(
        rig.service.state().install,
        Install::Failed(Failure::Network)
    );
    assert!(!installed_pack_path(&rig.data).exists());
    assert!(leftovers(&rig).is_empty());
}

#[test]
fn a_download_longer_than_the_pin_stops_at_the_pinned_size() {
    let mut body = PACK.to_vec();
    body.extend_from_slice(b" and then some more bytes");
    let rig = rig_with(body, None);
    rig.service.start(Choice::Undecided);
    rig.service.add();
    assert_eq!(rig.service.poll(), vec![Line::Failed]);
    assert_eq!(
        rig.service.state().install,
        Install::Failed(Failure::Digest)
    );
    assert!(!installed_pack_path(&rig.data).exists());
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
    let service = RapPackService::new(RapPackOptions {
        data_dir: Some(data.clone()),
        pin: pin(),
        fetch,
        threaded: true,
        slot: Arc::new(PackSlot::new("rap/")),
    });
    service.start(Choice::Undecided);
    service.add();
    while !started.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(2));
    }
    service.remove();
    assert_eq!(service.state().install, Install::NotInstalled);
    assert_eq!(service.state().choice, Choice::No);
    service.shutdown();
    assert!(
        service.poll().is_empty(),
        "a cancelled download says nothing"
    );
    assert_eq!(service.state().install, Install::NotInstalled);
    assert!(!installed_pack_path(&data).exists());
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
    rig.service.start(Choice::Yes);
    assert!(rig.service.installed());
    assert!(rig.slot.is_pointed());
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_copy_with_no_record_is_hashed_once_and_then_recorded() {
    let rig = rig();
    install(&rig, PACK, None);
    rig.service.start(Choice::Undecided);
    rig.service.poll();
    assert!(rig.service.installed());
    assert_eq!(rig.service.state().choice, Choice::Yes);
    assert_eq!(
        std::fs::read_to_string(digest_record_path(&rig.data)).unwrap(),
        pin().sha256
    );
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_stale_copy_is_replaced_without_a_word_when_the_choice_is_yes() {
    let rig = rig();
    install(&rig, b"x".repeat(PACK.len()).as_slice(), Some("old digest"));
    rig.service.start(Choice::Yes);
    let lines = rig.service.poll();
    assert!(lines.is_empty(), "a launch download is not announced");
    assert!(rig.service.installed());
    assert_eq!(std::fs::read(installed_pack_path(&rig.data)).unwrap(), PACK);
}

#[test]
fn a_no_stays_quiet_and_deletes_what_is_left() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    rig.service.start(Choice::No);
    assert!(!rig.service.installed());
    assert!(!installed_pack_path(&rig.data).exists());
    assert_eq!(rig.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn removing_an_installed_pack_unmounts_and_deletes_it() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    rig.service.start(Choice::Yes);
    rig.service.remove();
    assert!(!rig.slot.is_pointed());
    assert!(!installed_pack_path(&rig.data).exists());
    assert!(!digest_record_path(&rig.data).exists());
    assert_eq!(rig.service.take_choice_change(), Some(Choice::No));
}

#[test]
fn a_delete_that_failed_is_finished_at_the_next_launch() {
    let rig = rig();
    install(&rig, PACK, Some(&pin().sha256));
    std::fs::write(pending_delete_path(&rig.data), b"").unwrap();
    rig.service.start(Choice::No);
    assert!(!installed_pack_path(&rig.data).exists());
    assert!(!pending_delete_path(&rig.data).exists());
}

#[test]
fn the_offer_answer_is_saved_and_starts_nothing_now() {
    let rig = rig();
    rig.service.start(Choice::Undecided);
    rig.service.offer_answered(true);
    assert_eq!(rig.service.take_choice_change(), Some(Choice::Yes));
    assert_eq!(rig.service.state().install, Install::NotInstalled);
    assert_eq!(
        rig.calls.load(Ordering::SeqCst),
        0,
        "the download waits for the restart"
    );
    rig.service.offer_answered(false);
    assert_eq!(rig.service.state().choice, Choice::Yes, "asked once");
}

#[test]
fn staging_installs_from_a_local_file_and_takes_it_away() {
    let rig = rig();
    rig.service.start(Choice::Undecided);
    let source = rig.data.join("local.pak");
    std::fs::write(&source, PACK).unwrap();
    rig.service.stage(Some(&source)).unwrap();
    rig.service.poll();
    assert!(rig.service.installed());
    rig.service.stage(None).unwrap();
    assert!(!rig.service.installed());
    assert_eq!(rig.service.state().choice, Choice::Undecided);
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

#[test]
fn the_row_reads_each_state() {
    use ff_core::radio_rap::install::RapPack;
    let at = |install| RapPack {
        choice: Choice::Yes,
        install,
    };
    assert_eq!(row_state(&at(Install::Installed)), "installed");
    assert_eq!(row_state(&at(Install::NotInstalled)), "not installed");
    assert_eq!(
        row_state(&at(Install::Failed(Failure::Network))),
        "download failed"
    );
    assert_eq!(
        row_state(&at(Install::Downloading {
            done: 30,
            total: 100,
            player_started: true
        })),
        "downloading, 30 percent"
    );
}
