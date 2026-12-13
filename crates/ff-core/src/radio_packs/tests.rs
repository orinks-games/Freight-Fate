use std::collections::{BTreeMap, HashSet};

use super::install::*;
use super::*;

// -- the table ----------------------------------------------------------------

#[test]
fn the_table_is_in_enum_order_with_its_own_names() {
    for (i, pack) in RadioPack::ALL.iter().enumerate() {
        assert_eq!(pack.index(), i);
        assert_eq!(PACKS[i].pack, *pack);
        assert_eq!(RadioPack::from_slug(pack.slug()), Some(*pack));
        assert!(pack.file().ends_with(".pak"));
        if *pack != RadioPack::Channel3000 {
            assert!(pack.file().starts_with("radio-"), "{pack:?}");
        }
        assert_eq!(pack.slot().radio_pack(), Some(*pack));
    }
    let files: HashSet<&str> = PACKS.iter().map(|row| row.file).collect();
    assert_eq!(files.len(), PACKS.len());
    assert_eq!(PACKS.len(), 11);
    assert_eq!(RadioPack::Rap.file(), crate::radio_rap::RAP_PACK_NAME);
    // Channel 3000 comes last, under the name it shipped with beside the game.
    assert_eq!(RadioPack::ALL.last(), Some(&RadioPack::Channel3000));
    assert_eq!(
        RadioPack::Channel3000.file(),
        crate::channel3000::CHANNEL_3000_PACK_NAME
    );
    assert_eq!(RadioPack::Channel3000.slug(), "channel3000");
    assert_eq!(RadioPack::Channel3000.spoken(), "Channel 3000");
    assert_eq!(RadioPack::Channel3000.slot().prefix(), "c3k/");
}

#[test]
fn channel_3000_is_pinned_to_the_published_pack() {
    let Source::Download(pin) = RadioPack::Channel3000.source() else {
        panic!("Channel 3000 is a download");
    };
    assert_eq!(
        pin.url,
        "https://crisp-crystal-9a9y.here.now/channel3000-ca24b938.pak"
    );
    assert_eq!(
        pin.sha256,
        "ca24b9380a982e088423d2f892987bb8192eef9ebd00d320c07ffffb4908ee41"
    );
    assert_eq!(pin.bytes, 166_235_377);
    assert_eq!(megabytes(pin.bytes), 166);
}

#[test]
fn every_pack_is_a_download_published_under_its_own_name() {
    for pack in RadioPack::ALL {
        assert!(pack.is_download(), "{pack:?}");
        let Source::Download(pin) = pack.source() else {
            panic!("{pack:?} is a download");
        };
        assert_eq!(
            pin.url,
            format!(
                "https://crisp-crystal-9a9y.here.now/{}",
                published_name(pack.file(), pin.sha256)
            ),
            "{pack:?}"
        );
        assert_eq!(pin.sha256.len(), 64, "{pack:?}");
        assert!(pin.bytes > 1_000_000, "{pack:?}");
    }
    let Source::Download(pin) = RadioPack::Rap.source() else {
        panic!("The Sticky is a download");
    };
    assert_eq!(pin.url, crate::radio_rap::PACK_URL);
    assert_eq!(pin.sha256, crate::radio_rap::PACK_SHA256);
    assert_eq!(pin.bytes, crate::radio_rap::PACK_BYTES);
}

#[test]
fn every_catalog_playlist_has_a_pack() {
    for station in crate::radio::default_radio_catalog() {
        if station.source_type != "built_in" && station.source_type != "regional" {
            continue;
        }
        assert!(
            pack_for_station(station).is_some(),
            "{} has no pack",
            station.id
        );
    }
    assert_eq!(
        pack_for_playlist("channel3000"),
        Some(RadioPack::Channel3000)
    );
    assert_eq!(
        stations_of(RadioPack::Channel3000)
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        vec![crate::channel3000::CHANNEL_3000_ID]
    );
    assert_eq!(pack_for_playlist("night"), Some(RadioPack::Roadhouse));
    assert_eq!(pack_for_playlist("route"), Some(RadioPack::Roadhouse));
    assert_eq!(pack_for_playlist("nonsense"), None);
}

