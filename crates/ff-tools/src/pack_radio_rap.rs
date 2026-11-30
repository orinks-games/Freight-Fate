//! `pack-radio-rap`: build `radio-rap.pak`, the rap station's optional pack,
//! from a folder of encoded clips and the committed manifest
//! (`assets/radio-rap/tracks.json`).
//!
//! The manifest is the list: the folder must hold exactly its clips, each
//! with the manifest's SHA-256, or nothing is written. The pack is the same
//! FFPK as the others (`ff_core::assets_pack::write_pack`), so the same clips
//! always give the same bytes. The command prints the size, the SHA-256 and
//! the name the pack is published under; publishing is done by hand.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ff_core::radio_rap::{parse_manifest, published_name, Manifest};

use crate::cli::{Args, Spec};
use crate::util::{self, Result};

/// What a build produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    pub published: String,
    pub clips: usize,
}

fn read_manifest(path: &Path) -> Result<Manifest> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse_manifest(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every file under `dir`, as pack-relative posix names.
fn files_under(dir: &Path) -> Result<BTreeSet<String>> {
    fn visit(root: &Path, dir: &Path, out: &mut BTreeSet<String>) -> Result<()> {
        let entries =
            std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                visit(root, &path, out)?;
            } else {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                out.insert(
                    rel.components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/"),
                );
            }
        }
        Ok(())
    }
    let mut out = BTreeSet::new();
    visit(dir, dir, &mut out)?;
    Ok(out)
}

/// Check `clips` against `manifest` and write the pack to `out`.
pub fn build(manifest: &Path, clips: &Path, out: &Path) -> Result<Built> {
    let manifest = read_manifest(manifest)?;
    if !clips.is_dir() {
        return Err(format!("{} is not a folder of clips", clips.display()));
    }
    let present = files_under(clips)?;
    let wanted: BTreeSet<String> = manifest.clips.iter().map(|c| c.pack_entry()).collect();
    let missing: Vec<&String> = wanted.difference(&present).collect();
    if !missing.is_empty() {
        return Err(format!(
            "{} clip(s) in the manifest are not in {}: {}",
            missing.len(),
            clips.display(),
            join(&missing)
        ));
    }
    let extra: Vec<&String> = present.difference(&wanted).collect();
    if !extra.is_empty() {
        return Err(format!(
            "{} file(s) in {} are not in the manifest: {}",
            extra.len(),
            clips.display(),
            join(&extra)
        ));
    }
    for clip in &manifest.clips {
        let actual = util::file_sha256(&clips.join(clip.pack_entry()))?;
        if actual != clip.sha256.to_ascii_lowercase() {
            return Err(format!(
                "{} does not match the manifest: SHA-256 {actual}, manifest {}",
                clip.pack_entry(),
                clip.sha256
            ));
        }
    }
    ff_core::assets_pack::write_pack(clips, out, None, None)
        .map_err(|e| format!("could not write {}: {e}", out.display()))?;
    let sha256 = util::file_sha256(out)?;
    Ok(Built {
        path: out.to_path_buf(),
        bytes: out.metadata().map_err(|e| e.to_string())?.len(),
        published: published_name(&sha256),
        sha256,
        clips: manifest.clips.len(),
    })
}

