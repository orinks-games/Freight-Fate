//! `ff-tools`: Freight Fate's build, release, data and translation tooling.
//!
//! One binary with one subcommand per job, run through the cargo alias in
//! `.cargo/config.toml`:
//!
//! ```text
//! cargo tools <command> [options]
//! cargo tools help
//! ```
//!
//! The commands that only read git and text (the changelog gate, release
//! notes, the test-target check, translations) build without the `world`
//! feature, so a CI job that runs one of them does not compile the game's
//! core crate: `cargo run -p ff-tools --no-default-features -- <command>`.

mod agent_script;
mod check_screen_names;
mod check_test_targets;
mod cli;
mod http;
mod l10n;
mod manual_html;
mod prune_snapshots;
mod pyjson;
mod radio;
mod release;
mod release_notes;
mod release_notes_reword;
mod translation_kit;
mod util;
mod windows_runtime;

#[cfg(feature = "world")]
mod pack_radio_rap;
#[cfg(feature = "world")]
mod pack_sounds;
mod playtest_watch;
#[cfg(feature = "world")]
mod radio_packs;
#[cfg(feature = "world")]
mod world;

type Command = fn(&[String]) -> util::Result<i32>;

/// Every command: its name, what it does, and its entry point.
const COMMANDS: &[(&str, &str, Command)] = &[
    (
        "seal-key",
        "prepare and check the local career sealing key",
        release::seal::main,
    ),
    (
        "build-release",
        "build, verify and archive the player release for this platform",
        release::main,
    ),
    (
        "build-appimage",
        "package the staged Linux build as an AppImage",
        release::appimage::main,
    ),
    (
        "build-android",
        "build the Android app (a signed .apk; --install and --launch over USB)",
        release::android::main,
    ),
    (
        "build-ios",
        "build the iPhone and iPad app (Simulator, device or TestFlight .ipa)",
        release::ios::main,
    ),
    (
        "ios-signing",
        "find the TestFlight signing profile and manage uploads (App Store Connect)",
        release::ios::signing::main,
    ),
    (
        "update-manifests",
        "sign the release's update manifests and write its file indexes",
        release::updates::manifests_main,
    ),
    (
        "update-key",
        "show the game's update key (--new makes it, --print shows the CI secret)",
        release::updates::key_main,
    ),
    (
        "windows-imports",
        "audit a Cargo build's Windows executable the way the release does",
        windows_runtime::check_windows_imports,
    ),
    (
        "release-notes",
        "write release notes, decide nightlies, and run the changelog gate",
        release_notes::main,
    ),
    (
        "prune-snapshots",
        "delete old 2.0 tester snapshot releases, keeping the newest few",
        prune_snapshots::main,
    ),
    (
        "translation-kit",
        "zip lang/ as the translator's kit release download",
        translation_kit::main,
    ),
    (
        "version",
        "print the project version (--release-line drops a .devN suffix)",
        release::version_main,
    ),
    (
        "agent-script",
        "run a batched JSON script against `freightfate --agent-server` in one command",
        agent_script::main,
    ),
    (
        "test-targets",
        "check that every crate's integration tests stay in one test binary",
        check_test_targets::main,
    ),
    (
        "screen-names",
        "check that every game screen has a unique *State name and non-empty static title",
        check_screen_names::main,
    ),
    (
        "l10n-extract",
        "rebuild lang/freight-fate.pot and every language file (--check: fail if stale)",
        l10n::extract::main,
    ),
    (
        "l10n-check",
        "check every language file for mistakes the game cannot fix (--stats)",
        l10n::check::main,
    ),
    #[cfg(feature = "world")]
    (
        "l10n-diff",
        "translate the tests' English lines with lang/ at --base and now, list what changed",
        l10n::diff::main,
    ),
    (
        "fold-community-stations",
        "copy the accepted community radio stations into data/radio_community.json",
        radio::fold_community::main,
    ),
    #[cfg(feature = "world")]
    (
        "import-canada-stations",
        "build data/radio_imported_canada.json from Radio Browser and ISED (--fetch, --check)",
        radio::import_canada::main,
    ),
    (
        "check-radio-streams",
        "probe every real stream on the dial and write the health report",
        radio::check_streams::main,
    ),
    (
        "audit-radio-streams",
        "listen to every stream: answer, station identity, dead air (needs curl and ffmpeg)",
        radio::audit_streams::main,
    ),
    (
        "playtest-watch",
        "watch a live manual playtest's log and report what is worth interrupting for",
        playtest_watch::main,
    ),
    #[cfg(feature = "world")]
    (
        "prepare-hearken-snapshot",
        "stage and verify local inputs for a Hearken snapshot",
        release::prepare_hearken_snapshot,
    ),
    #[cfg(feature = "world")]
    (
        "verify-hearken-snapshot",
        "check an extracted Windows snapshot against the reviewed packs",
        release::verify_hearken_snapshot,
    ),
    #[cfg(feature = "world")]
    (
        "prepare-hearken-alpha",
        "legacy alias for prepare-hearken-snapshot",
        release::prepare_hearken_snapshot,
    ),
    #[cfg(feature = "world")]
    (
        "verify-hearken-alpha",
        "legacy alias for verify-hearken-snapshot",
        release::verify_hearken_snapshot,
    ),
    (
        "fetch-sounds-pack",
        "fetch and verify the pinned sound effects for source builds and tests",
        release::packs::fetch_effects,
    ),
    (
        "fetch-music-pack",
        "fetch and verify the pinned music pack for source builds and tests",
        release::packs::fetch_music,
    ),
    #[cfg(feature = "world")]
    (
        "pack-sounds",
        "pack assets/sounds into the masked sounds.pak and music.pak",
        pack_sounds::main,
    ),
    #[cfg(feature = "world")]
    (
        "pack-radio-rap",
        "build radio-rap.pak from a folder of clips and assets/radio-rap/tracks.json",
        pack_radio_rap::main,
    ),
    #[cfg(feature = "world")]
    (
        "split-music-pack",
        "cut the 2.0 music pack into music.pak and the station packs (build/radio-packs/)",
        radio_packs::split_main,
    ),
    #[cfg(feature = "world")]
    (
        "fetch-radio-packs",
        "download every pinned radio station pack into assets/",
        radio_packs::fetch_main,
    ),
    #[cfg(feature = "world")]
    (
        "verify-radio-packs",
        "download every pinned radio station pack and check its digest and clips (--published: sizes only)",
        radio_packs::verify_main,
    ),
    #[cfg(feature = "world")]
    (
        "index-world",
        "regenerate data/world_data/ from data/world_source/ (--check: verify in sync)",
        world::index::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-speed-limits",
        "re-read the map's posted speed limits from Geofabrik OpenStreetMap extracts",
        world::osm::main,
    ),
    #[cfg(feature = "world")]
    (
        "speed-limit-corrections",
        "apply the checked speed limit corrections ledger to the map (--write, --check)",
        world::corrections::main,
    ),
    #[cfg(feature = "world")]
    (
        "exit-sign-corrections",
        "apply the checked exit sign corrections ledger to the map (--write, --check)",
        world::layers::exit_signs::main,
    ),
    #[cfg(feature = "world")]
    (
        "exit-keep-corrections",
        "put back the old exit records the kept exits ledger holds (--write, --check)",
        world::layers::exits_kept::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-refresh",
        "re-read the monthly OpenStreetMap layers from one cut, keep the pins, and gate the result",
        world::refresh::main,
    ),
    #[cfg(feature = "world")]
    (
        "census-counties",
        "write the county each stretch of every leg runs through, from Census county lines",
        world::counties::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-exits",
        "re-read the map's exits and their ramps from an OpenStreetMap extract",
        world::osm::exits::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-lanes",
        "re-read every leg's lane counts from an OpenStreetMap extract",
        world::layers::lanes::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-lanes-audit",
        "write every lane sample with the road ways beside it, to trace a lane reading to its way",
        world::layers::lanes_audit::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-restrictions",
        "re-read the low bridges and weight limits along every leg from an OpenStreetMap extract",
        world::layers::restrictions::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-landmarks",
        "re-place the parks, forests, passes and museums along every leg",
        world::layers::landmarks::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-water",
        "place every river, lake, reservoir and bay each leg crosses, named by its kind",
        world::layers::water::main,
    ),
    #[cfg(feature = "world")]
    (
        "rail-layer",
        "attach the railways each leg meets (crossings, bridges over and under, track beside) from a rail export",
        world::rail::layer::main,
    ),
    #[cfg(feature = "world")]
    (
        "rail-locomotive-copy",
        "store the squares of Locomotive's rail export the map uses, trimmed to the legs",
        world::rail::loco_copy::main,
    ),
    #[cfg(feature = "world")]
    (
        "rail-export-sample",
        "build a small real rail export for some states from the federal crossing and rail line layers",
        world::rail::sample::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-villages",
        "re-place the towns and villages every leg passes (run after osm-landmarks)",
        world::layers::villages::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-bridges",
        "place the named bridges every leg drives over, with their real span, from OpenStreetMap",
        world::layers::bridges::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-exit-routes",
        "name the Canadian roads exits sign by bare number (Route 255, Highway 8), from OpenStreetMap",
        world::layers::exit_routes::main,
    ),
    #[cfg(feature = "world")]
    (
        "facility-endpoints",
        "match each freight facility to a real OpenStreetMap site (dry run unless --write)",
        world::facilities::endpoints::main,
    ),
    #[cfg(feature = "world")]
    (
        "local-approaches",
        "name the nearest road to each curated facility, or a generated context for stand-ins (dry run unless --write)",
        world::facilities::local_approaches::main,
    ),
    #[cfg(feature = "world")]
    (
        "local-geometry",
        "turn each facility approach into a local geometry row, no OpenStreetMap (dry run unless --write)",
        world::facilities::local_geometry::main,
    ),
    #[cfg(feature = "world")]
    (
        "facility-approaches",
        "write each facility's street chain or a labelled fallback row (dry run unless --write)",
        world::facilities::approaches::main,
    ),
    #[cfg(feature = "world")]
    (
        "facility-limit-merge",
        "put re-annotated street limits on the stored facility chains, moving none (dry run unless --write)",
        world::facilities::limit_merge::main,
    ),
    #[cfg(feature = "world")]
    (
        "facility-wheel-seconds",
        "price each stored facility street chain in seconds at the wheel (read only)",
        world::facilities::wheel_seconds::main,
    ),
    #[cfg(feature = "world")]
    (
        "osm-stops",
        "list stop leads near a leg from OpenStreetMap, or place a curated stop list on the legs",
        world::layers::stops::main,
    ),
    #[cfg(feature = "world")]
    (
        "hpms-traffic",
        "re-read every leg's traffic volumes and lane count from FHWA HPMS",
        world::layers::hpms::traffic::main,
    ),
    #[cfg(feature = "world")]
    (
        "dem-profile",
        "read Canadian and Alaska ground profiles from NRCan MRDEM and USGS 3DEP and compare the stored grades",
        world::dem::main,
    ),
    #[cfg(feature = "world")]
    (
        "dem-terrain",
        "class Canadian legs' terrain from elevation-model relief, calibrated on HPMS (dry run unless --write)",
        world::dem::terrain::main,
    ),
    #[cfg(feature = "world")]
    (
        "ca-traffic",
        "read Canadian legs' traffic volumes from the provinces' count tables",
        world::layers::ca_traffic::main,
    ),
    #[cfg(feature = "world")]
    (
        "leg-lanes",
        "derive Canadian and Alaska legs' lanes and divided from their lane record",
        world::layers::leg_lanes::main,
    ),
    #[cfg(feature = "world")]
    (
        "hpms-terrain",
        "re-read every leg's terrain class from FHWA HPMS",
        world::layers::hpms::terrain::main,
    ),
    #[cfg(feature = "world")]
    (
        "hpms-pavement",
        "re-read every leg's surface type, bridges and tunnels from FHWA HPMS",
        world::layers::hpms::pavement::main,
    ),
    #[cfg(feature = "world")]
    (
        "bake-billboards",
        "place an approved sign sheet's billboards on the legs, checking sign law and spacing",
        world::billboards::main,
    ),
    #[cfg(feature = "world")]
    (
        "nbi-decks",
        "read every bridge's deck from the National Bridge Inventory (after hpms-pavement)",
        world::layers::nbi::main,
    ),
    #[cfg(feature = "world")]
    (
        "audit-routes",
        "list where legs leave the road they are named for, from an OpenStreetMap extract (dry run)",
        world::reroute::audit::main,
    ),
    #[cfg(feature = "world")]
    (
        "reroute-leg",
        "put a leg on the road a loaded truck takes, from the Valhalla truck router",
        world::reroute::leg_main,
    ),
    #[cfg(feature = "world")]
    (
        "reroute-enrich",
        "rebuild a rerouted leg's curves, grades, state lines, exits and limits",
        world::reroute::enrich_main,
    ),
];

fn usage() -> String {
    let width = COMMANDS.iter().map(|(n, _, _)| n.len()).max().unwrap_or(0);
    let mut out = String::from("usage: cargo tools <command> [options]\n\ncommands:\n");
    for (name, about, _) in COMMANDS {
        out.push_str(&format!("  {name:width$}  {about}\n"));
    }
    out
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, rest)) = argv.split_first() else {
        eprint!("{}", usage());
        std::process::exit(2);
    };
    if matches!(name.as_str(), "help" | "--help" | "-h") {
        print!("{}", usage());
        return;
    }
    let Some((_, _, run)) = COMMANDS.iter().find(|(n, _, _)| n == name) else {
        eprintln!("unknown command {name:?}");
        eprint!("{}", usage());
        std::process::exit(2);
    };
    match run(rest) {
        Ok(code) => std::process::exit(code),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}
