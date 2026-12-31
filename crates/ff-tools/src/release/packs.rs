//! The sound, music and Channel 3000 packs: refusing a Git LFS pointer,
//! fetching the pinned public packs, and proving a staged pack carries what
//! the game reads.

use std::path::{Path, PathBuf};

use crate::http;
use crate::util::{self, Result};

/// The reviewed soundscape travels with the installed game. Only builders
/// and source checkouts fetch it. Keep older names live for earlier builds.
const SOUNDS_URL: &str = "https://crisp-crystal-9a9y.here.now/sounds-484d26e2.pak";
const SOUNDS_SHA256: &str = "484d26e2fddcf4d803ee7a06b1df3d18e3936a564230118c9e883d64b43e6923";

/// The music pack. Each rebuild is published under a new name beside the
/// old one (`music-<first 8 hex of its SHA-256>.pak`), so a branch still
/// pinned to an older pack keeps building; a rebuild moves both lines. The
/// 2.0 pack holds only what plays with no station pack: the menus' music,
/// the sleeper berth, the ads and the station songs the menus borrow. It
/// was cut from the 2.0 music pack with every station inside
/// (`music-9782a9ba.pak`) by `cargo tools split-music-pack`, which writes the
/// station packs beside it (`assets/radio-packs/README.md`). The SHA-256 is
/// what gates the download.
const DEFAULT_MUSIC_URL: &str = "https://crisp-crystal-9a9y.here.now/music-cb6ed704.pak";
pub(super) const DEFAULT_MUSIC_SHA256: &str =
    "cb6ed704fc1cca3a51d9e0bc2cd36105fbc8828e299bb7dbcec15ed2b5b3784d";
/// The rap station's pack. The game downloads it into the player's data
/// folder, so it is never in the release archive; it is one of
/// [`super::station_packs::STATION_PACKS`]. A mirror of the pin in
/// `ff_core::radio_rap` (the game's own copy), held equal by a test.
pub(crate) const DEFAULT_RADIO_RAP_URL: &str =
    "https://crisp-crystal-9a9y.here.now/radio-rap-4e54e204.pak";
pub(crate) const DEFAULT_RADIO_RAP_SHA256: &str =
    "4e54e204a5d11b6545f6fa20c7e2f9ef61a395fc5ad6b7f80bd58e105e9e7fe7";
/// Git LFS writes this text in place of a pack that was never fetched.
const LFS_POINTER_PREFIX: &[u8] = b"version https://git-lfs";

fn assets() -> PathBuf {
    util::repo_root().join(super::SOURCE_ASSETS)
}

/// True when `path` is a Git LFS pointer rather than the real file.
pub fn is_lfs_pointer(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if meta.len() > 1024 {
        return false;
    }
    std::fs::read(path).is_ok_and(|b| b.starts_with(LFS_POINTER_PREFIX))
}

/// Refuse to stage a pack that is only a Git LFS pointer.
pub fn require_real_pack(path: &Path) -> Result<()> {
    if !path.exists() {
        return Err(format!("Sound pack was not found: {}", path.display()));
    }
    if is_lfs_pointer(path) {
        return Err(format!(
            "{} is a Git LFS pointer, not the pack itself; run `git lfs pull` in this \
             checkout before building",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(())
}

/// `<prefix>_URL` and `<prefix>_SHA256` from the environment, else the pins.
fn pinned_config(prefix: &str, url: &str, sha256: &str) -> Result<(String, String)> {
    let url = std::env::var(format!("{prefix}_URL")).unwrap_or_else(|_| url.to_string());
    let sha = std::env::var(format!("{prefix}_SHA256"))
        .unwrap_or_else(|_| sha256.to_string())
        .to_lowercase();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "{prefix}_SHA256 must be a 64-character hexadecimal digest"
        ));
    }
    Ok((url, sha))
}

