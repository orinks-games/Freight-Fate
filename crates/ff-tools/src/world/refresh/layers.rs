//! What `osm-refresh` runs: the layer tools, in order, and the corrections
//! ledgers each one must leave standing.
//!
//! Both are tables, so a new layer or a new ledger is one row here and not
//! a change in three places. The refresh calls each layer tool through its
//! own command line, the same one a person types, and never reaches into
//! the tool's code.

use std::path::Path;

use crate::util::Result;

/// Which file of a cut a layer reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Highway ways with all their tags (`roads.osm.pbf`).
    Roads,
    /// Places, parks, passes and stops (`places-stops.osm.pbf`).
    Places,
    /// Water areas, water lines, bridges and tunnels near the legs
    /// (`water.osm.pbf`).
    Water,
}

/// One layer tool the refresh can run.
#[derive(Debug)]
pub struct Layer {
    /// The name `--layers` takes.
    pub name: &'static str,
    /// The `cargo tools` command that reads it.
    pub command: &'static str,
    pub input: Input,
    /// The tool takes `--boundaries FILE` (state and province lines).
    pub boundaries: bool,
    /// The tool writes an evidence file with `--report FILE`.
    pub report: bool,
    /// Part of the monthly run (owner, 2026-10-26; `exit-routes` joined it
    /// 2026-12-23). The others run when `--layers` names them: amenities
    /// quarterly, the rest on demand.
    pub monthly: bool,
}

/// Every layer, in the order a refresh runs them. Villages come after
/// landmarks, as `osm-villages` asks.
pub const LAYERS: &[Layer] = &[
    Layer {
        name: "speed-limits",
        command: "osm-speed-limits",
        input: Input::Roads,
        boundaries: false,
        report: false,
        monthly: true,
    },
    Layer {
        name: "exits",
        command: "osm-exits",
        input: Input::Roads,
        boundaries: false,
        report: false,
        monthly: true,
    },
    Layer {
        name: "lanes",
        command: "osm-lanes",
        input: Input::Roads,
        boundaries: false,
        report: false,
        monthly: true,
    },
    Layer {
        name: "restrictions",
        command: "osm-restrictions",
        input: Input::Roads,
        boundaries: false,
        report: true,
        monthly: true,
    },
    Layer {
        name: "exit-routes",
        command: "osm-exit-routes",
        input: Input::Roads,
        boundaries: false,
        report: false,
        // Monthly with `exits`: that layer rewrites every sign, and this one
        // names the bare Canadian road numbers on them; exit_signs.jsonl goes
        // back on after it. Without it a monthly run leaves the signs half done.
        monthly: true,
    },
    Layer {
        name: "landmarks",
        command: "osm-landmarks",
        input: Input::Places,
        boundaries: false,
        report: false,
        monthly: false,
    },
    Layer {
        name: "water",
        command: "osm-water",
        input: Input::Water,
        boundaries: false,
        report: false,
        monthly: false,
    },
    // Runs with `--pbf` only: the ledger keeps towns across water out. A
    // fresh water judgement takes `--water` and `--bridges` as well; see the
    // villages_across_water.jsonl section of the corrections README.
    Layer {
        name: "villages",
        command: "osm-villages",
        input: Input::Places,
        boundaries: true,
        report: false,
        monthly: false,
    },
];

/// How a ledger gets back into the map after its layer is re-read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apply {
    /// A command of its own, run after the layer.
    Command(&'static [&'static str]),
    /// The layer tool reads the ledger itself on every run.
    ByLayer,
    /// Read on every run by a tool `osm-refresh` never runs (its layer is
    /// not in [`LAYERS`]), so no refresh can lose the pin.
    OutsideRefresh,
}

/// Which gate flags a ledger's records pin. A record holds one stretch of
/// one layer, so it excuses only that layer's flags there: an exit sign
/// pin says nothing about a speed limit, nor a village about an exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Covers {
    /// Flags of the rules of this layer (a rule's `layer`), inside the
    /// record's span or at its mile.
    Layer(&'static str),
    /// `name-changed` flags of the record's leg at its exit number
    /// (`exit_ref`). The record carries no miles.
    ExitSign,
    /// `name-changed` flags of the record's leg about a landmark or a
    /// village, never about an exit.
    PlaceName,
    /// No gate flag: the ledger corrects something no rule judges.
    Nothing,
}

/// One corrections ledger under `data/world_source/corrections/`.
#[derive(Debug)]
pub struct Ledger {
    pub file: &'static str,
    /// The layer whose re-read it must survive (a [`LAYERS`] name, or a
    /// tool this refresh does not run yet).
    pub layer: &'static str,
    pub apply: Apply,
    /// A command that fails when the ledger no longer applies cleanly.
    pub check: Option<&'static [&'static str]>,
    /// The flags its records pin.
    pub covers: Covers,
}

