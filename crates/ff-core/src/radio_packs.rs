//! Freight Fate's radio station packs: which pack holds which station, and
//! where each pack comes from.
//!
//! Every Freight Fate station plays from a pack. A pack is one format's
//! stations, because the stations of a format share their song pool:
//! Country is The Rawhide, Big Wheel Country, Prairie Line and Big Sky
//! Country. [`RadioPack`] names the packs and [`PACKS`] is their table.
//!
//! A pack's [`Source`] says where its clips are:
//!
//! - [`Source::Download`]: a file the player adds or removes from Settings,
//!   Audio, Radio stations, kept in `<data dir>/packs/`. Every pack is one
//!   since the music pack was cut (`cargo tools split-music-pack`); The
//!   Sticky's was the first, and Channel 3000's, once shipped beside the
//!   game, the last. A source checkout also mounts a pack found in
//!   `assets/` (`cargo tools fetch-radio-packs`).
//! - [`Source::InMusicPack`]: inside `music.pak`, counted as installed with
//!   no row in Settings. No pack is any more; a test can still make one so.
//!
//! Inside a station pack an entry keeps its `music/...` name, so the packs
//! were cut from `music.pak` byte for byte, and [`pack_for_key`] routes the
//! name to the pack's slot. The Sticky's entries are under `rap/` and
//! Channel 3000's under `c3k/`: neither was ever in `music.pak`.
//!
//! Which pack holds a clip is derived from the tables that define the
//! stations, never from a hand list of keys: a song from the playlist pool
//! it is in, a host break from the station its host voices, a station ID
//! from its station. The menus' music, the sleeper berth, every ad and the
//! eight station songs the menus borrow stay in `music.pak` (`None`), so the
//! menus sound the same with no station installed.
//!
//! The install state machine is [`install`].

pub mod install;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use once_cell::sync::Lazy;

use crate::assets_pack::PackSlot;

/// One radio station pack, in the order the Settings list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RadioPack {
    Roadhouse,
    Country,
    ClassicRock,
    Blues,
    Jazz,
    Oldies,
    Gospel,
    Tejano,
    Synthwave,
    Rap,
    Channel3000,
}

/// Where a published pack is, and what it must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackPin {
    pub url: &'static str,
    /// The SHA-256 every download and installed copy is checked against.
    pub sha256: &'static str,
    /// The size in bytes: a download stops here.
    pub bytes: u64,
}

/// Where a pack's clips are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Inside `music.pak`, shipped with the game.
    InMusicPack,
    /// A download into the player's data folder.
    Download(PackPin),
}

/// One row of [`PACKS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackRow {
    pub pack: RadioPack,
    /// The slug: settings, the agent server and `FREIGHT_FATE_RADIO_PACK_*`.
    pub slug: &'static str,
    /// The file in `<data dir>/packs/`.
    pub file: &'static str,
    /// What the player hears: the Settings row's label and the spoken
    /// results.
    pub spoken: &'static str,
    /// The catalog playlists whose stations the pack holds.
    pub playlists: &'static [&'static str],
    pub source: Source,
}

