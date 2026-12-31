//! Runtime documents and sound resources shared by the release targets.

use super::{is_snapshot_label, packs, util, Result, LOOSE_SOUND_TREE, SOURCE_ASSETS};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Copy player-facing release documents into the packaged runtime.
pub(super) fn stage_release_docs(root: &Path) -> Result<()> {
    let repo = util::repo_root();
    let changelog = repo.join("CHANGELOG.md");
    if !changelog.exists() {
        return Err(format!("Changelog was not found: {}", changelog.display()));
    }
    let desktop_changelog =
        crate::release_notes::strip_mobile_sections(&util::read_text(&changelog)?);
    util::write_text(&root.join("CHANGELOG.md"), &desktop_changelog)?;
    let license = repo.join("LICENSE");
    if !license.exists() {
        return Err(format!("License was not found: {}", license.display()));
    }
    // PolyForm's Notices term expects the terms to travel with every copy.
    util::copy_file(&license, &root.join("LICENSE.txt"))?;
    let manual = repo.join("docs").join("user-manual.md");
    if !manual.exists() {
        return Err(format!("User manual was not found: {}", manual.display()));
    }
    util::copy_file(&manual, &root.join("USER_MANUAL.md"))?;
    // Also ship a browser-friendly, accessible HTML rendering of the manual.
    let html = crate::manual_html::markdown_to_html(
        &util::read_text(&manual)?,
        "Freight Fate Player Manual",
    );
    util::write_text(&root.join("USER_MANUAL.html"), &html)
    // The translator's kit is its own release asset (`translation-kit`),
    // not part of the game: a player never reads it.
}

/// The packs copied from `assets/` into a build beside `sounds.pak`. No
/// radio station pack is one of them, Channel 3000's included: the game
/// downloads those.
pub(super) const STAGED_PACKS: [&str; 1] = ["music.pak"];

/// Stage the approved packs and keep the credits readable.
pub(super) fn stage_sound_pack(root: &Path, label: &str, lister: &Path) -> Result<()> {
    let assets = util::repo_root().join(SOURCE_ASSETS);
    let package = root.join("freight_fate");
    stage_effects(&util::repo_root(), &package, label, lister)?;
    for pack in STAGED_PACKS {
        util::copy_file(&assets.join(pack), &package.join(pack))?;
    }
    let credits = assets.join("sounds").join("CREDITS.md");
    if !credits.exists() {
        return Err(format!(
            "Sound credits were not found: {}",
            credits.display()
        ));
    }
    util::copy_file(&credits, &root.join("SOUND_CREDITS.md"))
}

/// The COMMITTED loose sound tree, relative to the checkout. Committed means
/// asked of git, not read off the disk: globbing the working tree once
/// shipped 254 MB of loose source audio a developer had sitting there.
fn rust_loose_sound_files(package_dir: &Path) -> Result<Vec<PathBuf>> {
    let tree = package_dir.join(LOOSE_SOUND_TREE);
    if !tree.is_dir() {
        return Err(format!(
            "Committed sound tree was not found: {}",
            tree.display()
        ));
    }
    let listed = util::output(
        Command::new("git")
            .args(["ls-files", "-z", "--", "."])
            .current_dir(&tree),
    )?;
    let mut tracked: Vec<PathBuf> = listed
        .split('\0')
        .filter(|n| !n.is_empty())
        .map(|n| tree.join(n))
        .collect();
    if tracked.is_empty() {
        return Err(format!(
            "git lists no committed files under {}",
            tree.display()
        ));
    }
    util::sort_paths(&mut tracked);
    Ok(tracked
        .into_iter()
        .filter(|p| p.is_file() && !p.components().any(|c| c.as_os_str() == "__pycache__"))
        .filter_map(|p| p.strip_prefix(package_dir).ok().map(Path::to_path_buf))
        .collect())
}

pub(super) fn stage_mobile_effects(repo: &Path, package: &Path, label: &str) -> Result<()> {
    // With the world feature the host reads packs directly. Lightweight
    // builds use the same native listing tool as the desktop verifier.
    let lister = super::release_tool(&super::cargo_profile_dir(None), super::PACK_NAMES_BIN);
    stage_effects(repo, package, label, &lister)
}