#[test]
fn a_row_names_its_stations_from_the_catalog() {
    assert_eq!(
        station_list(RadioPack::Country),
        "The Rawhide 98.1, Big Wheel Country 104.5, Prairie Line 95.7 and Big Sky Country 99.3."
    );
    assert_eq!(station_list(RadioPack::Jazz), "Nashville After Hours 92.9.");
    assert_eq!(station_list(RadioPack::Rap), "The Sticky 89.9.");
}

#[test]
fn megabytes_round_and_never_say_zero() {
    assert_eq!(megabytes(62_431_838), 62);
    assert_eq!(megabytes(73_900_000), 74);
    assert_eq!(megabytes(10), 1);
}

#[test]
fn choices_round_trip_and_leave_the_sticky_to_its_own_setting() {
    let parsed = parse_choices("country=yes; blues=no;rap=yes;jazz=;bogus=yes;oldies=maybe");
    assert_eq!(
        parsed,
        vec![
            (RadioPack::Country, Choice::Yes),
            (RadioPack::Blues, Choice::No)
        ]
    );
    assert_eq!(format_choices(&parsed), "country=yes;blues=no");
    // Channel 3000's choice is saved in the list under its slug.
    let c3k = parse_choices("channel3000=yes");
    assert_eq!(c3k, vec![(RadioPack::Channel3000, Choice::Yes)]);
    assert_eq!(format_choices(&c3k), "channel3000=yes");
    assert_eq!(
        format_choices(&[
            (RadioPack::Blues, Choice::No),
            (RadioPack::Rap, Choice::Yes),
            (RadioPack::Roadhouse, Choice::Undecided),
            (RadioPack::Country, Choice::Yes),
        ]),
        "country=yes;blues=no"
    );
    assert_eq!(parse_choices(""), vec![]);
}

// -- where each clip lives ------------------------------------------------------

/// Every key `music.pak` and the rap pack hold, by its home: a pack slug,
/// or "game" for what stays in `music.pak`.
fn homes() -> BTreeMap<String, Vec<String>> {
    let mut keys = music_keys();
    // The Sticky's songs, host breaks and IDs, which music_keys leaves out.
    let rap = crate::radio_rap::RAP_TRACKS
        .iter()
        .chain(crate::music::ALL_HOST_SEGMENTS.iter())
        .chain(crate::radio_content::station_ids("wstk-sticky").iter())
        .map(|track| track.key.clone())
        .filter(|key| key.starts_with(crate::radio_rap::CLIP_KEY_PREFIX));
    keys.extend(rap);
    keys.extend(keys_of(RadioPack::Channel3000));
    keys.sort();
    keys.dedup();
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in keys {
        let home = pack_for_key(&key).map_or("game", RadioPack::slug);
        out.entry(home.to_string()).or_default().push(key);
    }
    out
}

#[test]
fn every_clip_has_one_home_and_the_counts_match_the_measured_split() {
    let homes = homes();
    let count = |home: &str| homes.get(home).map_or(0, Vec::len);
    // measured-split.md, from the published music-9782a9ba.pak.
    let measured = [
        ("roadhouse", 74),
        ("country", 79),
        ("classic-rock", 80),
        ("blues", 51),
        ("jazz", 26),
        ("oldies", 19),
        ("gospel", 19),
        ("tejano", 19),
        ("synthwave", 23),
        ("game", 52),
    ];
    for (home, want) in measured {
        assert_eq!(count(home), want, "{home}: {:?}", homes.get(home));
    }
    // The Sticky: 34 songs, 8 host breaks, 7 IDs.
    assert_eq!(count("rap"), 49);
    // Channel 3000: every clip its manifest names, under c3k/.
    let manifest = crate::channel3000::default_manifest().expect("the manifest loads");
    assert_eq!(count("channel3000"), manifest.all_clips().count());
    for pack in RadioPack::ALL {
        assert_eq!(keys_of(pack).len(), count(pack.slug()), "{pack:?}");
    }
}

