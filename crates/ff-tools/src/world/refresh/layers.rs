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

/// A step a layer needs after it that reads the map, not the cut, so it
/// has no row in [`LAYERS`]. It runs only when its layer ran, and a real
/// run commits it with that layer.
#[derive(Debug)]
pub struct FollowUp {
    /// The [`LAYERS`] name it follows, or `None` for a check that runs once
    /// after every layer.
    pub after: Option<&'static str>,
    /// The `cargo tools` command line.
    pub args: &'static [&'static str],
    /// The command also takes `--pbf` with the cut's roads file.
    pub roads: bool,
    /// What it does, for the report.
    pub says: &'static str,
}

pub const FOLLOW_UPS: &[FollowUp] = &[
    FollowUp {
        after: Some("lanes"),
        args: &["leg-lanes", "--write"],
        roads: false,
        says: "Canadian and Alaska legs' lanes and divided, derived from the lane record \
               `osm-lanes` just rewrote.",
    },
    FollowUp {
        after: Some("lanes"),
        args: &["ca-traffic", "--stored", "--write"],
        roads: false,
        says: "Canadian count rows' lanes set again from the new lane record. The counts \
               are the stored ones: no provincial table is read, so a server that is down \
               cannot fail the run. Counts are re-read yearly, by hand.",
    },
    FollowUp {
        after: None,
        args: &["audit-routes", "--check"],
        roads: true,
        says: "No leg newly leaves the road it is named for, against the baseline in \
               crates/ff-tools/data/audit_routes_baseline.txt. A check: it writes nothing.",
    },
];

/// The follow-ups of the layers that ran, in table order: each layer's own,
/// then the checks after every layer.
pub fn follow_ups<'a>(ran: &[&Layer], after: Option<&str>) -> Vec<&'a FollowUp> {
    FOLLOW_UPS
        .iter()
        .filter(|f| f.after == after)
        .filter(|f| match f.after {
            Some(name) => ran.iter().any(|l| l.name == name),
            None => !ran.is_empty(),
        })
        .collect()
}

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
    /// `exit-gone` and `name-changed` flags of the record's leg at the kept
    /// exit's number (`exit.exit_ref`).
    KeptExit,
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

/// The ledgers, in the order the refresh applies those of one layer.
pub const LEDGERS: &[Ledger] = &[
    Ledger {
        file: "speed_limits.jsonl",
        layer: "speed-limits",
        apply: Apply::Command(&["speed-limit-corrections", "--write"]),
        check: Some(&["speed-limit-corrections", "--check"]),
        covers: Covers::Layer("speed-limits"),
    },
    // Old exit records the read dropped or renumbered and no agency list
    // settles: back on after `osm-exits` and `osm-exit-routes`, before the
    // exit sign ledger, so a sign pinned on a kept exit still goes on.
    Ledger {
        file: "exits_kept.jsonl",
        layer: "exit-routes",
        apply: Apply::Command(&["exit-keep-corrections", "--write"]),
        check: Some(&["exit-keep-corrections", "--check"]),
        covers: Covers::KeptExit,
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

/// The ledgers in `corrections`, each matched to its row, in [`LEDGERS`]
/// order (the order the refresh applies them). A `.jsonl` file with no row
/// stops the run: the refresh cannot keep a pin it does not know how to
/// apply. A row whose layer this refresh cannot run stops it too, when that
/// file exists.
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
    found.sort_by_key(|l| LEDGERS.iter().position(|r| r.file == l.file));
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
    fn follow_ups_run_only_after_their_layer() {
        let lanes = select(Some("lanes")).unwrap();
        let after_lanes: Vec<&str> = follow_ups(&lanes, Some("lanes"))
            .iter()
            .map(|f| f.args[0])
            .collect();
        assert_eq!(after_lanes, ["leg-lanes", "ca-traffic"]);
        let limits = select(Some("speed-limits")).unwrap();
        assert!(follow_ups(&limits, Some("lanes")).is_empty());
        assert!(follow_ups(&limits, Some("speed-limits")).is_empty());
        let checks: Vec<&str> = follow_ups(&limits, None)
            .iter()
            .map(|f| f.args[0])
            .collect();
        assert_eq!(checks, ["audit-routes"]);
        assert!(follow_ups(&[], None).is_empty());
        for f in FOLLOW_UPS {
            assert!(
                f.after.is_none_or(|a| LAYERS.iter().any(|l| l.name == a)),
                "{:?} follows no layer",
                f.args
            );
        }
    }

    #[test]
    fn kept_exits_go_back_before_the_exit_signs() {
        let dir =
            std::env::temp_dir().join(format!("ff-refresh-ledger-order-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["exit_signs.jsonl", "exits_kept.jsonl", "speed_limits.jsonl"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        let order: Vec<&str> = ledgers_in(&dir)
            .unwrap()
            .iter()
            .filter(|l| l.layer == "exit-routes")
            .map(|l| l.file)
            .collect();
        assert_eq!(order, ["exits_kept.jsonl", "exit_signs.jsonl"]);
        std::fs::remove_dir_all(&dir).unwrap();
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