/// Snapshots ship the reviewed mix unchanged, without loose copies of packed
/// audio. Stable releases retain their separate licensed recording overlay.
pub(super) fn stage_effects(repo: &Path, package: &Path, label: &str, lister: &Path) -> Result<()> {
    // One verified input for desktop, Hearken snapshot staging, Android and iOS.
    packs::ensure_effects_pack(&repo.join(SOURCE_ASSETS))?;
    stage_from_files(repo, package, label, lister, rust_loose_sound_files(repo)?)
}

fn stage_from_files(
    repo: &Path,
    package: &Path,
    label: &str,
    lister: &Path,
    mut loose: Vec<PathBuf>,
) -> Result<()> {
    let assets = repo.join(SOURCE_ASSETS);
    let pack = package.join("sounds.pak");
    if is_snapshot_label(label) {
        let source = assets.join("sounds.pak");
        packs::require_real_pack(&source)?;
        util::copy_file(&source, &pack)?;
        let names = packs::pack_names(lister, &pack)?;
        #[cfg(feature = "world")]
        packs::verify_staged_engine_pack(&pack)?;
        let packed: HashSet<_> = names.into_iter().collect();
        loose.retain(|path| !packed_audio(path, &packed));
    } else {
        packs::stage_effects_pack(&assets, &pack)?;
    }
    for relative in loose {
        util::copy_file(&repo.join(&relative), &package.join(&relative))?;
    }
    Ok(())
}

fn packed_audio(relative: &Path, packed: &HashSet<String>) -> bool {
    let Ok(name) = relative.strip_prefix(LOOSE_SOUND_TREE) else {
        return false;
    };
    matches!(
        super::ext_lower(name).as_str(),
        "ogg" | "wav" | "opus" | "flac" | "mp3"
    ) && packed.contains(&name.to_string_lossy().replace('\\', "/"))
}

