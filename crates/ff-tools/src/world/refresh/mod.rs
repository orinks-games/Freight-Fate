//! `osm-refresh`: re-read the map's OpenStreetMap layers from one dated
//! cut, keep every pinned value, and gate the result.
//!
//! ```text
//! cargo tools osm-refresh --cut DIR_OR_FILE [--extract-date YYYY-MM-DD]
//!     [--layers monthly|all|a,b] [--dry-run] [--skip-tests] [--work DIR]
//!     [--report FILE] [--snapshot NAME]
//! cargo tools osm-refresh gate --base REV [--tree DIR] [--work DIR] [--report FILE]
//! cargo tools osm-refresh resolve ID --as confirm|reject|no-source|reopen
//!     --reader NAME [--second-reader NAME] [--source TEXT] [--reason TEXT]
//!     [--flags FILE]
//! ```
//!
//! A run, in order (refresh gate plan, Part 6):
//!
//! 1. The planet date: `--extract-date`, else the cut's header, else the
//!    cut's README. The cut is given (`--cut`, see [`cut`]); this command
//!    does not download the planet.
//! 2. Each layer tool in [`layers::LAYERS`] order: a dry run, then
//!    `--write`; then each corrections ledger of that layer applied and
//!    checked again ([`layers::LEDGERS`]); then the steps that follow that
//!    layer ([`layers::FOLLOW_UPS`]: `leg-lanes` and `ca-traffic --stored`
//!    after `osm-lanes`); then `index-world`. A real run commits each layer
//!    with its follow-ups on its own.
//! 3. The checks after every layer (`audit-routes --check`), then
//!    `index-world --check`, then the `data_*` and `sim_*` tests of
//!    `ff-core` with the slow sweeps (the Part 5 baselines among them),
//!    unless `--skip-tests`.
//! 4. The gate ([`gate`]): every flag, pins and resolutions applied. The
//!    report goes to `--work` (default `target/osm-refresh/DATE/`), with
//!    `flags.jsonl` beside it, and to `--report` when given.
//!
//! `--dry-run` copies `data/` into the work folder and points every tool at
//! that copy (`FREIGHT_FATE_TOOLS_ROOT`), so the checkout is not touched and
//! nothing is committed. A real run needs `data/` clean in git.
//!
//! The exit status is 0 only when every step passed and no blocking flag
//! is open. Report-only rules never fail a run.

pub mod cut;
pub mod gate;
pub mod layers;
pub mod legview;
pub mod method_change;
pub mod report;
pub mod resolution;
pub mod rules;
pub mod tree;

#[cfg(test)]
mod gate_tests;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use serde_json::{json, Map, Value};

use crate::cli::{Args, Spec};
use crate::util::{self, Result};
use layers::{Apply, Layer, HAND_CURATED, RESOLUTIONS_FILE};
use report::{Head, Step};
use resolution::{FlagEvent, FlagState};
use tree::Tree;

const USAGE: &str = "usage: osm-refresh --cut PATH [--extract-date YYYY-MM-DD] \
                     [--layers monthly|all|a,b] [--dry-run] [--skip-tests] [--work DIR] \
                     [--report FILE] [--snapshot NAME]\n\
                     \x20      osm-refresh gate --base REV [--tree DIR] [--work DIR] [--report FILE]\n\
                     \x20      osm-refresh resolve ID --as confirm|reject|no-source|reopen \
                     --reader NAME [--second-reader NAME] [--source TEXT] [--reason TEXT] \
                     [--flags FILE]";

/// What the layer tools name the input in their source notes.
const DEFAULT_SNAPSHOT: &str = "OpenStreetMap planet file";

/// The whole-map counts that hold the line (refresh gate plan, Part 5).
/// The test step runs every `data_*` and `sim_*` test; the report names
/// these on their own, with what each one says when it fails.
pub struct GateTest {
    /// The test's path in `ff-core`'s `it` binary.
    pub name: &'static str,
    pub counts: &'static str,
    /// For a slot whose test is not on this branch yet: what brings it.
    pub arrives_with: Option<&'static str>,
}

pub const GATE_TESTS: &[GateTest] = &[
    GateTest {
        name: "sim_limit_baseline::open_road_miles_under_49_hold_their_baseline",
        counts: "low open-road miles by road class, and miles capped by a far first posting",
        arrives_with: None,
    },
    GateTest {
        name: "sim_limit_baseline::passed_cities_without_a_window_hold_their_baseline",
        counts: "passed cities with no through-town window",
        arrives_with: None,
    },
    GateTest {
        name: "data_lane_data::test_one_lane_interstate_pieces_do_not_rise",
        counts: "short one-lane Interstate pieces",
        arrives_with: None,
    },
    GateTest {
        name: "postings above the legal maximum",
        counts: "postings above the state's or province's highest legal limit, from a cited table",
        arrives_with: Some("speed limit stage 3"),
    },
];

