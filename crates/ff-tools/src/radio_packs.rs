//! The radio station packs: cutting them from the music pack, fetching the
//! published ones into a source checkout, and proving the published ones
//! whole.
//!
//! - `split-music-pack` cuts the 2.0 music pack (`music-9782a9ba.pak`) into
//!   the small `music.pak` the game ships and nine station packs, routing
//!   each entry by `ff_core::radio_packs::pack_for_key` and copying it
//!   untouched. The output is in `build/radio-packs/`, with a copy of each
//!   file under the name it is published as and `pins.json`.
//! - `fetch-radio-packs` downloads every pinned station pack into
//!   `assets/`, where a source checkout mounts it.
//! - `verify-radio-packs` downloads every pinned station pack and checks its
//!   digest and that it carries every clip the game routes to it. With
//!   `--published` it only asks each file's size, the check a release build
//!   makes.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ff_core::assets_pack::{split_pack, SoundPack};
use ff_core::radio_packs::{music_keys, pack_for_key, published_name, RadioPack};

use crate::cli::{Args, Spec};
use crate::release::station_packs::{self, StationPin, STATION_PACKS};
use crate::util::{self, Result};

/// The music pack the station packs were cut from: the 2.0 pack before the
/// cut, with every station inside it.
pub const SOURCE_MUSIC_URL: &str = "https://crisp-crystal-9a9y.here.now/music-9782a9ba.pak";
pub const SOURCE_MUSIC_SHA256: &str =
    "9782a9ba3f259f60609a5df5097cfcc2a9ddbc970d607687fe115608ee4bf691";

/// Where the cut is written, under the checkout.
const OUT_DIR: &str = "build/radio-packs";

/// The packs a cut writes, in order: `music.pak` first, then every station
/// pack but The Sticky's and Channel 3000's, which were never in the music
/// pack.
fn cut_packs() -> Vec<Option<RadioPack>> {
    std::iter::once(None)
        .chain(
            RadioPack::ALL
                .into_iter()
                .filter(|pack| !matches!(pack, RadioPack::Rap | RadioPack::Channel3000))
                .map(Some),
        )
        .collect()
}

fn file_of(pack: Option<RadioPack>) -> &'static str {
    pack.map_or(
        ff_core::assets_pack::DEFAULT_MUSIC_PACK_NAME,
        RadioPack::file,
    )
}

fn slug_of(pack: Option<RadioPack>) -> &'static str {
    pack.map_or("music", RadioPack::slug)
}

/// `music/<key>.<ext>` back to its key.
fn key_of(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("music/")?;
    Some(rest.rsplit_once('.').map_or(rest, |(stem, _)| stem))
}

/// One file the cut wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutFile {
    pub slug: &'static str,
    pub file: &'static str,
    pub path: PathBuf,
    pub published: String,
    pub entries: usize,
    pub bytes: u64,
    pub sha256: String,
}

/// Cut `source` into `out_dir`. Every entry must be a clip the game's
/// tables name, and every clip they name must land in an output.
pub fn cut(source: &Path, out_dir: &Path) -> Result<Vec<CutFile>> {
    let packs = cut_packs();
    let known: HashSet<String> = music_keys().into_iter().collect();
    let outputs: Vec<PathBuf> = packs.iter().map(|p| out_dir.join(file_of(*p))).collect();
    let route = |name: &str| -> std::result::Result<usize, String> {
        let key = key_of(name)
            .ok_or_else(|| "is outside music/, so no station or menu plays it".to_string())?;
        if !known.contains(key) {
            return Err("has no key in the game's tables".into());
        }
        let home = pack_for_key(key);
        packs
            .iter()
            .position(|p| *p == home)
            .ok_or_else(|| format!("belongs to {home:?}, which is not cut from the music pack"))
    };
    let names = split_pack(source, &outputs, &route).map_err(|e| format!("{e}"))?;
    let landed: HashSet<&str> = names.iter().flatten().filter_map(|n| key_of(n)).collect();
    let missing: Vec<&String> = known
        .iter()
        .filter(|k| !landed.contains(k.as_str()))
        .collect();
    if !missing.is_empty() {
        let mut missing: Vec<&str> = missing.iter().map(|s| s.as_str()).collect();
        missing.sort_unstable();
        return Err(format!(
            "{} clip(s) the game reads are in no output: {}",
            missing.len(),
            missing.join(", ")
        ));
    }
    let mut cut = Vec::with_capacity(packs.len());
    for ((pack, path), held) in packs.iter().zip(&outputs).zip(&names) {
        let sha256 = util::file_sha256(path)?;
        let file = file_of(*pack);
        cut.push(CutFile {
            slug: slug_of(*pack),
            file,
            path: path.clone(),
            published: published_name(file, &sha256),
            entries: held.len(),
            bytes: path.metadata().map_err(|e| e.to_string())?.len(),
            sha256,
        });
    }
    Ok(cut)
}