pub const LEDGERS: &[Ledger] = &[
    Ledger {
        file: "speed_limits.jsonl",
        layer: "speed-limits",
        apply: Apply::Command(&["speed-limit-corrections", "--write"]),
        check: Some(&["speed-limit-corrections", "--check"]),
        covers: Covers::Layer("speed-limits"),
    },
    // Exit signs the exit tools read wrong: `osm-exits` and
    // `osm-exit-routes` rewrite them, so the ledger goes back on after both.
    Ledger {
        file: "exit_signs.jsonl",
        layer: "exit-routes",
        apply: Apply::Command(&["exit-sign-corrections", "--write"]),
        check: Some(&["exit-sign-corrections", "--check"]),
        covers: Covers::ExitSign,
    },
    Ledger {
        file: "restrictions.jsonl",
        layer: "restrictions",
        apply: Apply::ByLayer,
        check: None,
        covers: Covers::Layer("restrictions"),
    },
    // Villages across wide water: `osm-villages` leaves these out on every
    // run, with or without `--water`, and a `--water` run rewrites them.
    Ledger {
        file: "villages_across_water.jsonl",
        layer: "villages",
        apply: Apply::ByLayer,
        check: None,
        covers: Covers::PlaceName,
    },
    // Misspelt water names: `osm-water` reads it on every run. Its
    // rejections (a peak tagged as a pass) are read by `osm-landmarks` on
    // every run too, which never places them.
    Ledger {
        file: "landmark_names.jsonl",
        layer: "water",
        apply: Apply::ByLayer,
        check: None,
        covers: Covers::PlaceName,
    },
    // Spans the elevation mask must treat as a structure although
    // OpenStreetMap tags none: `dem-profile` reads it on every run.
    Ledger {
        file: "structures.jsonl",
        layer: "dem-profile",
        apply: Apply::OutsideRefresh,
        check: None,
        covers: Covers::Nothing,
    },
];

/// Files under `data/` that are curated by hand from other sources and
/// that no layer tool may change. The refresh checks each is byte for byte
/// the same after the layers ran, and the report says it left them alone.
pub const HAND_CURATED: &[(&str, &str)] = &[(
    "data/ferries.json",
    "ferry routes and sailings, curated from the operators' own timetables",
)];

/// The gate's own file in the corrections folder: how each flag ended.
pub const RESOLUTIONS_FILE: &str = "refresh_flags.jsonl";

/// The layers `--layers` names, in run order. `None` or `monthly` is the
/// monthly set; `all` is every layer.
pub fn select(spec: Option<&str>) -> Result<Vec<&'static Layer>> {
    let spec = spec.unwrap_or("monthly").trim();
    match spec {
        "monthly" => return Ok(LAYERS.iter().filter(|l| l.monthly).collect()),
        "all" => return Ok(LAYERS.iter().collect()),
        _ => {}
    }
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    for name in &names {
        if !LAYERS.iter().any(|l| l.name == *name) {
            let known: Vec<&str> = LAYERS.iter().map(|l| l.name).collect();
            return Err(format!(
                "no layer called {name:?}; the layers are {} (or monthly, all)",
                known.join(", ")
            ));
        }
    }
    Ok(LAYERS.iter().filter(|l| names.contains(&l.name)).collect())
}

/// The ledgers in `corrections`, each matched to its row. A `.jsonl` file
/// with no row stops the run: the refresh cannot keep a pin it does not
/// know how to apply. A row whose layer this refresh cannot run stops it
/// too, when that file exists.
pub fn ledgers_in(corrections: &Path) -> Result<Vec<&'static Ledger>> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(corrections) else {
        return Ok(found);
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".jsonl") && n != RESOLUTIONS_FILE)
        .collect();
    names.sort();
    for name in names {
        let Some(ledger) = LEDGERS.iter().find(|l| l.file == name) else {
            return Err(format!(
                "corrections/{name} is a ledger the refresh does not know; add its row \
                 to LEDGERS in crates/ff-tools/src/world/refresh/layers.rs"
            ));
        };
        if ledger.apply != Apply::OutsideRefresh && !LAYERS.iter().any(|l| l.name == ledger.layer) {
            return Err(format!(
                "corrections/{name} is applied by the {} layer, which osm-refresh does not \
                 run yet; add the layer to LAYERS first",
                ledger.layer
            ));
        }
        found.push(ledger);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_monthly_set_in_run_order() {
        let names: Vec<&str> = select(None).unwrap().iter().map(|l| l.name).collect();
        assert_eq!(
            names,
            [
                "speed-limits",
                "exits",
                "lanes",
                "restrictions",
                "exit-routes"
            ]
        );
    }

    #[test]
    fn a_subset_keeps_run_order_and_an_unknown_name_fails() {
        let names: Vec<&str> = select(Some("villages,water,landmarks"))
            .unwrap()
            .iter()
            .map(|l| l.name)
            .collect();
        assert_eq!(names, ["landmarks", "water", "villages"]);
        assert!(select(Some("lanes,ferries")).is_err());
    }

    #[test]
    fn every_ledger_row_names_a_file_once() {
        for (i, a) in LEDGERS.iter().enumerate() {
            assert!(a.file.ends_with(".jsonl"));
            assert!(LEDGERS[i + 1..].iter().all(|b| b.file != a.file));
        }
    }

    #[test]
    fn an_unknown_ledger_file_stops_the_run() {
        let dir = std::env::temp_dir().join(format!("ff-refresh-ledgers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("speed_limits.jsonl"), "").unwrap();
        std::fs::write(dir.join(RESOLUTIONS_FILE), "").unwrap();
        std::fs::write(dir.join("README.md"), "").unwrap();
        assert_eq!(ledgers_in(&dir).unwrap().len(), 1);
        std::fs::write(dir.join("bridges.jsonl"), "").unwrap();
        assert!(ledgers_in(&dir).unwrap_err().contains("bridges.jsonl"));
        std::fs::remove_file(dir.join("bridges.jsonl")).unwrap();
        std::fs::write(dir.join("landmark_names.jsonl"), "").unwrap();
        assert_eq!(ledgers_in(&dir).unwrap().len(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
