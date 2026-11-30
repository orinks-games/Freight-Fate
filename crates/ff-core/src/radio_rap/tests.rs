use super::install::*;
use super::*;

// -- the manifest -------------------------------------------------------------

#[test]
fn the_shipped_manifest_reads_and_names_the_station_and_pack() {
    assert_eq!(MANIFEST.pack, RAP_PACK_NAME);
    assert_eq!(MANIFEST.station, RAP_STATION_ID);
    assert!(!RAP_TRACKS.is_empty());
    for clip in &MANIFEST.clips {
        assert!(clip.key.starts_with(CLIP_KEY_PREFIX), "{}", clip.key);
        assert!(clip.seconds > 1.0, "{} has no length", clip.key);
        assert_eq!(clip.sha256.len(), 64, "{}", clip.key);
        assert!(clip.bytes > 0, "{}", clip.key);
    }
}

#[test]
fn the_shipped_manifest_has_34_songs_8_host_breaks_and_7_ids() {
    let count = |kind| MANIFEST.clips.iter().filter(|c| c.kind == kind).count();
    assert_eq!(count(ClipKind::Song), 34);
    assert_eq!(count(ClipKind::Host), 8);
    assert_eq!(count(ClipKind::Id), 7);
    assert_eq!(RAP_HOST_SEGMENTS.len(), 8);
    assert!(RAP_HOST_SEGMENTS
        .iter()
        .all(|t| t.key.starts_with("rap/host_sticky_")));
}

#[test]
fn a_manifest_with_a_key_outside_rap_or_used_twice_is_refused() {
    let clip = |key: &str| {
        format!(
            r#"{{"key":"{key}","kind":"song","title":"T","seconds":3.0,"bytes":1,"sha256":"x"}}"#
        )
    };
    let doc = |clips: &[String]| {
        format!(
            r#"{{"pack":"radio-rap.pak","station":"wstk-sticky","clips":[{}]}}"#,
            clips.join(",")
        )
    };
    assert!(parse_manifest(&doc(&[clip("rap/one")])).is_ok());
    assert_eq!(
        parse_manifest(&doc(&[clip("music/one")])),
        Err(ManifestError::BadKey("music/one".into()))
    );
    assert_eq!(
        parse_manifest(&doc(&[clip("rap/a/b")])),
        Err(ManifestError::BadKey("rap/a/b".into()))
    );
    assert_eq!(
        parse_manifest(&doc(&[clip("rap/one"), clip("rap/one")])),
        Err(ManifestError::BadKey("rap/one".into()))
    );
    let ids_only = doc(&[clip("rap/id_sticky_01").replace("song", "id")]);
    assert_eq!(parse_manifest(&ids_only), Err(ManifestError::NoSongs));
}

#[test]
fn manifest_kinds_are_song_host_and_id() {
    let doc = r#"{"pack":"radio-rap.pak","station":"wstk-sticky","clips":[
        {"key":"rap/one","kind":"song","title":"One","seconds":200.0,"bytes":1,"sha256":"x"},
        {"key":"rap/host_sticky_01","kind":"host","title":"Host 1","seconds":7.0,"bytes":1,"sha256":"z"},
        {"key":"rap/id_sticky_01","kind":"id","title":"ID 1","seconds":6.0,"bytes":1,"sha256":"y"}]}"#;
    let manifest = parse_manifest(doc).unwrap();
    let kinds: Vec<ClipKind> = manifest.clips.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![ClipKind::Song, ClipKind::Host, ClipKind::Id]);
    assert_eq!(manifest.clips[2].pack_entry(), "rap/id_sticky_01.opus");
}