/// The pack table, in [`RadioPack`] order.
pub const PACKS: [PackRow; 11] = [
    PackRow {
        pack: RadioPack::Roadhouse,
        slug: "roadhouse",
        file: "radio-roadhouse.pak",
        spoken: "Roadhouse and Night Line",
        playlists: &["route", "night"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-roadhouse-50f17ee5.pak",
            sha256: "50f17ee53e414c149440121b69ae9aad17c303b938baefb1b2492cc459b83103",
            bytes: 90_635_613,
        }),
    },
    PackRow {
        pack: RadioPack::Country,
        slug: "country",
        file: "radio-country.pak",
        spoken: "Country",
        playlists: &["country"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-country-887e4629.pak",
            sha256: "887e462966e0d5c8f3836f844eab86b26068b6f1c98df7efd995a17fc889dd5c",
            bytes: 73_929_507,
        }),
    },
    PackRow {
        pack: RadioPack::ClassicRock,
        slug: "classic-rock",
        file: "radio-classic-rock.pak",
        spoken: "Classic rock",
        playlists: &["classic_rock"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-classic-rock-65120e9c.pak",
            sha256: "65120e9ca5f5e2ea84afb00e21f90f113a28e429d599a1436e17ce31b618cc3c",
            bytes: 43_107_964,
        }),
    },
    PackRow {
        pack: RadioPack::Blues,
        slug: "blues",
        file: "radio-blues.pak",
        spoken: "Blues",
        playlists: &["blues"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-blues-f914d910.pak",
            sha256: "f914d910570c36261de7305427b73a4f60553b5a5da853d365354782de67da14",
            bytes: 35_737_420,
        }),
    },
    PackRow {
        pack: RadioPack::Jazz,
        slug: "jazz",
        file: "radio-jazz.pak",
        spoken: "Jazz",
        playlists: &["jazz"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-jazz-da59082d.pak",
            sha256: "da59082d2b24a10753ab4c48eb6cca850645b4d7ee3afd793ef5b3aaf40fb87c",
            bytes: 35_889_230,
        }),
    },
    PackRow {
        pack: RadioPack::Oldies,
        slug: "oldies",
        file: "radio-oldies.pak",
        spoken: "Oldies",
        playlists: &["oldies"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-oldies-d0488bcc.pak",
            sha256: "d0488bcc54b3b9630a3b5778a1895192f9eef4eef0614ab9a07aa47519b45e10",
            bytes: 14_034_352,
        }),
    },
    PackRow {
        pack: RadioPack::Gospel,
        slug: "gospel",
        file: "radio-gospel.pak",
        spoken: "Gospel",
        playlists: &["gospel"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-gospel-78ca4cc8.pak",
            sha256: "78ca4cc8fb0e5e4efdb1cc9fd7f310b47d6f97714c139074e8c7f89de0bda374",
            bytes: 16_845_512,
        }),
    },
    PackRow {
        pack: RadioPack::Tejano,
        slug: "tejano",
        file: "radio-tejano.pak",
        spoken: "Tejano",
        playlists: &["tejano"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-tejano-f69fd06c.pak",
            sha256: "f69fd06ce6686876f89eaaf9d2df2c1d936c55112e5d5b5b8bd6f241874532fa",
            bytes: 15_988_963,
        }),
    },
    PackRow {
        pack: RadioPack::Synthwave,
        slug: "synthwave",
        file: "radio-synthwave.pak",
        spoken: "Synthwave",
        playlists: &["synthwave"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/radio-synthwave-e0948eed.pak",
            sha256: "e0948eed47b4219e3682ec06f1057da9cd0a587fc4f6c7d09bf0eb35d8c35058",
            bytes: 18_427_884,
        }),
    },
    PackRow {
        pack: RadioPack::Rap,
        slug: "rap",
        file: crate::radio_rap::RAP_PACK_NAME,
        spoken: "The Sticky 89.9",
        playlists: &[crate::radio_rap::RAP_PLAYLIST],
        source: Source::Download(PackPin {
            url: crate::radio_rap::PACK_URL,
            sha256: crate::radio_rap::PACK_SHA256,
            bytes: crate::radio_rap::PACK_BYTES,
        }),
    },
    PackRow {
        pack: RadioPack::Channel3000,
        slug: "channel3000",
        file: crate::channel3000::CHANNEL_3000_PACK_NAME,
        spoken: "Channel 3000",
        playlists: &["channel3000"],
        source: Source::Download(PackPin {
            url: "https://crisp-crystal-9a9y.here.now/channel3000-a8343d91.pak",
            sha256: "a8343d916fdd31083a46497dd393865cbc78f4045faa9c6ef42f817f684dd179",
            bytes: 114_351_763,
        }),
    },
];