/// Prepare the local inputs for Hearken's release hook. No network,
/// executable build, signing or archiving happens in this step.
#[cfg(feature = "world")]
pub fn prepare_hearken_snapshot(args: &[String]) -> Result<i32> {
    let [label] = args else {
        return Err("usage: prepare-hearken-snapshot <snapshot label>".into());
    };
    let alpha = label
        .strip_prefix("alpha-")
        .is_some_and(|stamp| stamp.len() == 14 && stamp.bytes().all(|c| c.is_ascii_digit()));
    let beta = label.starts_with("2.0-tester-") && is_snapshot_label(label);
    if !alpha && !beta {
        return Err("expected alpha-YYYYMMDDhhmmss or 2.0-tester-YYYYMMDD".into());
    }
    let repo = util::repo_root();
    check_local_music(&repo.join(SOURCE_ASSETS))?;
    let parent = repo.join("target/hearken-inputs");
    std::fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let stage = parent.join(label);
    // Never merge with another test build's data or private assets.
    std::fs::create_dir(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    let data = stage.join("freight_fate/data");
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    let lister = Path::new(""); // world builds inspect the pack directly
    stage_sound_pack(&stage, label, lister)?;
    packs::verify_sound_packs(&stage, lister)?;
    super::refuse_shipped_station_packs(&stage)?;
    stage_release_docs(&stage)?;
    super::stamp_build_info(&stage, label)?;
    ff_core::data::baked::bake(&repo.join("data"), &data.join(super::RUST_BAKED_FILE))
        .map_err(|err| err.to_string())?;
    for file in super::RUST_DATA_FILES {
        util::copy_file(&repo.join("data").join(file), &data.join(file))?;
    }
    super::verify_no_shipped_secrets(&stage)?;
    println!("Prepared {}", stage.display());
    Ok(0)
}

/// Local snapshot packaging never downloads or replaces a builder's music.
#[cfg(feature = "world")]
fn check_local_music(folder: &Path) -> Result<()> {
    let file = folder.join("music.pak");
    if !file.is_file() || util::file_sha256(&file)? != packs::DEFAULT_MUSIC_SHA256 {
        return Err(format!(
            "Expected the pinned local music pack at {}",
            file.display()
        ));
    }
    Ok(())
}

/// Run the same payload checks as the regular builder on the extracted
/// Windows ZIP. Inspection is read-only and does not execute the game.
#[cfg(feature = "world")]
pub fn verify_hearken_snapshot(args: &[String]) -> Result<i32> {
    let [dir] = args else {
        return Err("usage: verify-hearken-snapshot <extracted Windows snapshot folder>".into());
    };
    let root = Path::new(dir);
    super::verify_rust_payload(root, "win32", Path::new(""))?;
    let info = util::read_text(&root.join("build_info.json"))?;
    let info: serde_json::Value = serde_json::from_str(&info).map_err(|e| e.to_string())?;
    let tag = info["tag"].as_str().unwrap_or_default();
    if !is_snapshot_label(tag) || info["channel"] != super::updates::channel_of(tag) {
        return Err("Expected a snapshot with a matching channel".into());
    }
    let package = root.join("freight_fate");
    check_local_music(&package)?;
    let source = util::repo_root().join(SOURCE_ASSETS).join("sounds.pak");
    let staged = package.join("sounds.pak");
    if util::file_sha256(&staged)? != util::file_sha256(&source)? {
        return Err("Packaged sounds differ from the reviewed soundscape".into());
    }
    let names = packs::pack_names(Path::new(""), &staged)?;
    let packed = names.into_iter().collect();
    for path in util::walk_all(&package.join(LOOSE_SOUND_TREE)) {
        if let Ok(relative) = path.strip_prefix(&package) {
            if packed_audio(relative, &packed) {
                return Err(format!(
                    "Duplicate sound in snapshot: {}",
                    relative.display()
                ));
            }
        }
    }
    println!("Verified the Windows snapshot, reviewed soundscape and local music.");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "world")]
    #[test]
    fn snapshots_keep_the_reviewed_pack_and_only_the_needed_loose_files() {
        use std::fs;
        let work = tempfile::tempdir().unwrap();
        let assets = work.path().join(SOURCE_ASSETS);
        let source = assets.join("sounds");
        fs::create_dir_all(source.join("cab")).unwrap();
        crate::pack_sounds::write_test_stereo_ladder(&source);
        fs::write(source.join("cab/diesel.ogg"), b"new take").unwrap();
        fs::write(source.join("CREDITS.md"), b"credits").unwrap();
        let reviewed = assets.join("sounds.pak");
        ff_core::assets_pack::write_pack(&source, &reviewed, None, None).unwrap();
        fs::write(source.join("cab/loose.wav"), b"loose cue").unwrap();
        // These old builder files must not get into either snapshot.
        fs::write(source.join("cab/diesel.wav"), b"earlier master").unwrap();
        fs::write(source.join("retired.ogg"), b"retired").unwrap();
        let inputs = ["cab/diesel.ogg", "cab/loose.wav", "CREDITS.md"]
            .map(|name| Path::new(LOOSE_SOUND_TREE).join(name));
        for label in ["alpha-20261226000000", "2.0-tester-20261229"] {
            let out = work.path().join(label);
            stage_from_files(work.path(), &out, label, Path::new(""), inputs.to_vec()).unwrap();
            assert_eq!(
                fs::read(out.join("sounds.pak")).unwrap(),
                fs::read(&reviewed).unwrap()
            );
            assert!(!out.join(&inputs[0]).exists());
            assert_eq!(fs::read(out.join(&inputs[1])).unwrap(), b"loose cue");
            assert_eq!(fs::read(out.join(&inputs[2])).unwrap(), b"credits");
            assert!(!out.join(LOOSE_SOUND_TREE).join("retired.ogg").exists());
        }
    }

    #[cfg(feature = "world")]
    #[test]
    fn alpha_refuses_stale_or_missing_local_music_without_replacing_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("music.pak");
        assert!(check_local_music(dir.path()).is_err());
        assert!(!path.exists());
        std::fs::write(&path, b"older music").unwrap();
        assert!(check_local_music(dir.path()).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"older music");
    }

    #[test]
    fn snapshots_only_omit_packaged_audio_with_the_same_full_name() {
        let names = HashSet::from([
            "cab/rain.ogg".to_owned(),
            "CREDITS.md".to_owned(),
            "cab/map.json".to_owned(),
        ]);
        let included = |path: &str| !packed_audio(&Path::new(LOOSE_SOUND_TREE).join(path), &names);
        assert!(!included("cab/rain.ogg"));
        for keep in [
            "CREDITS.md",
            "cab/map.json",
            "cab/rain.wav",
            "yard/rain.ogg",
            "cab/loose.ogg",
        ] {
            assert!(included(keep), "{keep}");
        }
    }
}