/// How many of a tool's last lines the report keeps: its own summary.
const TAIL_LINES: usize = 6;

pub fn main(argv: &[String]) -> Result<i32> {
    match argv.first().map(String::as_str) {
        Some("gate") => gate_main(&argv[1..]),
        Some("resolve") => resolve_main(&argv[1..]),
        Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            Ok(0)
        }
        _ => run_main(argv),
    }
}

/// The folder all refresh work goes under.
fn work_base(root: &Path) -> PathBuf {
    root.join("target").join("osm-refresh")
}

/// The copy of the newest gate's flags that `resolve` reads by default.
fn latest_flags(root: &Path) -> PathBuf {
    work_base(root).join("latest-flags.jsonl")
}

/// Run one `cargo tools` command as a child of this binary, its output to
/// `log`. `tools_root` points it at a scratch copy (a dry run).
fn tool_step(name: &str, args: &[String], log: &Path, tools_root: Option<&Path>) -> Result<Step> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this binary: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.args(args);
    if let Some(root) = tools_root {
        cmd.env(util::ROOT_OVERRIDE_ENV, root);
    }
    run_logged(name, &mut cmd, log)
}

fn run_logged(name: &str, cmd: &mut Command, log: &Path) -> Result<Step> {
    let file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = file
        .try_clone()
        .map_err(|e| format!("{}: {e}", log.display()))?;
    println!("{name} ...");
    let start = Instant::now();
    let status = cmd
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(err))
        .status()
        .map_err(|e| format!("could not start {}: {e}", util::show_command(cmd)))?;
    let secs = start.elapsed().as_secs_f64();
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect();
    let tail = lines[lines.len().saturating_sub(TAIL_LINES)..].to_vec();
    let ok = status.success();
    println!(
        "{name}: {} in {secs:.0} s",
        if ok { "ok" } else { "FAILED" }
    );
    if !ok {
        for line in &tail {
            println!("  {line}");
        }
    }
    Ok(Step {
        name: name.to_string(),
        ok,
        secs,
        log: log.display().to_string(),
        tail,
        details: Vec::new(),
    })
}

/// Copy a folder tree, files and all.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for path in util::walk_all(from) {
        let rel = path.strip_prefix(from).map_err(|e| e.to_string())?;
        let dest = to.join(rel);
        if path.is_dir() {
            std::fs::create_dir_all(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        } else {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            std::fs::copy(&path, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        }
    }
    Ok(())
}

/// Run one follow-up step ([`layers::FOLLOW_UPS`]); its row's note goes in
/// the report under it.
fn follow_up_step(
    follow: &layers::FollowUp,
    cut: &cut::Cut,
    log: &Path,
    tools_root: Option<&Path>,
) -> Result<Step> {
    let mut args: Vec<String> = follow.args.iter().map(|s| s.to_string()).collect();
    if follow.roads {
        let roads = cut.input(layers::Input::Roads).ok_or_else(|| {
            format!(
                "{} needs roads.osm.pbf (or raw.osm.pbf) in the cut",
                follow.args[0]
            )
        })?;
        args.extend(["--pbf".into(), roads.display().to_string()]);
    }
    let mut step = tool_step(&follow.args.join(" "), &args, log, tools_root)?;
    step.details.push(follow.says.to_string());
    Ok(step)
}

/// The command line a layer tool gets.
fn layer_args(
    layer: &Layer,
    cut: &cut::Cut,
    date: &str,
    snapshot: &str,
    work: &Path,
    write: bool,
) -> Result<Vec<String>> {
    let input = cut.input(layer.input).ok_or_else(|| {
        format!(
            "the {} layer needs {} in the cut",
            layer.name,
            match layer.input {
                layers::Input::Roads => "roads.osm.pbf (or raw.osm.pbf)",
                layers::Input::Places => "places-stops.osm.pbf (or raw.osm.pbf)",
                layers::Input::Water => "water.osm.pbf (or raw.osm.pbf)",
            }
        )
    })?;
    let mut args = vec![
        layer.command.to_string(),
        "--pbf".into(),
        input.display().to_string(),
        "--extract-date".into(),
        date.to_string(),
        "--snapshot".into(),
        snapshot.to_string(),
    ];
    if layer.boundaries {
        if let Some(b) = &cut.boundaries {
            args.extend(["--boundaries".into(), b.display().to_string()]);
        }
    }
    if layer.report {
        let which = if write { "write" } else { "dry" };
        args.extend([
            "--report".into(),
            work.join(format!("{}-{which}-readings.jsonl", layer.name))
                .display()
                .to_string(),
        ]);
    }
    if write {
        args.push("--write".into());
    }
    Ok(args)
}