#[test]
fn what_the_menus_play_and_every_ad_stay_in_the_game() {
    use crate::music::*;
    for track in MENU_DAY_ROTATION_TRACKS
        .iter()
        .chain(MENU_NIGHT_ROTATION_TRACKS.iter())
        .chain(MENU_LATE_CAREER_ROTATION_TRACKS.iter())
        .chain(MENU_TRACKS.iter())
        .chain(std::iter::once(&*SLEEPER_BERTH_TRACK))
        .chain(crate::radio_content::ad_spots().iter())
    {
        assert_eq!(pack_for_key(&track.key), None, "{}", track.key);
    }
    // The Roadhouse plays the game's theme; no menu does.
    assert_eq!(pack_for_key("open_road"), Some(RadioPack::Roadhouse));
}

#[test]
fn a_song_a_host_and_an_id_go_with_their_station() {
    assert_eq!(pack_for_key("host_rawhide_01"), Some(RadioPack::Country));
    assert_eq!(
        pack_for_key("host_roadhouse_01"),
        Some(RadioPack::Roadhouse)
    );
    assert_eq!(
        pack_for_key("host_nightline_01"),
        Some(RadioPack::Roadhouse)
    );
    assert_eq!(pack_for_key("id_delta_01"), Some(RadioPack::Blues));
    assert_eq!(pack_for_key("id_roadhouse_01"), Some(RadioPack::Roadhouse));
    assert_eq!(
        pack_for_key("radio_blues_catfish_county"),
        Some(RadioPack::Blues)
    );
    assert_eq!(pack_for_key("rap/anything"), Some(RadioPack::Rap));
    assert_eq!(pack_for_key("c3k/anything"), Some(RadioPack::Channel3000));
    assert_eq!(pack_for_key("nonsense"), None);
}

// -- one pack's state machine ---------------------------------------------------

const TOTAL: u64 = 1_000;

fn at(choice: Choice, install: Install) -> PackState {
    PackState { choice, install }
}

fn downloading(player_started: bool) -> Install {
    Install::Downloading {
        done: 0,
        total: TOTAL,
        player_started,
        batch: false,
    }
}

fn add() -> Event {
    Event::Add { batch: false }
}