impl RadioPack {
    /// Every pack, in table order.
    pub const ALL: [RadioPack; 11] = [
        RadioPack::Roadhouse,
        RadioPack::Country,
        RadioPack::ClassicRock,
        RadioPack::Blues,
        RadioPack::Jazz,
        RadioPack::Oldies,
        RadioPack::Gospel,
        RadioPack::Tejano,
        RadioPack::Synthwave,
        RadioPack::Rap,
        RadioPack::Channel3000,
    ];

    /// The pack's place in the table.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn row(self) -> &'static PackRow {
        &PACKS[self.index()]
    }

    pub fn slug(self) -> &'static str {
        self.row().slug
    }

    pub fn spoken(self) -> &'static str {
        self.row().spoken
    }

    pub fn file(self) -> &'static str {
        self.row().file
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pack| pack.slug() == slug)
    }

    /// Where the clips are, after any test override
    /// ([`set_source_override`]).
    pub fn source(self) -> Source {
        match OVERRIDES[self.index()].load(Ordering::SeqCst) {
            OVERRIDE_IN_MUSIC_PACK => Source::InMusicPack,
            _ => self.row().source,
        }
    }

    /// Whether the pack is a download, so its clips route to its slot.
    pub fn is_download(self) -> bool {
        match OVERRIDES[self.index()].load(Ordering::SeqCst) {
            OVERRIDE_DOWNLOAD => true,
            OVERRIDE_IN_MUSIC_PACK => false,
            _ => matches!(self.row().source, Source::Download(_)),
        }
    }

    /// The pack's slot, which every default pack view routes its clips to.
    pub fn slot(self) -> Arc<PackSlot> {
        Arc::clone(&SLOTS[self.index()])
    }
}

const OVERRIDE_NONE: u8 = 0;
const OVERRIDE_DOWNLOAD: u8 = 1;
const OVERRIDE_IN_MUSIC_PACK: u8 = 2;

static OVERRIDES: [AtomicU8; RadioPack::ALL.len()] =
    [const { AtomicU8::new(OVERRIDE_NONE) }; RadioPack::ALL.len()];

/// Make `pack` a download (`Some(true)`), a part of `music.pak`
/// (`Some(false)`) or what the table says (`None`). Only the game's test
/// pins (`FREIGHT_FATE_RADIO_PACK_PINS`) use this, once at launch, so a
/// list of several downloads can be driven before the packs are cut.
pub fn set_source_override(pack: RadioPack, download: Option<bool>) {
    let value = match download {
        None => OVERRIDE_NONE,
        Some(true) => OVERRIDE_DOWNLOAD,
        Some(false) => OVERRIDE_IN_MUSIC_PACK,
    };
    OVERRIDES[pack.index()].store(value, Ordering::SeqCst);
}

static SLOTS: Lazy<Vec<Arc<PackSlot>>> = Lazy::new(|| {
    RadioPack::ALL
        .iter()
        .map(|pack| Arc::new(PackSlot::for_pack(*pack)))
        .collect()
});

/// The pack whose stations play `playlist`; anything unknown is `None`.
pub fn pack_for_playlist(playlist: &str) -> Option<RadioPack> {
    PACKS
        .iter()
        .find(|row| row.playlists.contains(&playlist))
        .map(|row| row.pack)
}

/// The pack holding a catalog station, by its playlist.
pub fn pack_for_station(station: &crate::radio::RadioStation) -> Option<RadioPack> {
    pack_for_playlist(&station.playlist)
}

/// Every built-in or regional station a pack holds, by catalog id.
pub fn stations_of(pack: RadioPack) -> Vec<&'static crate::radio::RadioStation> {
    crate::radio::default_radio_catalog()
        .iter()
        .filter(|station| pack_for_station(station) == Some(pack))
        .collect()
}