fn planet_date(args: &Args, cut: &cut::Cut) -> Result<String> {
    if let Some(d) = args.value("extract-date") {
        return Ok(d.to_string());
    }
    if let Some(roads) = &cut.roads {
        if let Some(d) = crate::world::osm::pbf::extract_date(roads)? {
            return Ok(d);
        }
    }
    cut.readme_date.clone().ok_or_else(|| {
        "the cut carries no date in its header or README; pass --extract-date YYYY-MM-DD".into()
    })
}

fn run_main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "cut",
                "extract-date",
                "layers",
                "work",
                "report",
                "snapshot",
            ],
            flags: &["dry-run", "skip-tests"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let cut_path = args
        .path("cut")
        .ok_or_else(|| format!("--cut is required\n{USAGE}"))?;
    let dry = args.flag("dry-run");
    let root = util::repo_root();
    let selected = layers::select(args.value("layers"))?;
    let snapshot = args.string("snapshot", DEFAULT_SNAPSHOT);

    let scratch = work_base(&root).join("scratch");
    std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    let cut = cut::open(&cut_path, &scratch)?;
    let date = planet_date(&args, &cut)?;
    let work = args.path("work").unwrap_or_else(|| {
        work_base(&root).join(if dry {
            format!("{date}-dry-run")
        } else {
            date.clone()
        })
    });
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    for layer in &selected {
        if cut.input(layer.input).is_none() {
            layer_args(layer, &cut, &date, &snapshot, &work, false)?;
        }
    }

    // Where the tools read and write: the checkout, or a copy of its data.
    let (target, base_tree) = if dry {
        let copy = work.join("tree");
        if copy.exists() {
            std::fs::remove_dir_all(&copy).map_err(|e| format!("{}: {e}", copy.display()))?;
        }
        println!("copying data/ into {}", copy.display());
        copy_tree(&root.join("data"), &copy.join("data"))?;
        (copy, Tree::Dir(root.join("data").join("world_source")))
    } else {
        let dirty = util::git(&root, &["status", "--porcelain", "--", "data"])?;
        if !dirty.is_empty() {
            return Err(
                "data/ has uncommitted changes; commit or stash them, or use --dry-run".into(),
            );
        }
        let rev = util::git(&root, &["rev-parse", "HEAD"])?;
        (
            root.clone(),
            Tree::Git {
                root: root.clone(),
                rev,
            },
        )
    };
    let tools_root = dry.then_some(target.as_path());
    let corrections = target.join("data").join("world_source").join("corrections");
    let ledgers = layers::ledgers_in(&corrections)?;

    let mut head = Head {
        title: format!("Map refresh, OpenStreetMap planet of {date}"),
        planet_date: date.clone(),
        cut: cut_path.display().to_string(),
        mode: if dry {
            format!("dry run into {}; nothing committed", target.display())
        } else {
            format!("written and committed on top of {}", base_tree.describe())
        },
        layers: selected.iter().map(|l| l.name.to_string()).collect(),
        ledgers: ledgers.iter().map(|l| l.file.to_string()).collect(),
        left_alone: HAND_CURATED
            .iter()
            .map(|(f, why)| format!("`{f}` ({why})"))
            .collect(),
    };
    let curated_before = curated_digests(&target)?;
    let mut steps: Vec<Step> = Vec::new();
    let mut failed = false;
    'layers: for (i, layer) in selected.iter().enumerate() {
        let n = i + 1;
        let log = |what: &str| work.join(format!("{n:02}-{}-{what}.log", layer.name));
        for write in [false, true] {
            let what = if write { "write" } else { "dry run" };
            let args = layer_args(layer, &cut, &date, &snapshot, &work, write)?;
            let step = tool_step(
                &format!("{} {what}", layer.command),
                &args,
                &log(if write { "write" } else { "dry" }),
                tools_root,
            )?;
            let ok = step.ok;
            steps.push(step);
            if !ok {
                failed = true;
                break 'layers;
            }
        }
        for ledger in ledgers.iter().filter(|l| l.layer == layer.name) {
            let mut cmds: Vec<(&str, &[&str])> = Vec::new();
            if let Apply::Command(c) = ledger.apply {
                cmds.push(("apply", c));
            }
            if let Some(c) = ledger.check {
                cmds.push(("check", c));
            }
            for (what, c) in cmds {
                let args: Vec<String> = c.iter().map(|s| s.to_string()).collect();
                let step = tool_step(
                    &format!("{} {what}", ledger.file),
                    &args,
                    &log(&format!("ledger-{what}")),
                    tools_root,
                )?;
                let ok = step.ok;
                steps.push(step);
                if !ok {
                    failed = true;
                    break 'layers;
                }
            }
        }
        for (k, follow) in layers::follow_ups(&selected, Some(layer.name))
            .into_iter()
            .enumerate()
        {
            let step = follow_up_step(follow, &cut, &log(&format!("then-{}", k + 1)), tools_root)?;
            let ok = step.ok;
            steps.push(step);
            if !ok {
                failed = true;
                break 'layers;
            }
        }
        let step = tool_step(
            "index-world",
            &["index-world".to_string()],
            &log("index"),
            tools_root,
        )?;
        let ok = step.ok;
        steps.push(step);
        if !ok {
            failed = true;
            break;
        }
        if !dry {
            commit_layer(&root, layer, &date)?;
        }
    }
    if !failed {
        let after = curated_digests(&target)?;
        for ((file, _), (before, now)) in HAND_CURATED.iter().zip(curated_before.iter().zip(&after))
        {
            if before != now {
                failed = true;
                println!("{file} changed during the refresh; no layer may touch it");
                steps.push(Step {
                    name: format!("{file} left alone"),
                    ok: false,
                    secs: 0.0,
                    log: String::new(),
                    tail: vec![format!("{file} changed; it is hand-curated")],
                    details: Vec::new(),
                });
            }
        }
    }
    if !failed {
        for (k, check) in layers::follow_ups(&selected, None).into_iter().enumerate() {
            let log = work.join(format!("check-{}-{}.log", k + 1, check.args[0]));
            let step = follow_up_step(check, &cut, &log, tools_root)?;
            failed |= !step.ok;
            steps.push(step);
        }
    }
    if !failed {
        let step = tool_step(
            "index-world --check",
            &["index-world".into(), "--check".into()],
            &work.join("index-check.log"),
            tools_root,
        )?;
        failed |= !step.ok;
        steps.push(step);
    }
    // The gate needs the layers written; a failing test does not stop it,
    // because its flags say what to look at first.
    let layers_written = !failed;
    if !failed && !args.flag("skip-tests") {
        let mut cmd = Command::new("cargo");
        cmd.args([
            "test",
            "-p",
            "ff-core",
            "--features",
            "slow-tests",
            "--test",
            "it",
            "--",
            "data_",
            "sim_",
        ])
        .current_dir(&root);
        if dry {
            cmd.env("FREIGHT_FATE_DATA_ROOT", target.join("data"));
        }
        let mut step = run_logged("data_ and sim_ tests", &mut cmd, &work.join("tests.log"))?;
        let log = std::fs::read_to_string(work.join("tests.log")).unwrap_or_default();
        step.details = report::test_details(&log, GATE_TESTS);
        failed |= !step.ok;
        steps.push(step);
    } else if args.flag("skip-tests") {
        head.mode.push_str("; tests skipped (--skip-tests)");
    }

    let gate = if !layers_written {
        None
    } else {
        println!(
            "gate: comparing the refreshed map with {}",
            base_tree.describe()
        );
        Some(gate::compare(
            &base_tree,
            &Tree::Dir(target.join("data").join("world_source")),
        )?)
    };
    finish(
        &root,
        &work,
        &head,
        &steps,
        gate.as_ref(),
        args.path("report"),
    )?;
    let ok = !failed && gate.as_ref().is_some_and(|g| g.failing() == 0);
    Ok(if ok { 0 } else { 1 })
}