/// PR 914's table: the slot is always free.
#[test]
fn transition_table() {
    use Choice::*;
    use Effect::*;
    use Event::*;
    let failed = Install::Failed(Failure::Network);
    #[rustfmt::skip]
    let table: Vec<(PackState, Event, PackState, Vec<Effect>)> = vec![
        // The update offer: asked while undecided, final once answered.
        (at(Undecided, Install::NotInstalled), OfferAnswered(true), at(Yes, Install::NotInstalled), vec![SaveChoice]),
        (at(Undecided, Install::NotInstalled), OfferAnswered(false), at(No, Install::NotInstalled), vec![SaveChoice]),
        (at(No, Install::NotInstalled), OfferAnswered(true), at(No, Install::NotInstalled), vec![]),
        (at(Yes, Install::NotInstalled), OfferAnswered(false), at(Yes, Install::NotInstalled), vec![]),
        // The Settings row adds...
        (at(No, Install::NotInstalled), add(), at(Yes, downloading(true)), vec![SaveChoice, Download]),
        (at(Undecided, Install::NotInstalled), add(), at(Yes, downloading(true)), vec![SaveChoice, Download]),
        (at(Yes, failed), add(), at(Yes, downloading(true)), vec![Download]),
        (at(Yes, Install::Installed), add(), at(Yes, Install::Installed), vec![]),
        (at(Yes, downloading(true)), add(), at(Yes, downloading(true)), vec![]),
        // ...and removes, which also cancels a download.
        (at(Yes, Install::Installed), Remove, at(No, Install::NotInstalled), vec![SaveChoice, Unmount, Delete]),
        (at(Yes, Install::InstalledStale), Remove, at(No, Install::NotInstalled), vec![SaveChoice, Unmount, Delete]),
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
        (at(Yes, downloading(true)), Progress { done: 400, total: TOTAL }, at(Yes, Install::Downloading { done: 400, total: TOTAL, player_started: true, batch: false }), vec![]),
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
    assert_eq!(table.len(), 39);
    for (i, (from, event, to, effects)) in table.into_iter().enumerate() {
        let (got, got_effects) = from.next(event, TOTAL, false);
        assert_eq!(got, to, "row {i}: {from:?} + {event:?}");
        assert_eq!(got_effects, effects, "row {i}: {from:?} + {event:?}");
    }
}

/// The queue, the update and the batch.
#[test]
fn transition_table_with_a_queue_and_an_update() {
    use Choice::*;
    use Effect::*;
    use Event::*;
    let queued = |player_started, batch| Install::Queued {
        player_started,
        batch,
        update: false,
    };
    let queued_update = Install::Queued {
        player_started: false,
        batch: false,
        update: true,
    };
    let updating = Install::Updating {
        done: 0,
        total: TOTAL,
    };
    let batch_dl = Install::Downloading {
        done: 0,
        total: TOTAL,
        player_started: true,
        batch: true,
    };
    #[rustfmt::skip]
    let table: Vec<(PackState, Event, bool, PackState, Vec<Effect>)> = vec![
        // Another download holds the slot: wait for it.
        (at(No, Install::NotInstalled), add(), true, at(Yes, queued(true, false)), vec![SaveChoice]),
        (at(No, Install::NotInstalled), Add { batch: true }, true, at(Yes, queued(true, true)), vec![SaveChoice]),
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Missing), true, at(Yes, queued(false, false)), vec![]),
        (at(Yes, queued(true, false)), add(), true, at(Yes, queued(true, false)), vec![]),
        (at(Yes, queued(true, false)), SlotFree, false, at(Yes, downloading(true)), vec![Download]),
        (at(Yes, queued(true, true)), SlotFree, false, at(Yes, batch_dl), vec![Download]),
        (at(Yes, Install::Installed), SlotFree, false, at(Yes, Install::Installed), vec![]),
        // Removing a queued pack takes it out, quietly.
        (at(Yes, queued(true, false)), Remove, false, at(No, Install::NotInstalled), vec![SaveChoice, Delete]),
        // An outdated copy plays while its update downloads.
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Outdated), false, at(Yes, updating), vec![Mount, Update]),
        (at(Undecided, Install::NotInstalled), Startup(DiskCheck::Outdated), false, at(Yes, updating), vec![SaveChoice, Mount, Update]),
        (at(Yes, Install::NotInstalled), Startup(DiskCheck::Outdated), true, at(Yes, queued_update), vec![Mount]),
        (at(No, Install::NotInstalled), Startup(DiskCheck::Outdated), false, at(No, Install::NotInstalled), vec![Delete]),
        (at(Yes, queued_update), SlotFree, false, at(Yes, updating), vec![Update]),
        (at(Yes, updating), Progress { done: 300, total: TOTAL }, false, at(Yes, Install::Updating { done: 300, total: TOTAL }), vec![]),
        (at(Yes, updating), Verified, false, at(Yes, Install::Installed), vec![Unmount, Swap, Mount]),
        (at(Yes, updating), Failed(Failure::Network), false, at(Yes, Install::InstalledStale), vec![]),
        (at(Yes, updating), Remove, false, at(No, Install::NotInstalled), vec![SaveChoice, Cancel, Unmount, Delete]),
        (at(Yes, queued_update), Remove, false, at(No, Install::NotInstalled), vec![SaveChoice, Unmount, Delete]),
        (at(Yes, updating), add(), false, at(Yes, updating), vec![]),
        // A batch download's end is the batch's to speak.
        (at(Yes, batch_dl), Verified, false, at(Yes, Install::Installed), vec![Mount]),
        (at(Yes, batch_dl), Failed(Failure::Network), false, at(Yes, Install::Failed(Failure::Network)), vec![]),
    ];
    for (i, (from, event, busy, to, effects)) in table.into_iter().enumerate() {
        let (got, got_effects) = from.next(event, TOTAL, busy);
        assert_eq!(got, to, "row {i}: {from:?} + {event:?}");
        assert_eq!(got_effects, effects, "row {i}: {from:?} + {event:?}");
    }
}