/// Download `url` to `path` unless a copy with the pinned digest is there.
/// The download lands in a temporary file beside `path` and replaces it only
/// once its digest matches, so a failed or tampered download never costs the
/// copy already there.
pub(crate) fn ensure_pinned_pack(
    path: &Path,
    url: &str,
    expected: &str,
    label: &str,
) -> Result<()> {
    if path.is_file() && !is_lfs_pointer(path) && util::file_sha256(path)? == expected {
        return Ok(());
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // A dropped connection or a host's bad minute should not fail a whole
    // release build, so the download gets a few tries before it gives up.
    let mut attempt = 1;
    loop {
        match download_pinned_pack(parent, &name, path, url, expected, label) {
            Ok(()) => return Ok(()),
            Err(err) if attempt < PACK_DOWNLOAD_ATTEMPTS => {
                eprintln!(
                    "{err} Trying again in {} seconds (attempt {attempt} of {PACK_DOWNLOAD_ATTEMPTS}).",
                    PACK_RETRY_PAUSE.as_secs()
                );
                std::thread::sleep(PACK_RETRY_PAUSE);
                attempt += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

const PACK_DOWNLOAD_ATTEMPTS: u32 = 3;
const PACK_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_secs(15);

/// One try at [`ensure_pinned_pack`]'s download.
fn download_pinned_pack(
    parent: &Path,
    name: &str,
    path: &Path,
    url: &str,
    expected: &str,
    label: &str,
) -> Result<()> {
    let mut temp = tempfile::Builder::new()
        .prefix(&format!("{name}."))
        .suffix(".download")
        .tempfile_in(parent)
        .map_err(|e| e.to_string())?;
    let agent = http::agent(None);
    let status = http::download(
        &agent,
        url,
        &[("User-Agent", "Freight-Fate-release-builder/1.9")],
        temp.as_file_mut(),
    )
    .map_err(|detail| {
        format!("{label} download failed: {detail}. Check your connection and retry the build.")
    })?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "{label} download failed with HTTP status {status}. Check your connection and \
             retry the build."
        ));
    }
    let actual = util::file_sha256(temp.path())?;
    if actual != expected {
        return Err(format!(
            "Downloaded {name} failed SHA-256 verification: expected {expected}, got {actual}"
        ));
    }
    temp.persist(path).map_err(|e| e.to_string())?;
    println!("Downloaded and verified {name} ({actual}).");
    Ok(())
}

pub(crate) fn ensure_effects_pack(assets: &Path) -> Result<()> {
    ensure_pinned_pack(
        &assets.join("sounds.pak"),
        SOUNDS_URL,
        SOUNDS_SHA256,
        "Sound effects",
    )
}

pub(crate) fn fetch_effects(args: &[String]) -> Result<i32> {
    if !args.is_empty() {
        return Err("usage: fetch-sounds-pack".into());
    }
    ensure_effects_pack(&assets())?;
    println!("Verified sounds.pak ({SOUNDS_SHA256}).");
    Ok(0)
}

pub(crate) fn fetch_music(args: &[String]) -> Result<i32> {
    if !args.is_empty() {
        return Err("usage: fetch-music-pack".into());
    }
    ensure_music_pack(None)?;
    println!("Verified music.pak ({DEFAULT_MUSIC_SHA256}).");
    Ok(0)
}

/// Download and verify the public music pack when it is not already present.
pub fn ensure_music_pack(path: Option<&Path>) -> Result<()> {
    let (url, sha) = pinned_config(
        "FREIGHT_FATE_MUSIC",
        DEFAULT_MUSIC_URL,
        DEFAULT_MUSIC_SHA256,
    )?;
    let path = path.map_or_else(|| assets().join("music.pak"), Path::to_path_buf);
    ensure_pinned_pack(&path, &url, &sha, "Music-pack")
}

/// The names a pack holds. A light build of the tooling (no `world`
/// feature) asks `lister`, the `ff-pack-names` program the release build
/// compiled beside the game; a `world` build reads the pack itself.
#[cfg(feature = "world")]
pub(crate) fn pack_names(_lister: &Path, path: &Path) -> Result<Vec<String>> {
    ff_core::assets_pack::SoundPack::open(path)
        .map(|p| p.names())
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(not(feature = "world"))]
pub(crate) fn pack_names(lister: &Path, path: &Path) -> Result<Vec<String>> {
    let text = util::output(std::process::Command::new(lister).arg(path))?;
    Ok(text.lines().map(str::to_string).collect())
}

/// Every `music/` clip key the game reads and its home (`music`, or a
/// station pack's slug), from the pack lister the release build compiled.
#[cfg(not(feature = "world"))]
fn music_homes(lister: &Path) -> Result<Vec<(String, String)>> {
    let text = util::output(std::process::Command::new(lister).arg("--music-homes"))?;
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(key, home)| (key.to_string(), home.to_string()))
        .collect())
}