/// `pins.json`: each file by slug, with its published name and address.
fn pins_json(cut: &[CutFile]) -> String {
    let mut map = serde_json::Map::new();
    for file in cut {
        map.insert(
            file.slug.to_string(),
            serde_json::json!({
                "file": file.file,
                "published": file.published,
                "url": format!("{}/{}", station_packs::HOST, file.published),
                "sha256": file.sha256,
                "bytes": file.bytes,
                "entries": file.entries,
            }),
        );
    }
    let mut text =
        serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or_default();
    text.push('\n');
    text
}

fn table(cut: &[CutFile]) -> String {
    let mut out = format!(
        "{:<32} {:>7} {:>11}  {}\n",
        "File", "Entries", "Bytes", "SHA-256"
    );
    for file in cut {
        out.push_str(&format!(
            "{:<32} {:>7} {:>11}  {}\n",
            file.published, file.entries, file.bytes, file.sha256
        ));
    }
    out
}

/// The source pack: `--from`, else `assets/music.pak` when it is the
/// source pin, else a verified download into the output folder.
fn source_pack(from: Option<PathBuf>, out_dir: &Path) -> Result<PathBuf> {
    if let Some(from) = from {
        return Ok(from);
    }
    let assets = util::repo_root().join("assets").join("music.pak");
    if assets.is_file() && util::file_sha256(&assets)? == SOURCE_MUSIC_SHA256 {
        return Ok(assets);
    }
    let path = out_dir.join("source").join("music-9782a9ba.pak");
    crate::release::packs::ensure_pinned_pack(
        &path,
        SOURCE_MUSIC_URL,
        SOURCE_MUSIC_SHA256,
        "Music pack to cut",
    )?;
    Ok(path)
}

