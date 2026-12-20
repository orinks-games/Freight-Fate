//! Every host break, station ID and ad in the shipped content tables runs as
//! long as its clip: an ad's in `music.pak`, a station's break or ID in its
//! station pack.
//!
//! The playback loop times each break item from the table
//! (`content_duration_s`), not from the file, so a table number longer than
//! the clip is dead air before the next song and a shorter one cuts the clip
//! off. The rap station's songs and IDs are held to their own pack the
//! same way, since its rotation times each song from the manifest. The packs
//! are not in git (`cargo tools build-release` downloads `music.pak`,
//! `cargo tools fetch-radio-packs` the station packs), so each pack that is
//! absent is skipped, saying so.

use std::collections::HashMap;
use std::path::PathBuf;

use ff_core::assets_pack::{pack_available, StreamedPack, DEFAULT_MUSIC_PACK_NAME};
use ff_core::music::STATION_HOST_SEGMENTS;
use ff_core::radio_content::ContentTables;
use ff_core::radio_packs::{pack_for_key, RadioPack};
use ff_core::radio_rap::{CLIP_KEY_PREFIX, MANIFEST, RAP_PACK_NAME};

/// How far a table number may sit from the clip, in seconds.
const TOLERANCE_S: f64 = 0.25;

/// The pack named `file` in the checkout's `assets/`, or `None` (said once)
/// when it is not there.
fn assets_pack(file: &str) -> Option<StreamedPack> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(file);
    if !pack_available(&path) {
        eprintln!(
            "SKIPPING {}: not present (cargo tools build-release downloads music.pak, \
             cargo tools fetch-radio-packs the station packs)",
            path.display()
        );
        return None;
    }
    Some(StreamedPack::open(&path).unwrap_or_else(|e| panic!("{file} opens: {e}")))
}

fn read_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn read_i64(b: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Length of an Ogg Opus or Ogg Vorbis file in seconds, without decoding:
/// the last page's granule position, less Opus's pre-skip, over the sample
/// rate (always 48 kHz for Opus; Vorbis states its own).
fn ogg_length_s(bytes: &[u8]) -> Option<f64> {
    let last_page = bytes.windows(4).rposition(|w| w == b"OggS")?;
    let granule = read_i64(bytes, last_page + 6)?;
    if let Some(head) = find(bytes, b"OpusHead") {
        let pre_skip = read_u16(bytes, head + 10)?;
        return Some((granule - i64::from(pre_skip)) as f64 / 48_000.0);
    }
    let vorbis = find(bytes, b"\x01vorbis")?;
    let rate = read_u32(bytes, vorbis + 12)?;
    (rate > 0).then(|| granule as f64 / f64::from(rate))
}

#[test]
fn test_every_break_item_lasts_as_long_as_its_clip() {
    let tables = ContentTables::shipped();
    let mut rows: Vec<(&str, f64)> = Vec::new();
    // The Sticky's host breaks and IDs are held to its manifest: see the
    // test below.
    for (_, pool) in STATION_HOST_SEGMENTS.iter() {
        rows.extend(
            pool.iter()
                .filter(|t| !t.key.starts_with(CLIP_KEY_PREFIX))
                .map(|t| (t.key.as_str(), t.duration_s)),
        );
    }
    for (_, pool) in &tables.station_ids {
        rows.extend(
            pool.iter()
                .filter(|t| !t.key.starts_with(CLIP_KEY_PREFIX))
                .map(|t| (t.key.as_str(), t.duration_s)),
        );
    }
    rows.extend(
        tables
            .ad_spots
            .iter()
            .map(|t| (t.key.as_str(), t.duration_s)),
    );
    assert!(rows.len() > 100, "the tables are not empty: {}", rows.len());

    // Each pack opened once, on its first row; an absent one skips its rows.
    let mut packs: HashMap<Option<RadioPack>, Option<(StreamedPack, Vec<String>)>> = HashMap::new();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (key, table_s) in rows {
        let home = pack_for_key(key);
        let file = home.map_or(DEFAULT_MUSIC_PACK_NAME, RadioPack::file);
        let Some((pack, names)) = packs
            .entry(home)
            .or_insert_with(|| {
                assets_pack(file).map(|p| {
                    let names = p.names();
                    (p, names)
                })
            })
            .as_ref()
        else {
            continue;
        };
        let prefix = format!("music/{key}.");
        let Some(name) = names.iter().find(|n| n.starts_with(&prefix)) else {
            wrong.push(format!("{key}: no clip in {file}"));
            continue;
        };
        let bytes = pack.read(name).expect("a listed entry reads");
        let Some(file_s) = ogg_length_s(&bytes) else {
            wrong.push(format!("{name}: not an Ogg Opus or Vorbis file"));
            continue;
        };
        checked += 1;
        if (file_s - table_s).abs() > TOLERANCE_S {
            wrong.push(format!(
                "{key}: the table says {table_s:.1} s, the clip is {file_s:.2} s"
            ));
        }
    }
    eprintln!("checked {checked} clips");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn rap_pack() -> Option<StreamedPack> {
    assets_pack(RAP_PACK_NAME)
}
#[test]
fn test_every_rap_clip_lasts_as_long_as_the_manifest_says() {
    let Some(pack) = rap_pack() else {
        return;
    };
    let mut wrong = Vec::new();
    for clip in &MANIFEST.clips {
        let Some(bytes) = pack.read(&clip.pack_entry()) else {
            wrong.push(format!("{}: no clip in radio-rap.pak", clip.key));
            continue;
        };
        let Some(file_s) = ogg_length_s(&bytes) else {
            wrong.push(format!("{}: not an Ogg Opus file", clip.key));
            continue;
        };
        if (file_s - clip.seconds).abs() > TOLERANCE_S {
            wrong.push(format!(
                "{}: the manifest says {:.1} s, the clip is {file_s:.2} s",
                clip.key, clip.seconds
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