/// Which pack holds a music or radio clip, by its key (`radio_country_...`,
/// `host_rawhide_01`, `rap/...`, `c3k/...`). `None` is a clip kept in the
/// game.
pub fn pack_for_key(key: &str) -> Option<RadioPack> {
    if key.starts_with(crate::radio_rap::CLIP_KEY_PREFIX) {
        return Some(RadioPack::Rap);
    }
    if key.starts_with(crate::channel3000::CLIP_KEY_PREFIX) {
        return Some(RadioPack::Channel3000);
    }
    KEY_HOMES.get(key).copied()
}

/// The keys the menus play: they stay in `music.pak` whatever station
/// pool they also sit in.
fn kept_in_game() -> HashSet<String> {
    use crate::music::*;
    MENU_TRACKS
        .iter()
        .chain(MENU_ROTATION_TRACKS.iter())
        .chain(std::iter::once(&*MENU_NIGHT_TRACK))
        .chain(MENU_DAY_ROTATION_TRACKS.iter())
        .chain(MENU_NIGHT_ROTATION_TRACKS.iter())
        .chain(MENU_LATE_CAREER_ROTATION_TRACKS.iter())
        .chain(std::iter::once(&*SLEEPER_BERTH_TRACK))
        .map(|track| track.key.clone())
        .chain(
            crate::radio_content::ad_spots()
                .iter()
                .map(|t| t.key.clone()),
        )
        .collect()
}

static KEY_HOMES: Lazy<HashMap<String, RadioPack>> = Lazy::new(|| {
    use crate::music::*;
    let kept = kept_in_game();
    let mut homes: HashMap<String, RadioPack> = HashMap::new();
    let mut put = |key: &str, pack: Option<RadioPack>| {
        if let Some(pack) = pack {
            if !kept.contains(key) {
                homes.entry(key.to_string()).or_insert(pack);
            }
        }
    };
    // Songs: the pool they are in. The Roadhouse plays the drive pools.
    for track in DAY_DRIVE_TRACKS.iter().chain(NIGHT_DRIVE_TRACKS.iter()) {
        put(&track.key, Some(RadioPack::Roadhouse));
    }
    for (playlist, pool) in STATION_PLAYLISTS.iter() {
        for track in pool {
            put(&track.key, pack_for_playlist(playlist));
        }
    }
    // Host breaks and station IDs: the station that airs them.
    for station in crate::radio::default_radio_catalog() {
        let pack = pack_for_station(station);
        if !station.host.is_empty() {
            for track in station_host_segments(&station.host) {
                put(&track.key, pack);
            }
        }
        for track in crate::radio_content::station_ids(&station.id) {
            put(&track.key, pack);
        }
    }
    homes
});

/// Every clip key a pack holds, sorted. Channel 3000's come from its
/// manifest, each as `c3k/<key>`; the rest from the station tables.
pub fn keys_of(pack: RadioPack) -> Vec<String> {
    if pack == RadioPack::Channel3000 {
        let mut keys: Vec<String> = crate::channel3000::default_manifest()
            .map(|manifest| {
                manifest
                    .clips
                    .iter()
                    .map(|clip| crate::channel3000::clip_asset_key(&clip.key))
                    .collect()
            })
            .unwrap_or_default();
        keys.sort();
        keys.dedup();
        return keys;
    }
    let mut keys: Vec<String> = KEY_HOMES
        .iter()
        .filter(|(_, home)| **home == pack)
        .map(|(key, _)| key.clone())
        .collect();
    keys.sort();
    keys
}

/// Every `music/` clip key the game reads, sorted: songs, host breaks,
/// station IDs, the sleeper berth and the ads. Each is in `music.pak` or in
/// the station pack [`pack_for_key`] names.
pub fn music_keys() -> Vec<String> {
    use crate::music::*;
    let mut keys: Vec<String> = ALL_MUSIC_TRACKS
        .iter()
        .chain(ALL_HOST_SEGMENTS.iter())
        .chain(std::iter::once(&*SLEEPER_BERTH_TRACK))
        .chain(crate::radio_content::ad_spots().iter())
        .map(|track| track.key.clone())
        .collect();
    for station in crate::radio::default_radio_catalog() {
        keys.extend(
            crate::radio_content::station_ids(&station.id)
                .iter()
                .map(|t| t.key.clone()),
        );
    }
    keys.retain(|key| !key.starts_with(crate::radio_rap::CLIP_KEY_PREFIX));
    keys.sort();
    keys.dedup();
    keys
}