pub fn split_main(argv: &[String]) -> Result<i32> {
    let usage = "usage: split-music-pack [--from FILE] [--out DIR]";
    let args = Args::parse(
        argv,
        &Spec {
            values: &["from", "out"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{usage}"))?;
    let out_dir = args
        .path("out")
        .unwrap_or_else(|| util::repo_root().join(OUT_DIR));
    let source = source_pack(args.path("from"), &out_dir)?;
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    // A copy from an earlier cut would sit beside this one's under an old
    // name; the folder holds only this cut.
    for entry in std::fs::read_dir(&out_dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_file() && path.extension().is_some_and(|e| e == "pak") {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    println!("Cutting {}", source.display());
    let cut = cut(&source, &out_dir)?;
    for file in &cut {
        util::copy_file(&file.path, &out_dir.join(&file.published))?;
    }
    util::write_text(&out_dir.join("pins.json"), &pins_json(&cut))?;
    print!("{}", table(&cut));
    println!(
        "Wrote {} and pins.json; publish the files under their published names.",
        out_dir.display()
    );
    Ok(0)
}

/// The clips the game routes to `pin`'s pack, as entry names without the
/// extension (`music/radio_country_two_lane`, `rap/...`, `c3k/...`).
/// Channel 3000's are every clip its manifest names.
fn wanted_entries(pin: &StationPin) -> Result<BTreeSet<String>> {
    let pack = RadioPack::from_slug(pin.slug)
        .ok_or_else(|| format!("{} is not a station pack the game knows", pin.slug))?;
    let folder = pack.slot().prefix();
    let wanted: BTreeSet<String> = ff_core::radio_packs::keys_of(pack)
        .into_iter()
        .map(|key| {
            if key.starts_with(folder) {
                key
            } else {
                format!("{folder}{key}")
            }
        })
        .collect();
    if wanted.is_empty() {
        return Err(format!("the game routes no clips to {}", pin.slug));
    }
    Ok(wanted)
}

/// Prove a fetched pack carries every clip the game routes to it and
/// nothing it does not.
pub fn check_pack_contents(pin: &StationPin, path: &Path) -> Result<()> {
    let pack = SoundPack::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let held: BTreeMap<String, String> = pack
        .names()
        .into_iter()
        .map(|name| {
            let stem = name
                .rsplit_once('.')
                .map_or(name.clone(), |(s, _)| s.into());
            (stem, name)
        })
        .collect();
    let wanted = wanted_entries(pin)?;
    let missing: Vec<&String> = wanted.iter().filter(|w| !held.contains_key(*w)).collect();
    let extra: Vec<&String> = held
        .iter()
        .filter(|(stem, _)| !wanted.contains(*stem))
        .map(|(_, name)| name)
        .collect();
    if !missing.is_empty() || !extra.is_empty() {
        return Err(format!(
            "{} does not hold what the game routes to it: missing {:?}, not its own {:?}",
            pin.published(),
            missing.iter().take(5).collect::<Vec<_>>(),
            extra.iter().take(5).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

pub fn fetch_main(argv: &[String]) -> Result<i32> {
    Args::parse(
        argv,
        &Spec {
            values: &[],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\nusage: fetch-radio-packs"))?;
    let assets = util::repo_root().join("assets");
    for pin in STATION_PACKS {
        let path = assets.join(pin.file);
        station_packs::ensure_station_pack(&pin, &path)?;
        println!("{}: {}", pin.file, path.display());
    }
    Ok(0)
}

pub fn verify_main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["dir"],
            flags: &["published"],
        },
    )
    .map_err(|e| format!("{e}\nusage: verify-radio-packs [--dir DIR] [--published]"))?;
    if args.flag("published") {
        // Sizes only: the check a release build makes, without downloads.
        station_packs::require_published()?;
        println!("All {} station packs published.", STATION_PACKS.len());
        return Ok(0);
    }
    let dir = args
        .path("dir")
        .unwrap_or_else(|| util::repo_root().join(OUT_DIR).join("verify"));
    let mut failed = Vec::new();
    for pin in STATION_PACKS {
        let path = dir.join(pin.published());
        let result = station_packs::ensure_station_pack(&pin, &path)
            .and_then(|()| check_pack_contents(&pin, &path));
        match result {
            Ok(()) => println!("{}: whole, every clip present", pin.published()),
            Err(err) => {
                eprintln!("{}: {err}", pin.published());
                failed.push(pin.published());
            }
        }
    }
    if failed.is_empty() {
        println!("All {} station packs verified.", STATION_PACKS.len());
        Ok(0)
    } else {
        Err(format!(
            "{} station pack(s) failed: {}",
            failed.len(),
            failed.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cut_writes_music_first_then_every_station_pack_but_the_sticky_and_channel_3000() {
        let packs = cut_packs();
        assert_eq!(packs.len(), 10);
        assert_eq!(file_of(packs[0]), "music.pak");
        assert!(!packs.contains(&Some(RadioPack::Rap)));
        assert!(!packs.contains(&Some(RadioPack::Channel3000)));
        assert_eq!(
            key_of("music/radio_country_two_lane.opus"),
            Some("radio_country_two_lane")
        );
        assert_eq!(key_of("c3k/x.opus"), None);
    }

    #[test]
    fn channel_3000_must_hold_every_manifest_clip_and_nothing_else() {
        let pin = STATION_PACKS
            .iter()
            .find(|pin| pin.slug == "channel3000")
            .expect("Channel 3000 is pinned");
        let wanted = wanted_entries(pin).unwrap();
        let manifest = ff_core::channel3000::default_manifest().expect("the manifest loads");
        assert_eq!(wanted.len(), manifest.all_clips().count());
        assert!(wanted.iter().all(|w| w.starts_with("c3k/")));

        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        std::fs::create_dir_all(tree.join("c3k")).unwrap();
        for name in &wanted {
            std::fs::write(tree.join(format!("{name}.opus")), b"x").unwrap();
        }
        let pack = dir.path().join("channel3000.pak");
        ff_core::assets_pack::write_pack(&tree, &pack, None, None).unwrap();
        check_pack_contents(pin, &pack).unwrap();
        std::fs::write(tree.join("c3k/not_in_the_manifest.opus"), b"x").unwrap();
        ff_core::assets_pack::write_pack(&tree, &pack, None, None).unwrap();
        assert!(check_pack_contents(pin, &pack).is_err());
    }

    /// A small music pack holding every clip the game reads, cut twice:
    /// the same ten digests, each clip in its home.
    #[test]
    fn a_cut_is_deterministic_and_puts_each_clip_in_its_home() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        for key in music_keys() {
            let path = tree.join("music").join(format!("{key}.opus"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, key.as_bytes()).unwrap();
        }
        let source = dir.path().join("music-src.pak");
        ff_core::assets_pack::write_pack(&tree, &source, None, None).unwrap();
        let one = cut(&source, &dir.path().join("one")).unwrap();
        let two = cut(&source, &dir.path().join("two")).unwrap();
        let digests = |c: &[CutFile]| c.iter().map(|f| f.sha256.clone()).collect::<Vec<_>>();
        assert_eq!(digests(&one), digests(&two));
        assert_eq!(one.len(), 10);
        let entries: BTreeMap<&str, usize> = one.iter().map(|f| (f.slug, f.entries)).collect();
        assert_eq!(entries["roadhouse"], 74);
        assert_eq!(entries["music"], 52);
        let country = SoundPack::open(&one[2].path).unwrap();
        assert_eq!(one[2].slug, "country");
        assert!(country.has("music/host_rawhide_01.opus"));
        assert!(!country.has("music/menu_theme.opus"));
        assert!(one[2].published.starts_with("radio-country-"));
    }

    #[test]
    fn a_stray_entry_or_a_missing_clip_stops_the_cut() {
        let dir = tempfile::tempdir().unwrap();
        let tree = dir.path().join("tree");
        let keys = music_keys();
        for key in &keys[1..] {
            let path = tree.join("music").join(format!("{key}.opus"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, key.as_bytes()).unwrap();
        }
        let source = dir.path().join("short.pak");
        ff_core::assets_pack::write_pack(&tree, &source, None, None).unwrap();
        let err = cut(&source, &dir.path().join("out")).unwrap_err();
        assert!(err.contains(&keys[0]), "{err}");

        std::fs::write(tree.join("music").join(format!("{}.opus", keys[0])), b"x").unwrap();
        std::fs::write(tree.join("music").join("mystery_song.opus"), b"x").unwrap();
        ff_core::assets_pack::write_pack(&tree, &source, None, None).unwrap();
        let err = cut(&source, &dir.path().join("out")).unwrap_err();
        assert!(err.contains("mystery_song"), "{err}");
    }
}