/// A digest of each hand-curated file under `root` (empty when absent).
fn curated_digests(root: &Path) -> Result<Vec<String>> {
    HAND_CURATED
        .iter()
        .map(|(file, _)| {
            let path = root.join(file);
            if path.is_file() {
                util::file_sha256(&path)
            } else {
                Ok(String::new())
            }
        })
        .collect()
}

/// Commit one layer's data on its own.
fn commit_layer(root: &Path, layer: &Layer, date: &str) -> Result<()> {
    util::run(
        Command::new("git")
            .args(["add", "--", "data"])
            .current_dir(root),
    )?;
    if util::git_ok(root, &["diff", "--cached", "--quiet"]) {
        println!("{}: nothing changed, nothing to commit", layer.name);
        return Ok(());
    }
    let message = format!(
        "data: re-read the map's {} from the OpenStreetMap planet of {date}\n\n\
         Run by `cargo tools osm-refresh` ({}).",
        layer.name, layer.command
    );
    util::run(
        Command::new("git")
            .args(["commit", "--quiet", "-m", &message])
            .current_dir(root),
    )
}

/// Write the report and the flags, and say where they went.
fn finish(
    root: &Path,
    work: &Path,
    head: &Head,
    steps: &[Step],
    gate: Option<&gate::GateResult>,
    extra: Option<PathBuf>,
) -> Result<()> {
    let text = report::render(head, steps, gate);
    let path = work.join("report.md");
    util::write_text(&path, &text)?;
    if let Some(g) = gate {
        let mut lines = String::new();
        for f in &g.found {
            lines.push_str(&f.to_json().to_string());
            lines.push('\n');
        }
        util::write_text(&work.join("flags.jsonl"), &lines)?;
        util::write_text(&latest_flags(root), &lines)?;
        println!(
            "{} flags, {} open on a blocking rule",
            g.found.len(),
            g.failing()
        );
    }
    if let Some(extra) = extra {
        util::write_text(&extra, &text)?;
        println!("report also written to {}", extra.display());
    }
    println!("report: {}", path.display());
    Ok(())
}

