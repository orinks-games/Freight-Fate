//! The OpenStreetMap cut a refresh reads (`--cut PATH`), so a run does not
//! need the 96 GB planet download.
//!
//! A cut is one `.osm.pbf` file, used for every layer, or a folder laid out
//! the way the project's cuts are (`/mnt/project-files/osm-cut/`):
//!
//! ```text
//! roads.osm.pbf          highway ways with all their tags, and the road route
//!                        relations (`r/route=road`) that osm-exit-routes reads
//!                        (or roads.osm.pbf.part-NN, joined and checked against
//!                        roads.sha256)
//! places-stops.osm.pbf   places, parks, passes and stops
//! water.osm.pbf          water areas and lines, bridges and tunnels, near the legs
//! boundaries.osm.pbf     state and province boundary relations
//! raw.osm.pbf            the whole cut, standing in for any file missing
//! README.txt             the planet date, read when --extract-date is not given
//! ```
//!
//! Making a cut from the planet file is the recipe in each cut's README:
//! stream the dated osm-pds planet through `osmium extract`, then
//! `osmium tags-filter`. This command does not download. The roads filter
//! must keep the road route relations, or `osm-exit-routes` finds no route
//! to name a bare Canadian road number with:
//!
//! ```text
//! osmium tags-filter raw.osm.pbf w/highway n/highway n/barrier=toll_booth r/route=road \
//!     -o roads.osm.pbf
//! ```

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use super::layers::Input;
use crate::util::{self, Result};

#[derive(Debug, Default)]
pub struct Cut {
    pub roads: Option<PathBuf>,
    pub places: Option<PathBuf>,
    pub water: Option<PathBuf>,
    pub boundaries: Option<PathBuf>,
    /// The planet date the cut's README gives.
    pub readme_date: Option<String>,
}

impl Cut {
    pub fn input(&self, input: Input) -> Option<&Path> {
        match input {
            Input::Roads => self.roads.as_deref(),
            Input::Places => self.places.as_deref(),
            Input::Water => self.water.as_deref(),
        }
    }
}

static README_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:--extract-date|planet dated|planet file of)\s+(\d{4}-\d{2}-\d{2})")
        .expect("static regex")
});

/// The planet date a cut's README states.
pub fn readme_date(text: &str) -> Option<String> {
    README_DATE.captures(text).map(|c| c[1].to_string())
}

/// Join `NAME.part-00`, `-01`, ... in `dir` into `out`, and check the
/// result against `sha_file` when the cut has one.
fn join_parts(dir: &Path, name: &str, out: &Path, sha_file: Option<&Path>) -> Result<bool> {
    let prefix = format!("{name}.part-");
    let mut parts: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
        })
        .collect();
    if parts.is_empty() {
        return Ok(false);
    }
    parts.sort();
    if !out.is_file() {
        println!(
            "joining {} parts of {name} into {}",
            parts.len(),
            out.display()
        );
        let tmp = out.with_extension("joining");
        let mut sink =
            std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        for part in &parts {
            let mut src =
                std::fs::File::open(part).map_err(|e| format!("{}: {e}", part.display()))?;
            std::io::copy(&mut src, &mut sink).map_err(|e| format!("{}: {e}", part.display()))?;
        }
        drop(sink);
        std::fs::rename(&tmp, out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    if let Some(sha_file) = sha_file.filter(|p| p.is_file()) {
        let want = util::read_text(sha_file)?
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_lowercase();
        let got = util::file_sha256(out)?;
        if got != want {
            let _ = std::fs::remove_file(out);
            return Err(format!(
                "the joined {name} does not match {}; the parts are damaged",
                sha_file.display()
            ));
        }
    }
    Ok(true)
}

/// Read a cut at `path`; joined parts go to `work`.
pub fn open(path: &Path, work: &Path) -> Result<Cut> {
    if path.is_file() {
        let p = Some(path.to_path_buf());
        return Ok(Cut {
            roads: p.clone(),
            places: p.clone(),
            water: p,
            boundaries: None,
            readme_date: None,
        });
    }
    if !path.is_dir() {
        return Err(format!("no cut at {}", path.display()));
    }
    let raw = Some(path.join("raw.osm.pbf")).filter(|p| p.is_file());
    let mut roads = Some(path.join("roads.osm.pbf")).filter(|p| p.is_file());
    if roads.is_none() {
        let joined = work.join("roads.osm.pbf");
        if join_parts(
            path,
            "roads.osm.pbf",
            &joined,
            Some(&path.join("roads.sha256")),
        )? {
            roads = Some(joined);
        }
    }
    let places = Some(path.join("places-stops.osm.pbf")).filter(|p| p.is_file());
    let water = Some(path.join("water.osm.pbf")).filter(|p| p.is_file());
    let boundaries = ["boundaries.osm.pbf", "boundaries-all.osm.pbf"]
        .iter()
        .map(|n| path.join(n))
        .find(|p| p.is_file());
    let readme_date = std::fs::read_to_string(path.join("README.txt"))
        .ok()
        .and_then(|t| readme_date(&t));
    Ok(Cut {
        roads: roads.or_else(|| raw.clone()),
        places: places.or_else(|| raw.clone()),
        water: water.or(raw),
        boundaries,
        readme_date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_planet_date_comes_from_the_readme() {
        assert_eq!(
            readme_date("The cut carries no header date: pass --extract-date 2026-11-30."),
            Some("2026-11-30".into())
        );
        assert_eq!(
            readme_date("(OpenStreetMap planet dated 2026-11-16), 95,941,737,359 bytes"),
            Some("2026-11-16".into())
        );
        assert_eq!(readme_date("no date here"), None);
    }

    #[test]
    fn parts_are_joined_and_checked() {
        let dir = std::env::temp_dir().join(format!("ff-refresh-cut-{}", std::process::id()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(dir.join("roads.osm.pbf.part-00"), b"abc").unwrap();
        std::fs::write(dir.join("roads.osm.pbf.part-01"), b"def").unwrap();
        // sha256("abcdef")
        let sha = "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721";
        std::fs::write(dir.join("roads.sha256"), format!("{sha}  roads.osm.pbf\n")).unwrap();
        let cut = open(&dir, &work).unwrap();
        assert_eq!(std::fs::read(cut.roads.unwrap()).unwrap(), b"abcdef");
        assert!(cut.places.is_none());
        std::fs::remove_file(work.join("roads.osm.pbf")).unwrap();
        std::fs::write(dir.join("roads.sha256"), "00  roads.osm.pbf\n").unwrap();
        assert!(open(&dir, &work).unwrap_err().contains("damaged"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