/// The name a pack file is published under: its own name with the first
/// eight hex digits of its SHA-256 (`radio-country-1a2b3c4d.pak`), so a
/// rebuild never replaces a file an older build still pins.
pub fn published_name(file: &str, sha256: &str) -> String {
    let stem = file.strip_suffix(".pak").unwrap_or(file);
    format!(
        "{stem}-{}.pak",
        &sha256.to_ascii_lowercase()[..8.min(sha256.len())]
    )
}

/// The folder station packs live in: `<data dir>/packs`.
pub fn packs_dir(data_dir: &Path) -> PathBuf {
    crate::radio_rap::packs_dir(data_dir)
}

/// Where a pack is installed.
pub fn installed_path(data_dir: &Path, pack: RadioPack) -> PathBuf {
    packs_dir(data_dir).join(pack.file())
}

/// The digest recorded beside an installed pack once it was checked, so
/// the next start does not hash the whole pack again.
pub fn digest_record_path(data_dir: &Path, pack: RadioPack) -> PathBuf {
    packs_dir(data_dir).join(format!("{}.sha256", pack.file()))
}

/// A pack that was meant to be deleted but could not be (Windows keeps an
/// open file), so the next start deletes it.
pub fn pending_delete_path(data_dir: &Path, pack: RadioPack) -> PathBuf {
    packs_dir(data_dir).join(format!("{}.delete", pack.file()))
}

/// A verified update waiting to replace the installed copy, which stays
/// mounted until the swap.
pub fn update_path(data_dir: &Path, pack: RadioPack) -> PathBuf {
    packs_dir(data_dir).join(format!("{}.update", pack.file()))
}

/// A size as the player hears it: whole megabytes, at least one.
pub fn megabytes(bytes: u64) -> u64 {
    (bytes as f64 / 1e6).round().max(1.0) as u64
}

/// The stations a pack holds, as its Settings row's help reads them:
/// "The Rawhide 98.1, Big Wheel Country 104.5, Prairie Line 95.7 and Big
/// Sky Country 99.3."
pub fn station_list(pack: RadioPack) -> String {
    let names: Vec<String> = stations_of(pack)
        .iter()
        .map(|station| station.name.clone())
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => format!("{one}."),
        [rest @ .., last] => format!("{} and {last}.", rest.join(", ")),
    }
}

/// The saved choices of the packs other than The Sticky, whose choice keeps
/// its own setting (`radio_rap_pack`) from before the list: "country=yes;
/// blues=no". Unknown slugs and values are dropped.
pub fn parse_choices(text: &str) -> Vec<(RadioPack, install::Choice)> {
    text.split(';')
        .filter_map(|part| {
            let (slug, value) = part.split_once('=')?;
            let pack = RadioPack::from_slug(slug.trim())?;
            let choice = install::Choice::from_setting(value.trim());
            (pack != RadioPack::Rap && choice != install::Choice::Undecided)
                .then_some((pack, choice))
        })
        .collect()
}

/// [`parse_choices`] backwards: only answered packs, in table order.
pub fn format_choices(choices: &[(RadioPack, install::Choice)]) -> String {
    let mut sorted: Vec<&(RadioPack, install::Choice)> = choices
        .iter()
        .filter(|(pack, choice)| *pack != RadioPack::Rap && *choice != install::Choice::Undecided)
        .collect();
    sorted.sort_by_key(|(pack, _)| *pack);
    sorted.dedup_by_key(|(pack, _)| *pack);
    sorted
        .iter()
        .map(|(pack, choice)| format!("{}={}", pack.slug(), choice.as_setting()))
        .collect::<Vec<_>>()
        .join(";")
}