#[test]
fn a_copy_being_updated_still_counts_as_installed() {
    let updating = at(Choice::Yes, Install::Updating { done: 5, total: 10 });
    assert!(updating.installed());
    assert_eq!(updating.percent(), Some(50));
    assert_eq!(
        updating.status(),
        "choice=yes install=updating 5 of 10 bytes"
    );
    let waiting = at(
        Choice::Yes,
        Install::Queued {
            player_started: true,
            batch: false,
            update: false,
        },
    );
    assert!(!waiting.installed());
    assert_eq!(waiting.status(), "choice=yes install=waiting");
}

#[test]
fn the_offer_is_due_only_while_undecided_and_not_installed() {
    assert!(PackState::with_choice(Choice::Undecided).offer_due());
    assert!(!PackState::with_choice(Choice::Yes).offer_due());
    assert!(!PackState::with_choice(Choice::No).offer_due());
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
            batch: false,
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

// -- every pack together ----------------------------------------------------------

fn total(_: RadioPack) -> u64 {
    TOTAL
}

fn installs(packs: &Packs, which: &[RadioPack]) -> Vec<Install> {
    which.iter().map(|p| packs.get(*p).install).collect()
}

#[test]
fn every_pack_runs_914s_table_through_the_set() {
    // The same rows, through Packs, for each pack alone: nothing else holds
    // the slot, so the set answers as the single machine does.
    for pack in RadioPack::ALL {
        let mut packs = Packs::default();
        let effects = packs.next(pack, add(), &total);
        assert_eq!(
            effects,
            vec![(pack, Effect::SaveChoice), (pack, Effect::Download)]
        );
        let effects = packs.next(pack, Event::Verified, &total);
        assert_eq!(
            effects,
            vec![
                (pack, Effect::Mount),
                (pack, Effect::Announce(Line::Installed))
            ]
        );
        assert!(packs.get(pack).installed());
    }
}

#[test]
fn one_download_at_a_time_and_the_next_starts_when_the_slot_frees() {
    use RadioPack::*;
    let mut packs = Packs::default();
    packs.next(Country, add(), &total);
    let effects = packs.next(Blues, add(), &total);
    assert_eq!(effects, vec![(Blues, Effect::SaveChoice)], "Blues waits");
    packs.next(Jazz, add(), &total);
    assert_eq!(packs.queue(), &[Blues, Jazz]);
    // Country finishes: Blues starts, in queue order.
    let effects = packs.next(Country, Event::Verified, &total);
    assert_eq!(
        effects,
        vec![
            (Country, Effect::Mount),
            (Country, Effect::Announce(Line::Installed)),
            (Blues, Effect::Download),
        ]
    );
    assert_eq!(packs.queue(), &[Jazz]);
    // Removing the queued Jazz takes it out and says nothing.
    let effects = packs.next(Jazz, Event::Remove, &total);
    assert_eq!(
        effects,
        vec![(Jazz, Effect::SaveChoice), (Jazz, Effect::Delete)]
    );
    assert!(packs.queue().is_empty());
    // Cancelling Blues frees the slot with nothing waiting.
    let effects = packs.next(Blues, Event::Remove, &total);
    assert_eq!(
        effects,
        vec![(Blues, Effect::SaveChoice), (Blues, Effect::Cancel)]
    );
}

#[test]
fn a_failed_download_frees_the_slot_too() {
    use RadioPack::*;
    let mut packs = Packs::default();
    packs.next(Country, add(), &total);
    packs.next(Rap, add(), &total);
    let effects = packs.next(Country, Event::Failed(Failure::Network), &total);
    assert_eq!(
        effects,
        vec![
            (Country, Effect::Announce(Line::Failed)),
            (Rap, Effect::Download)
        ]
    );
}

#[test]
fn an_update_holds_the_slot_and_keeps_its_copy_mounted() {
    use RadioPack::*;
    let mut packs = Packs::default();
    packs.reset(Rap, PackState::with_choice(Choice::Yes));
    let effects = packs.next(Rap, Event::Startup(DiskCheck::Outdated), &total);
    assert_eq!(effects, vec![(Rap, Effect::Mount), (Rap, Effect::Update)]);
    assert!(packs.get(Rap).installed());
    // A pack added now waits for the update.
    packs.next(Country, add(), &total);
    assert_eq!(packs.queue(), &[Country]);
    let effects = packs.next(Rap, Event::Verified, &total);
    assert_eq!(
        effects,
        vec![
            (Rap, Effect::Unmount),
            (Rap, Effect::Swap),
            (Rap, Effect::Mount),
            (Country, Effect::Download),
        ]
    );
}

#[test]
fn download_all_queues_every_missing_pack_and_speaks_once_at_the_end() {
    use RadioPack::*;
    let list = [Country, Blues, Rap];
    let mut packs = Packs::default();
    packs.reset(Blues, at(Choice::Yes, Install::Installed));
    let effects = packs.add_all(&list, &total);
    assert_eq!(
        effects,
        vec![
            (Country, Effect::SaveChoice),
            (Country, Effect::Download),
            (Rap, Effect::SaveChoice),
        ]
    );
    assert_eq!(
        installs(&packs, &list),
        vec![
            Install::Downloading {
                done: 0,
                total: TOTAL,
                player_started: true,
                batch: true
            },
            Install::Installed,
            Install::Queued {
                player_started: true,
                batch: true,
                update: false
            },
        ]
    );
    // Nothing is said for Country alone.
    let effects = packs.next(Country, Event::Verified, &total);
    assert_eq!(
        effects,
        vec![(Country, Effect::Mount), (Rap, Effect::Download)]
    );
    // Rap ends the batch: one line.
    let effects = packs.next(Rap, Event::Verified, &total);
    assert_eq!(
        effects,
        vec![
            (Rap, Effect::Mount),
            (Rap, Effect::Announce(Line::BatchDone { failed: 0 })),
        ]
    );
    // Asked again with everything in: nothing.
    assert!(packs.add_all(&list, &total).is_empty());
}

#[test]
fn a_batch_counts_its_failures_and_retries_failed_packs() {
    use RadioPack::*;
    let list = [Country, Blues, Rap];
    let mut packs = Packs::default();
    packs.reset(Blues, at(Choice::Yes, Install::Failed(Failure::Network)));
    packs.add_all(&list, &total);
    assert_eq!(packs.queue(), &[Blues, Rap], "the failed pack is retried");
    packs.next(Country, Event::Failed(Failure::Network), &total);
    packs.next(Blues, Event::Verified, &total);
    let effects = packs.next(Rap, Event::Failed(Failure::Digest), &total);
    assert_eq!(
        effects,
        vec![(Rap, Effect::Announce(Line::BatchDone { failed: 2 }))]
    );
    // The next batch starts counting afresh.
    packs.add_all(&list, &total);
    packs.next(Country, Event::Verified, &total);
    let effects = packs.next(Rap, Event::Verified, &total);
    assert_eq!(
        effects.last(),
        Some(&(Rap, Effect::Announce(Line::BatchDone { failed: 0 })))
    );
}

#[test]
fn a_pack_added_on_its_own_during_a_batch_keeps_its_own_line() {
    use RadioPack::*;
    let mut packs = Packs::default();
    packs.add_all(&[Country, Blues], &total);
    packs.next(Rap, add(), &total);
    packs.next(Country, Event::Verified, &total);
    let effects = packs.next(Blues, Event::Verified, &total);
    assert!(effects.contains(&(Blues, Effect::Announce(Line::BatchDone { failed: 0 }))));
    assert!(effects.contains(&(Rap, Effect::Download)));
    let effects = packs.next(Rap, Event::Verified, &total);
    assert_eq!(
        effects,
        vec![
            (Rap, Effect::Mount),
            (Rap, Effect::Announce(Line::Installed))
        ]
    );
}

#[test]
fn status_names_every_pack_by_slug() {
    let mut packs = Packs::default();
    packs.reset(RadioPack::Rap, at(Choice::Yes, Install::Installed));
    assert_eq!(
        packs.status(&[RadioPack::Country, RadioPack::Rap]),
        "country: choice=undecided install=not installed; rap: choice=yes install=installed"
    );
}