fn join(names: &[&String]) -> String {
    let shown: Vec<&str> = names.iter().take(10).map(|s| s.as_str()).collect();
    let more = names.len().saturating_sub(shown.len());
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

pub fn main(argv: &[String]) -> Result<i32> {
    let usage =
        "usage: pack-radio-rap <clips folder holding rap/*.opus> [--out FILE] [--manifest FILE]";
    let args = Args::parse(
        argv,
        &Spec {
            values: &["out", "manifest"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{usage}"))?;
    let [clips] = args.positionals.as_slice() else {
        return Err(usage.to_string());
    };
    let root = util::repo_root();
    let manifest = args
        .path("manifest")
        .unwrap_or_else(|| root.join("assets").join("radio-rap").join("tracks.json"));
    let out = args
        .path("out")
        .unwrap_or_else(|| root.join("build").join("radio-rap.pak"));
    let built = build(&manifest, Path::new(clips), &out)?;
    println!(
        "Packed {} clip(s) into {}\nSize: {} bytes\nSHA-256: {}\nPublish as: {}",
        built.clips,
        built.path.display(),
        built.bytes,
        built.sha256,
        built.published
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    /// A manifest of two clips and a folder holding exactly them.
    fn fixture(dir: &Path) -> (PathBuf, PathBuf) {
        let clips = dir.join("clips");
        std::fs::create_dir_all(clips.join("rap")).unwrap();
        let a = b"first song".to_vec();
        let b = b"second take".to_vec();
        std::fs::write(clips.join("rap/one.opus"), &a).unwrap();
        std::fs::write(clips.join("rap/one_f.opus"), &b).unwrap();
        let manifest = dir.join("tracks.json");
        std::fs::write(
            &manifest,
            format!(
                r#"{{"pack":"radio-rap.pak","station":"ff-rap-station","clips":[
                {{"key":"rap/one","kind":"song","title":"One","seconds":3.0,"bytes":{},"sha256":"{}"}},
                {{"key":"rap/one_f","kind":"song","title":"One","seconds":3.0,"bytes":{},"sha256":"{}"}}]}}"#,
                a.len(),
                sha(&a),
                b.len(),
                sha(&b)
            ),
        )
        .unwrap();
        (manifest, clips)
    }

    #[test]
    fn the_same_clips_give_the_same_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, clips) = fixture(dir.path());
        let first = build(&manifest, &clips, &dir.path().join("a.pak")).unwrap();
        let second = build(&manifest, &clips, &dir.path().join("b.pak")).unwrap();
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.bytes, second.bytes);
        assert_eq!(first.clips, 2);
        assert_eq!(
            first.published,
            format!("radio-rap-{}.pak", &first.sha256[..8])
        );
        let pack = ff_core::assets_pack::StreamedPack::open(&first.path).unwrap();
        let mut names = pack.names();
        names.sort();
        assert_eq!(names, vec!["rap/one.opus", "rap/one_f.opus"]);
        assert_eq!(pack.read("rap/one.opus").unwrap(), b"first song");
    }

    #[test]
    fn a_missing_clip_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, clips) = fixture(dir.path());
        std::fs::remove_file(clips.join("rap/one_f.opus")).unwrap();
        let out = dir.path().join("x.pak");
        let err = build(&manifest, &clips, &out).unwrap_err();
        assert!(err.contains("rap/one_f.opus"), "{err}");
        assert!(err.contains("not in"), "{err}");
        assert!(!out.exists(), "nothing is written");
    }

    #[test]
    fn an_extra_clip_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, clips) = fixture(dir.path());
        std::fs::write(clips.join("rap/one_b.opus"), b"a B take").unwrap();
        let out = dir.path().join("x.pak");
        let err = build(&manifest, &clips, &out).unwrap_err();
        assert!(err.contains("rap/one_b.opus"), "{err}");
        assert!(err.contains("not in the manifest"), "{err}");
        assert!(!out.exists());
    }

    #[test]
    fn a_clip_that_differs_from_the_manifest_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (manifest, clips) = fixture(dir.path());
        std::fs::write(clips.join("rap/one.opus"), b"re-encoded").unwrap();
        let out = dir.path().join("x.pak");
        let err = build(&manifest, &clips, &out).unwrap_err();
        assert!(err.contains("rap/one.opus does not match"), "{err}");
        assert!(!out.exists());
    }

    #[test]
    fn the_committed_manifest_reads() {
        let manifest = util::repo_root()
            .join("assets")
            .join("radio-rap")
            .join("tracks.json");
        let manifest = read_manifest(&manifest).unwrap();
        assert_eq!(manifest.pack, "radio-rap.pak");
    }
}