#[test]
fn the_pin_names_the_published_file_and_is_a_digest() {
    assert_eq!(PACK_SHA256.len(), 64);
    assert!(PACK_SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(PACK_URL.ends_with(&published_name(PACK_SHA256)));
    assert_eq!(
        published_name("ABCDEF0123456789"),
        "radio-rap-abcdef01.pak".to_string()
    );
}

// -- the install state machine ------------------------------------------------

const TOTAL: u64 = 1_000;

fn at(choice: Choice, install: Install) -> RapPack {
    RapPack { choice, install }
}

fn downloading(player_started: bool) -> Install {
    Install::Downloading {
        done: 0,
        total: TOTAL,
        player_started,
    }
}

#[test]
fn transition_table() {
    use Choice::*;
    use Effect::*;
    use Event::*;
    let failed = Install::Failed(Failure::Network);
    #[rustfmt::skip]
    let table: Vec<(RapPack, Event, RapPack, Vec<Effect>)> = vec![
        // The update offer: asked while undecided, final once answered.
        (at(Undecided, Install::NotInstalled), OfferAnswered(true), at(Yes, Install::NotInstalled), vec![SaveChoice]),
        (at(Undecided, Install::NotInstalled), OfferAnswered(false), at(No, Install::NotInstalled), vec![SaveChoice]),
        (at(No, Install::NotInstalled), OfferAnswered(true), at(No, Install::NotInstalled), vec![]),
        (at(Yes, Install::NotInstalled), OfferAnswered(false), at(Yes, Install::NotInstalled), vec![]),
        // The Settings row adds...
        (at(No, Install::NotInstalled), Add, at(Yes, downloading(true)), vec![SaveChoice, Download]),
        (at(Undecided, Install::NotInstalled), Add, at(Yes, downloading(true)), vec![SaveChoice, Download]),
        (at(Yes, failed), Add, at(Yes, downloading(true)), vec![Download]),
        (at(Yes, Install::Installed), Add, at(Yes, Install::Installed), vec![]),
        (at(Yes, downloading(true)), Add, at(Yes, downloading(true)), vec![]),
        // ...and removes, which also cancels a download.
        (at(Yes, Install::Installed), Remove, at(No, Install::NotInstalled), vec![SaveChoice, Unmount, Delete]),
        (at(Yes, downloading(false)), Remove, at(No, Install::NotInstalled), vec![SaveChoice, Cancel]),
        (at(Yes, failed), Remove, at(No, Install::NotInstalled), vec![SaveChoice, Delete]),
        (at(No, Install::NotInstalled), Remove, at(No, Install::NotInstalled), vec![Delete]),
        // The startup check.
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Valid), at(Yes, Install::Installed), vec![Mount]),
        (at(Undecided, Install::NotInstalled), Startup(DiskCheck::Valid), at(Yes, Install::Installed), vec![SaveChoice, Mount]),
        (at(No, Install::NotInstalled), Startup(DiskCheck::Valid), at(No, Install::NotInstalled), vec![Delete]),
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Unrecorded), at(Yes, Install::Checking), vec![Hash]),
        (at(Undecided, Install::NotInstalled), Startup(DiskCheck::Unrecorded), at(Undecided, Install::Checking), vec![Hash]),
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Stale), at(Yes, downloading(false)), vec![Download]),
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Missing), at(Yes, downloading(false)), vec![Download]),
        (at(No, Install::NotInstalled), Startup(DiskCheck::Stale), at(No, Install::NotInstalled), vec![Delete]),
        (at(No, Install::NotInstalled), Startup(DiskCheck::Missing), at(No, Install::NotInstalled), vec![]),
        (at(Undecided, Install::NotInstalled), Startup(DiskCheck::Missing), at(Undecided, Install::NotInstalled), vec![]),
        (at(Undecided, Install::NotInstalled), Startup(DiskCheck::Stale), at(Undecided, Install::NotInstalled), vec![]),
        // The hash of a copy with no record.
        (at(Yes, Install::Checking), Hashed(true), at(Yes, Install::Installed), vec![RecordDigest, Mount]),
        (at(Undecided, Install::Checking), Hashed(true), at(Yes, Install::Installed), vec![SaveChoice, RecordDigest, Mount]),
        (at(Yes, Install::Checking), Hashed(false), at(Yes, downloading(false)), vec![Download]),
        (at(Undecided, Install::Checking), Hashed(false), at(Undecided, Install::NotInstalled), vec![]),
        (at(Yes, Install::Installed), Hashed(false), at(Yes, Install::Installed), vec![]),
        // The download.
        (at(Yes, downloading(true)), Progress { done: 400, total: TOTAL }, at(Yes, Install::Downloading { done: 400, total: TOTAL, player_started: true }), vec![]),
        (at(Yes, Install::NotInstalled), Progress { done: 400, total: TOTAL }, at(Yes, Install::NotInstalled), vec![]),
        (at(Yes, downloading(true)), Verified, at(Yes, Install::Installed), vec![Mount, Announce(Line::Installed)]),
        (at(Yes, downloading(false)), Verified, at(Yes, Install::Installed), vec![Mount]),
        (at(Yes, downloading(true)), Failed(Failure::Digest), at(Yes, Install::Failed(Failure::Digest)), vec![Announce(Line::Failed)]),
        (at(Yes, downloading(false)), Failed(Failure::Network), at(Yes, failed), vec![]),
        (at(Yes, Install::Checking), Failed(Failure::Disk), at(Yes, Install::Failed(Failure::Disk)), vec![]),
        // A late word from a worker that was cancelled moves nothing.
        (at(No, Install::NotInstalled), Verified, at(No, Install::NotInstalled), vec![]),
        (at(No, Install::NotInstalled), Failed(Failure::Network), at(No, Install::NotInstalled), vec![]),
    ];
    for (i, (from, event, to, effects)) in table.into_iter().enumerate() {
        let (got, got_effects) = from.next(event, TOTAL);
        assert_eq!(got, to, "row {i}: {from:?} + {event:?}");
        assert_eq!(got_effects, effects, "row {i}: {from:?} + {event:?}");
    }
}

#[test]
fn the_offer_is_due_only_while_undecided_and_not_installed() {
    assert!(RapPack::with_choice(Choice::Undecided).offer_due());
    assert!(!RapPack::with_choice(Choice::Yes).offer_due());
    assert!(!RapPack::with_choice(Choice::No).offer_due());
    assert!(!at(Choice::Undecided, Install::Installed).offer_due());
}

#[test]
fn the_choice_round_trips_through_settings() {
    for choice in [Choice::Undecided, Choice::Yes, Choice::No] {
        assert_eq!(Choice::from_setting(choice.as_setting()), choice);
    }
    assert_eq!(Choice::from_setting("maybe"), Choice::Undecided);
}

#[test]
fn status_and_percent_read_the_state() {
    let pack = at(
        Choice::Yes,
        Install::Downloading {
            done: 250,
            total: TOTAL,
            player_started: true,
        },
    );
    assert_eq!(pack.percent(), Some(25));
    assert_eq!(
        pack.status(),
        "choice=yes install=downloading 250 of 1000 bytes"
    );
    assert_eq!(
        at(Choice::No, Install::NotInstalled).status(),
        "choice=no install=not installed"
    );
    assert_eq!(at(Choice::Yes, Install::Installed).percent(), None);
}