#[cfg(feature = "world")]
fn music_homes(_lister: &Path) -> Result<Vec<(String, String)>> {
    use ff_core::radio_packs::{music_keys, pack_for_key, RadioPack};
    Ok(music_keys()
        .into_iter()
        .map(|key| {
            let home = pack_for_key(&key).map_or("music", RadioPack::slug);
            (key, home.to_string())
        })
        .collect())
}

/// The staged `music.pak` must carry every clip kept in the game and none
/// that moved to a station pack, which would ship it twice.
fn check_music_pack_names(names: &[String], homes: &[(String, String)]) -> Result<()> {
    if homes.is_empty() {
        return Err("The pack lister named no music clips; it is older than this build".into());
    }
    let stems: std::collections::HashSet<&str> = names
        .iter()
        .filter_map(|n| n.strip_prefix("music/"))
        .map(|n| n.rsplit_once('.').map_or(n, |(stem, _)| stem))
        .collect();
    let missing: Vec<&str> = homes
        .iter()
        .filter(|(key, home)| home == "music" && !stems.contains(key.as_str()))
        .map(|(key, _)| key.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "Packaged music pack is missing {} clip(s) the game keeps in it: {}",
            missing.len(),
            missing
                .iter()
                .take(5)
                .copied()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let moved: Vec<String> = homes
        .iter()
        .filter(|(key, home)| home != "music" && stems.contains(key.as_str()))
        .map(|(key, home)| format!("{key} ({home})"))
        .collect();
    if !moved.is_empty() {
        return Err(format!(
            "Packaged music pack still carries {} station pack clip(s), so they would ship \
             twice; stage the music pack the pin names: {}",
            moved.len(),
            moved.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(())
}

#[cfg(not(feature = "world"))]
/// The calibrated stereo cab engine startup, shutdown, and running loops
/// required in every licensed release `sounds.pak`.
pub const REQUIRED_LICENSED_ENGINE_ENTRIES: &[&str] = &[
    "engine_stereo/start.wav",
    "engine_stereo/shutdown.wav",
    "engine_stereo/ladder/bands.json",
    "engine_stereo/ladder/idle.wav",
];

#[cfg(not(feature = "world"))]
const LEGACY_STEREO_ENGINE_BAND_ENTRIES: &[&str] = &[
    "engine_stereo/idle.wav",
    "engine_stereo/low.wav",
    "engine_stereo/mid.wav",
    "engine_stereo/midhigh.wav",
    "engine_stereo/high.wav",
];

#[cfg(not(feature = "world"))]
/// Return any required licensed stereo cab engine entries missing from `names`.
/// Accepts either the stepped ladder (`engine_stereo/ladder/bands.json` +
/// `idle.wav`) or the legacy five-band ring alongside `start.wav` and
/// `shutdown.wav`.
pub fn missing_licensed_engine_entries(names: &[String]) -> Vec<&'static str> {
    let has = |req: &str| names.iter().any(|n| n == req);
    let has_legacy_ring = LEGACY_STEREO_ENGINE_BAND_ENTRIES.iter().all(|req| has(req));
    REQUIRED_LICENSED_ENGINE_ENTRIES
        .iter()
        .copied()
        .filter(|req| !(has(req) || (has_legacy_ring && req.starts_with("engine_stereo/ladder/"))))
        .collect()
}

/// Stage the runtime `sounds.pak` by overlaying the private licensed sound tree
/// (`FREIGHT_FATE_LICENSED_SOUNDS` or `<assets>/sounds-licensed`) onto the base
/// cached `assets/sounds.pak` when present, leaving the input intact.
#[cfg(feature = "world")]
pub fn stage_effects_pack(assets_dir: &Path, out: &Path) -> Result<()> {
    crate::pack_sounds::stage_effects_pack(assets_dir, out, None)?;
    verify_staged_engine_pack(out)
}

#[cfg(not(feature = "world"))]
pub fn stage_effects_pack(assets_dir: &Path, out: &Path) -> Result<()> {
    util::copy_file(&assets_dir.join("sounds.pak"), out)?;
    verify_staged_engine_pack(out)
}

fn allow_unlicensed_release() -> bool {
    std::env::var("FREIGHT_FATE_ALLOW_UNLICENSED_RELEASE").is_ok_and(|value| value.trim() == "1")
}

#[cfg(feature = "world")]
pub(super) fn verify_staged_engine_pack(path: &Path) -> Result<()> {
    if allow_unlicensed_release() {
        return Ok(());
    }
    crate::pack_sounds::verify_licensed_engine_in_pack(path)
}

#[cfg(not(feature = "world"))]
fn verify_staged_engine_pack(_path: &Path) -> Result<()> {
    if allow_unlicensed_release() {
        Ok(())
    } else {
        Err(
            "this build of ff-tools has no `world` feature, so it cannot verify the licensed \
             stereo engine in the staged sound pack"
                .into(),
        )
    }
}

/// Open the staged packs and prove they carry what the game reads.
pub fn verify_sound_packs(build: &Path, lister: &Path) -> Result<()> {
    let root = if build.extension().is_some_and(|e| e == "app") {
        build.join("Contents").join("Resources")
    } else {
        build.to_path_buf()
    };
    let package = root.join("freight_fate");
    let names = pack_names(lister, &package.join("sounds.pak"))?;
    if !names
        .iter()
        .any(|n| n.ends_with(".ogg") || n.ends_with(".wav"))
    {
        return Err("Packaged sound pack contains no audio files".into());
    }
    if !names.iter().any(|n| n == "engine_classic/idle.ogg") {
        return Err(
            "Packaged sound pack predates the classic engine voice, so the Settings \
             engine-voice option would fall back silently; rebuild the committed pack with \
             `cargo tools pack-sounds` on a builder machine and commit it"
                .into(),
        );
    }
    if !allow_unlicensed_release() {
        #[cfg(feature = "world")]
        crate::pack_sounds::verify_licensed_engine_in_pack(&package.join("sounds.pak"))?;
        #[cfg(not(feature = "world"))]
        {
            let missing = missing_licensed_engine_entries(&names);
            if !missing.is_empty() {
                return Err(format!(
                    "Packaged sound pack is missing licensed stereo cab engine cuts ({}), so \
                     the build would fall back silently to the 1.9 mono engine; provide \
                     assets/sounds-licensed (or FREIGHT_FATE_LICENSED_SOUNDS) when staging \
                     (or set FREIGHT_FATE_ALLOW_UNLICENSED_RELEASE=1 for an open test build)",
                    missing.join(", ")
                ));
            }
        }
    }
    let music = pack_names(lister, &package.join("music.pak"))?;
    if !music.iter().any(|n| n.starts_with("music/")) {
        return Err("Packaged music pack contains no music files".into());
    }
    check_music_pack_names(&music, &music_homes(lister)?)?;
    refuse_channel3000(&package, &names, &music)
}

/// Channel 3000 is a station pack the game downloads: a build carries
/// neither its pack nor any of its `c3k/` clips in another pack.
fn refuse_channel3000(package: &Path, sounds: &[String], music: &[String]) -> Result<()> {
    let file = package.join("channel3000.pak");
    if file.exists() {
        return Err(format!(
            "The build carries {}; Channel 3000 is a station pack download and must not ship",
            file.display()
        ));
    }
    for (pack, names) in [("sound", sounds), ("music", music)] {
        let stray = names.iter().filter(|n| n.starts_with("c3k/")).count();
        if stray > 0 {
            return Err(format!(
                "Packaged {pack} pack carries {stray} Channel 3000 clip(s); they belong in \
                 its station pack only"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "world")]
    #[test]
    fn the_rap_pin_is_the_games_own() {
        assert_eq!(DEFAULT_RADIO_RAP_URL, ff_core::radio_rap::PACK_URL);
        assert_eq!(DEFAULT_RADIO_RAP_SHA256, ff_core::radio_rap::PACK_SHA256);
    }

    #[test]
    fn the_staged_music_pack_holds_what_stays_and_nothing_that_moved() {
        let homes = vec![
            ("menu_theme".to_string(), "music".to_string()),
            ("radio_country_two_lane".to_string(), "country".to_string()),
        ];
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        check_music_pack_names(&names(&["music/menu_theme.opus"]), &homes).unwrap();
        assert!(
            check_music_pack_names(&names(&["music/other.opus"]), &homes)
                .unwrap_err()
                .contains("menu_theme")
        );
        assert!(check_music_pack_names(
            &names(&["music/menu_theme.opus", "music/radio_country_two_lane.opus"]),
            &homes
        )
        .unwrap_err()
        .contains("radio_country_two_lane (country)"));
        assert!(check_music_pack_names(&names(&["music/menu_theme.opus"]), &[]).is_err());
    }

    #[test]
    fn lfs_pointers_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let pointer = dir.path().join("sounds.pak");
        std::fs::write(
            &pointer,
            "version https://git-lfs.github.com/spec/v1\noid sha256:x\n",
        )
        .unwrap();
        assert!(is_lfs_pointer(&pointer));
        assert!(require_real_pack(&pointer)
            .unwrap_err()
            .contains("Git LFS pointer"));
        assert!(require_real_pack(&dir.path().join("missing.pak")).is_err());
    }

    #[test]
    fn a_matching_pack_is_not_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let pack = dir.path().join("x.pak");
        std::fs::write(&pack, b"abc").unwrap();
        let sha = util::file_sha256(&pack).unwrap();
        // An unroutable URL: reaching the network would fail the test.
        ensure_pinned_pack(&pack, "http://127.0.0.1:9/never", &sha, "Test").unwrap();
    }

    #[cfg(feature = "world")]
    #[test]
    fn staged_effects_pack_rejects_missing_licensed_engine() {
        let dir = tempfile::tempdir().unwrap();
        let sounds = dir.path().join("sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        std::fs::write(sounds.join("horn.ogg"), b"horn").unwrap();
        let pack = dir.path().join("sounds.pak");
        ff_core::assets_pack::write_pack(&sounds, &pack, None, None).unwrap();

        let err = verify_staged_engine_pack(&pack).unwrap_err();
        assert!(
            err.contains("engine_stereo/ladder/bands.json"),
            "expected missing stereo engine error, got: {err}"
        );
    }

    #[cfg(feature = "world")]
    #[test]
    fn verify_sound_packs_requires_licensed_stereo_engine() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("build");
        let pkg = build.join("freight_fate");
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("engine_classic")).unwrap();
        std::fs::create_dir_all(src.join("music")).unwrap();
        std::fs::create_dir_all(src.join("c3k")).unwrap();
        std::fs::write(src.join("engine_classic/idle.ogg"), b"idle").unwrap();
        for (key, home) in music_homes(Path::new("ff-pack-names")).unwrap() {
            if home == "music" {
                std::fs::write(src.join(format!("music/{key}.opus")), b"music").unwrap();
            }
        }
        std::fs::write(src.join("c3k/clip.ogg"), b"c3k").unwrap();

        ff_core::assets_pack::write_pack(
            &src,
            &pkg.join("sounds.pak"),
            None,
            Some(&|n| !n.starts_with("music/") && !n.starts_with("c3k/")),
        )
        .unwrap();
        ff_core::assets_pack::write_pack(
            &src,
            &pkg.join("music.pak"),
            None,
            Some(&|n| n.starts_with("music/")),
        )
        .unwrap();
        let err = verify_sound_packs(&build, Path::new("ff-pack-names")).unwrap_err();
        assert!(
            err.contains("engine_stereo/ladder/bands.json"),
            "expected missing stereo engine error, got: {err}"
        );

        let overlay = dir.path().join("overlay");
        crate::pack_sounds::write_test_stereo_ladder(&overlay);
        ff_core::assets_pack::write_pack_with_base(
            Some(&pkg.join("sounds.pak")),
            &src,
            &pkg.join("sounds.pak"),
            Some(&overlay),
            Some(&|n| !n.starts_with("music/") && !n.starts_with("c3k/")),
        )
        .unwrap();
        verify_sound_packs(&build, Path::new("ff-pack-names")).unwrap();

        // Channel 3000 is a download: its pack in the build is refused.
        let c3k = pkg.join("channel3000.pak");
        ff_core::assets_pack::write_pack(&src, &c3k, None, Some(&|n| n.starts_with("c3k/")))
            .unwrap();
        let err = verify_sound_packs(&build, Path::new("ff-pack-names")).unwrap_err();
        assert!(err.contains("must not ship"), "{err}");
        std::fs::remove_file(&c3k).unwrap();

        // And so is a c3k clip that strayed into the sounds pack.
        ff_core::assets_pack::write_pack_with_base(
            Some(&pkg.join("sounds.pak")),
            &src,
            &pkg.join("sounds.pak"),
            Some(&overlay),
            Some(&|n| !n.starts_with("music/")),
        )
        .unwrap();
        let err = verify_sound_packs(&build, Path::new("ff-pack-names")).unwrap_err();
        assert!(err.contains("Channel 3000 clip"), "{err}");
    }
}
