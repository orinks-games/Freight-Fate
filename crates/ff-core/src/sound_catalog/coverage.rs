//! Every sound the game plays is taught on the Learn game sounds screen, or
//! left out on the record.
//!
//! The Python game had this check (`tests/test_sound_catalog.py`); the port
//! dropped it, and new cues went in for weeks with nothing failing (the assist
//! earcons, the windshield cues). This is its replacement.
//!
//! It reads the game's own source, not a list kept by hand: every string
//! literal shaped like a sound key ("vehicle/brake_clunk") in a folder the
//! game plays sounds from must be catalogued, listed in [`SELF_EXPLANATORY`],
//! or listed in [`AWAITING_RECORDINGS`]. The folders are found the same way,
//! from the constants and audio calls that name them, plus every folder in
//! `assets/sounds.pak`, so a cue in a brand-new folder is caught too.
//!
//! A literal ending in "_" or "/" is a prefix a key is built from (the jake
//! bands, the seam banks), not a key, and is skipped. Test code is skipped:
//! files named `tests.rs` or under a `tests` folder, and everything after a
//! file's `#[cfg(test)]` module. So is the catalog itself, which names every
//! key it lists.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;

use super::*;
use crate::assets_pack::{pack_available, SoundPack, DEFAULT_PACK_NAME};

/// The workspace's `crates` folder.
fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("ff-core sits in the crates folder")
        .to_path_buf()
}

/// Every non-test Rust source file of the game.
fn game_sources() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = ["ff-core/src", "freight-fate/src"]
        .iter()
        .map(|dir| crates_dir().join(dir))
        .collect();
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                // The catalog names every key it lists; reading it back
                // would count a stale entry as a sound the game plays.
                if name != "tests" && name != "sound_catalog" {
                    stack.push(path);
                }
            } else if name.ends_with(".rs")
                && name != "tests.rs"
                && name != "sound_catalog.rs"
                && !name.ends_with("_tests.rs")
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// The lines of `text` before its test module, with line comments dropped.
fn shipped_lines(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let test_mod = Regex::new(r"^\s*(pub(\(crate\))?\s+)?mod\s").unwrap();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[cfg(test)]")
            && lines.get(i + 1).is_some_and(|n| test_mod.is_match(n))
        {
            break;
        }
        if trimmed.starts_with("//") {
            continue;
        }
        out.push((i + 1, *line));
    }
    out
}

/// Sound-key-shaped literals in the game's source, each with where it was
/// first seen, and the folders the source plays sounds from.
fn scan_source() -> (BTreeMap<String, String>, BTreeSet<String>) {
    let literal = Regex::new(r#""([a-z][a-z0-9_]*(?:/[a-z0-9_]+)+)""#).unwrap();
    let audio_call =
        Regex::new(r"play|loop|alert|has_asset|register_generated_sound|bank").unwrap();
    let sound_const = Regex::new(r"const\s+[A-Z0-9_]*_(KEY|BANK|SOUND)\s*:\s*&str").unwrap();
    let mut keys = BTreeMap::new();
    let mut folders = BTreeSet::new();
    for path in game_sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        let shown = path
            .strip_prefix(crates_dir())
            .unwrap_or(&path)
            .display()
            .to_string();
        for (number, line) in shipped_lines(&text) {
            for capture in literal.captures_iter(line) {
                let key = capture[1].to_string();
                if key.ends_with('_') {
                    continue;
                }
                if audio_call.is_match(line) || sound_const.is_match(line) {
                    folders.insert(top_folder(&key).to_string());
                }
                keys.entry(key)
                    .or_insert_with(|| format!("{shown}:{number}"));
            }
        }
    }
    (keys, folders)
}

fn top_folder(key: &str) -> &str {
    key.split_once('/').map_or(key, |(folder, _)| folder)
}

/// The committed sound pack, when this checkout has the real file.
fn shipped_pack() -> Option<SoundPack> {
    let path = crates_dir()
        .parent()?
        .join("assets")
        .join(DEFAULT_PACK_NAME);
    if !pack_available(&path) {
        return None;
    }
    SoundPack::open(&path).ok()
}

/// Pack names without their extension: "vehicle/road.ogg" is "vehicle/road".
fn pack_keys(pack: &SoundPack) -> Vec<String> {
    pack.names()
        .into_iter()
        .filter(|name| name.contains('/'))
        .map(|name| match name.rsplit_once('.') {
            Some((stem, _)) => stem.to_string(),
            None => name,
        })
        .collect()
}

#[test]
fn every_sound_the_game_plays_is_taught_or_left_out_on_the_record() {
    let (keys, mut folders) = scan_source();
    if let Some(pack) = shipped_pack() {
        for key in pack_keys(&pack) {
            folders.insert(top_folder(&key).to_string());
        }
    }
    let taught = catalog_keys();
    let missing: Vec<String> = keys
        .iter()
        .filter(|(key, _)| folders.contains(top_folder(key)))
        .filter(|(key, _)| {
            !taught.contains(key.as_str()) && !is_excluded(key) && !is_awaiting_recording(key)
        })
        .map(|(key, at)| format!("{key} ({at})"))
        .collect();
    assert!(
        missing.is_empty(),
        "the game plays sounds that Learn game sounds neither teaches nor \
         leaves out on the record. Add an entry to CATALOG, or a reason to \
         SELF_EXPLANATORY: {missing:#?}"
    );
}

#[test]
fn the_scan_finds_the_folders_and_keys_it_is_meant_to() {
    // Guards the scanner itself: if the source moved and the scan went
    // blind, the coverage test above would pass on nothing.
    let (keys, folders) = scan_source();
    for folder in ["vehicle", "events", "assist", "cab", "engine_stereo"] {
        assert!(folders.contains(folder), "no sound folder {folder} found");
    }
    for key in [
        "vehicle/brake_clunk",
        "assist/blind_spot_chirp",
        "cab/frost_cue",
        "livestock/settled_loop",
    ] {
        assert!(keys.contains_key(key), "{key} not found in the source");
    }
    assert!(
        !keys.contains_key("engine/jake_"),
        "a key prefix was read as a key"
    );
}

#[test]
fn a_cue_awaiting_its_recording_is_taught_once_the_recording_ships() {
    let Some(pack) = shipped_pack() else {
        return;
    };
    let arrived: Vec<String> = pack_keys(&pack)
        .into_iter()
        .filter(|key| is_awaiting_recording(key))
        .collect();
    assert!(
        arrived.is_empty(),
        "these recordings are in the sound pack now: teach them in CATALOG \
         and take them off AWAITING_RECORDINGS: {arrived:?}"
    );
}

#[test]
fn nothing_awaiting_a_recording_is_also_taught_or_left_out() {
    for (key, reason) in AWAITING_RECORDINGS {
        assert!(!reason.trim().is_empty(), "{key} has no description");
    }
    let both: Vec<&str> = catalog_keys()
        .into_iter()
        .filter(|key| is_awaiting_recording(key))
        .collect();
    assert!(both.is_empty(), "taught and awaiting a recording: {both:?}");
    for (key, _) in SELF_EXPLANATORY {
        assert!(
            !is_awaiting_recording(key),
            "{key} is both left out and awaiting a recording"
        );
    }
}

#[test]
fn a_folder_glob_reaches_nested_folders() {
    let nested = [("engine_stereo/ladder/*", "It is the running engine.")];
    assert!(listed(&nested, "engine_stereo/ladder/c1100"));
    assert!(!listed(&nested, "engine_stereo/mid"));
    assert!(is_awaiting_recording("livestock/settled_loop"));
}