fn gate_main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["base", "tree", "work", "report"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let root = util::repo_root();
    let rev = args
        .value("base")
        .ok_or_else(|| format!("--base REV is required\n{USAGE}"))?;
    let base = Tree::Git {
        root: root.clone(),
        rev: util::git(&root, &["rev-parse", rev])?,
    };
    let new = Tree::Dir(
        args.path("tree")
            .unwrap_or_else(|| root.join("data").join("world_source")),
    );
    let work = args
        .path("work")
        .unwrap_or_else(|| work_base(&root).join("gate"));
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let result = gate::compare(&base, &new)?;
    let head = Head {
        title: "Map refresh gate".into(),
        ..Head::default()
    };
    finish(&root, &work, &head, &[], Some(&result), args.path("report"))?;
    Ok(if result.failing() == 0 { 0 } else { 1 })
}

fn resolve_main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["as", "reader", "second-reader", "source", "reason", "flags"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let id = args
        .positionals
        .first()
        .ok_or_else(|| format!("which flag? give its id\n{USAGE}"))?;
    let event = args
        .value("as")
        .and_then(FlagEvent::parse)
        .ok_or_else(|| format!("--as must be confirm, reject, no-source or reopen\n{USAGE}"))?;
    let root = util::repo_root();
    let flags_path = args.path("flags").unwrap_or_else(|| latest_flags(&root));
    let flags = util::read_text(&flags_path)?;
    let flag: Value = flags
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|f| f.get("id").and_then(Value::as_str) == Some(id.as_str()))
        .ok_or_else(|| format!("no flag {id} in {}", flags_path.display()))?;
    let text = |k: &str| {
        flag.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let num = |k: &str| flag.get(k).and_then(Value::as_f64).unwrap_or(0.0);

    let path = root
        .join("data")
        .join("world_source")
        .join("corrections")
        .join(RESOLUTIONS_FILE);
    let existing = resolution::load(&path)?;
    let at = existing.iter().position(|r| {
        r.covers(
            &text("rule"),
            &text("leg"),
            &text("reading"),
            num("from_mi"),
            num("to_mi"),
        )
    });
    let state = at.map_or(FlagState::Open, |i| existing[i].state);
    let new_state = resolution::next(state, event)?;
    let mut words = Map::new();
    for (key, opt) in [
        ("reader", "reader"),
        ("second_reader", "second-reader"),
        ("source", "source"),
        ("reason", "reason"),
    ] {
        if let Some(v) = args.value(opt) {
            words.insert(key.into(), json!(v));
        }
    }
    words.insert(
        "date".into(),
        json!(chrono::Local::now().format("%Y-%m-%d").to_string()),
    );
    let record = resolution::record(&flag, new_state, &words);
    resolution::check_fields(new_state, &record)?;
    let mut records: Vec<Map<String, Value>> = existing.into_iter().map(|r| r.raw).collect();
    match at {
        Some(i) => records[i] = record,
        None => records.push(record),
    }
    resolution::save(&path, &records)?;
    println!(
        "flag {id} ({} on {}): {} -> {}. Written to {}.",
        text("rule"),
        text("leg"),
        state.word(),
        new_state.word(),
        path.display()
    );
    Ok(0)
}
