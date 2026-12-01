# Canadian Facility Streets Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port the deleted Python facility street pipeline into `cargo tools` and use it to give
the 150 Canadian cities real facility endpoints, local approaches and turn-by-turn street chains.

**Architecture:** Four commands under a new `crates/ff-tools/src/world/facilities/` module, one
per stage (endpoints, local approaches, local geometry, facility approaches). They read one
country-wide extract through a box-clipped streaming reader, list targets through ff-core's
`World`, and merge into the existing `data/*.json` files, leaving every row outside the batch
byte for byte. Two PRs against `feat/career-2.0`:
- PR 1 (Tasks 1 to 8): endpoints, local approaches and geometry, plus fallback approach rows.
- PR 2 (Tasks 9 to 13): the router, town judge, yard roads and street chains.

**Tech Stack:** Rust (pinned toolchain), `osmpbf` 0.3 + `rayon` (already in ff-tools behind the
`world` feature), `regex`, `crate::pyjson`, `ff_core::pyfmt::round_py_n`, ff-core `World`.

**Spec:** No separate spec. The behaviour spec is the deleted Python (`git show
a62d3e33^:tools/<file>`: `build_facility_endpoints.py`, `facility_endpoint_match.py`,
`facility_endpoint_screen.py`, `build_local_approaches.py`, `build_local_geometry.py`,
`build_facility_approaches.py`, `street_chain.py`, `yard_roads.py`, and their tests). During the
port it was summarised stage by stage in working notes kept outside the repo; "notes section N"
below refers to those, and the Python they summarise is the authority. Where this plan and the
Python disagree on purpose, the plan says so.

## Global Constraints

- Branch `data/canada-facility-approaches`, worked in a `feat/career-2.0` worktree.
  Push to `fork` after each task. PRs target `feat/career-2.0`.
- Keep every file at or under 1000 lines. Matcher tables, router and street chain get their own files.
- Commands are dry runs by default and save only with `--write`. They take a repeatable `--pbf`
  and `--extract-date YYYY-MM-DD`, falling back to `pbf::extract_date`.
- Output is `pyjson::dumps(&v, &Options::indent(2).sorted())` plus `"\n"`.
  `facility_endpoints.json` gets one accepted reformat diff on its first rewrite; say so in the PR.
- A batch only owns rows whose city is in its `--country CA` / `--province ON;QC` selection.
  Every other row stays identical, and `coverage` is recomputed over the whole merged file.
- Row `state` is the full province name ("Ontario"), taken from `World` `City.state`.
  Row `city` is the underscore key. Facility ids come from `World`, never re-derived.
- Bare `maxspeed` numbers in Canada are km/h: use `osm::bake::parse_maxspeed_in(raw, bare_kmh)`.
- No raw OSM text in any spoken field (`osm_id`, `amenity=`, `highway=`, `operator=`, `node/`,
  `way/`, `relation/`, `source_ref`). An unnamed road is "a service road" or "a side street",
  never "unnamed public road".
- Every value is labelled read, derived or assumed. Screens label refusals and never delete rows.
- Keep the owner rulings listed in the notes 6, with their constants
  copied verbatim:
  - the yard-road rule and `MAX_YARD_STRETCH_MI` 1.0;
  - a representative facility gets a generated road, never a real one;
  - a truck sign demotes a chain, while a gate only refuses new ones;
  - turn angles are read;
  - the last 8 segments are kept.
- `EARTH_RADIUS_MI = 3958.7613` and the 1.25 detour factor everywhere, for parity.
- Gates are run separately: `cargo fmt --all --check`; `cargo clippy --all-targets --locked -- -D warnings`;
  `cargo test -p ff-tools`; `cargo test -p ff-core -p freight-fate` (or `cargo test-all` before a PR);
  the adversarial battery for PR 2.
- Only one test run at a time. Never pipe a test run to `tail`: redirect to a file and read the count.
- Commit messages: tool-only commits carry `[skip changelog]`. Data commits get a CHANGELOG bullet
  under `## Unreleased` (see the `writing-changelog-entries` skill).
- No accessibility or audio marketing language anywhere (CLAUDE.md).

## Decisions for Josh (ask in the PR 1 description; do not block on them)

1. **Curated pins.** The 259 curated Canadian sites already carry an OSM-read pin, and Python
   would re-match them to the nearest candidate. The plan ports that as is. A "the curated pin
   is the endpoint" path is a follow-up if he wants it.
2. **French and Canadian matcher vocabulary** (entrepôt, usine, Loblaw, Sobeys, Canada Post;
   "metro" currently vetoed as passenger rail). The plan ports the matcher verbatim, reports the
   Quebec fallback ratio, and leaves the extension as an unchecked roadmap bullet.
3. **Town boundaries.** StatCan 2021 Population Centres stand in for US Census urban areas (PR 2).

## Review Focus

1. **A Canada run rewrites US rows.** Expect US rows to stay identical. Tests: Task 1
   `merge_keeps_foreign_rows_identical`, and Task 8's byte-identical check on non-Canadian keys.
2. **A km/h posting read as mph.** Expect 50 km/h to come out as 30 mph. Tests: Task 12
   `canadian_bare_maxspeed_is_kmh`; Task 5 never reads speeds.
3. **A border city matched across the river** (Windsor to a Detroit warehouse). Expect the
   object to be refused. Test: Task 4 `windsor_refuses_a_detroit_candidate`.
4. **A chain keyed to a ramp terminal that no longer exists.** Expect every `terminal_node`
   to be a current interchange terminal. Test: Task 13 `every_exit_chain_terminal_is_current`.
5. **A Quebec facility whose French name misses every rule.** Expect a labelled fallback, never
   a wrong match. Test: Task 3 `french_warehouse_name_is_not_a_wrong_type`, plus the reported
   ratio in Task 8.

---

## PR 1: endpoints and approaches

### Task 1: Shared facility module

**Files:**
- Create: `crates/ff-tools/src/world/facilities/mod.rs` (module docs, `pub mod` lines)
- Create: `crates/ff-tools/src/world/facilities/common.rs`
- Modify: `crates/ff-tools/src/world/mod.rs` (add `pub mod facilities;`)

**Interfaces:**
- Produces:
  - `pub const EARTH_RADIUS_MI: f64 = 3958.7613;`
  - `pub fn haversine_mi(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64`
  - `pub const RAW_MARKERS: &[&str]` (the seven markers);
    `pub fn clean_text(s: &str) -> String` (collapses whitespace, gives "" if any marker is present)
  - `pub struct Target { pub facility_id: String, pub city: String, pub state: String, pub country: String, pub name: String, pub facility_type: String, pub lat: f64, pub lon: f64, pub city_lat: f64, pub city_lon: f64, pub estimated: bool }`
  - `pub fn targets(world: &World, sel: &Selection) -> Vec<Target>`, sorted by facility_id
  - `pub struct Selection { pub countries: Vec<String>, pub provinces: Vec<String>, pub only_ids: Vec<String> }`
    with `pub fn owns_city(&self, world: &World, city: &str) -> bool`
  - `pub fn merge_rows(existing: &pyjson::Object, fresh: Vec<(String, pyjson::Value)>, owned: impl Fn(&str, &pyjson::Value) -> bool) -> pyjson::Object`.
    It drops owned keys that are not in `fresh`, inserts the fresh rows and keeps the rest untouched.
  - `pub fn write_payload(path: &Path, v: &pyjson::Value) -> Result<()>`

- [ ] **Step 1: Write the failing tests** in `common.rs` `#[cfg(test)]`:
  - `haversine_matches_python`: Toronto (43.6532, -79.3832) to Hamilton (43.2557, -79.8711)
    equals, to 6 dp, the value the Python formula gives (compute it once and paste the literal).
  - `clean_text_drops_raw_markers`: `"way/123 Depot"` gives `""`, and `"  ACME   Freight "` gives `"ACME Freight"`.
  - `merge_keeps_foreign_rows_identical`: existing `{us_row, ca_old}`, fresh `{ca_new}`, owned = key
    contains `-ca:`. The result has `us_row` equal (by Value) to the input, `ca_new` present and `ca_old` gone.
  - `targets_list_template_facilities`: load the real world (`World::load_from_json(data)`).
    `targets(.., CA)` is non-empty, includes ids starting `toronto-on-ca:`, every `state` is a full
    province name (no two-letter codes), and the count is at least 259.
- [ ] **Step 2: Run them and confirm they fail.**
  `cargo test -p ff-tools facilities::common > %TEMP%\t.txt 2>&1` and read the file. Expect a compile failure.
- [ ] **Step 3: Implement.** `estimated` = the location is a template, or its source_note
  contains "representative" (case-insensitive), matching Python `snap_roads`. Read the lat/lon
  the way `stable_facility_id` consumers do (ff-core `data/world_local_data.rs`).
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit** `feat(tools): shared facility pipeline helpers [skip changelog]`, then push to `fork`.

### Task 2: Box-clipped OSM reader

**Files:**
- Create: `crates/ff-tools/src/world/facilities/clip.rs`
- Modify: `crates/ff-tools/src/world/osm/pbf.rs` only if `each_block` needs `pub(crate)`
  widening (it is `pub(crate)` already).

**Interfaces:**
- Consumes: `osm::pbf::each_block`, and the `nodes_where` pattern from `reroute/roads.rs`
  (lift it into `clip.rs`; do not change `roads.rs`).
- Produces:
  - `pub struct BBox { pub s: f64, pub w: f64, pub n: f64, pub e: f64 }` with
    `pub fn around(lat, lon, pad_mi) -> BBox` (lon pad = pad / max(20, 69 cos lat)) and
    `contains(lat, lon)`
  - `pub struct Clip { pub nodes: HashMap<i64,(f64,f64)>, pub node_tags: HashMap<i64, Vec<(String,String)>>, pub ways: Vec<ClipWay> }`;
    `pub struct ClipWay { pub id: i64, pub tags: Vec<(String,String)>, pub refs: Vec<i64> }`,
    with refs filtered to kept nodes in order
  - `pub fn read_clip(paths: &[PathBuf], boxes: &[BBox], way_keep: &(dyn Fn(&[(&str,&str)]) -> bool + Sync), node_tag_keep: &(dyn Fn(&[(&str,&str)]) -> bool + Sync)) -> Result<Clip>`
  - `pub fn read_object_tags(paths: &[PathBuf], refs: &[String]) -> Result<HashMap<String, Vec<(String,String)>>>`,
    where refs are like `"way/250703832"`
  - `pub fn border_segments(paths: &[PathBuf], near: &[(f64,f64,f64)]) -> Result<Vec<[(f64,f64);2]>>`
    (admin_level=2 boundary ways within the given (lat, lon, reach_mi))
  - `pub fn way_centroid(clip: &Clip, w: &ClipWay) -> Option<(f64,f64)>` (plain mean of resolved nodes)

- [ ] **Step 1: Write the failing tests** (pure, with hand-built structs; no PBF fixture):
  - `bbox_pad_uses_the_python_lon_floor`: at lat 80, the lon pad uses 20 mi/deg, not 69 cos 80.
  - `way_refs_keep_order_and_drop_outside_nodes`: build `Clip.nodes` with 3 of 5 refs and run
    the ref-filter helper. Refs stay in order with the 2 outside nodes dropped.
  - `centroid_is_plain_mean`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
  - Pass 1 (dense and plain nodes): keep a node if any box contains it (use a 0.1 degree grid
    of box indices for the lookup). Keep its tags if `node_tag_keep`.
  - Pass 2: keep ways passing `way_keep` that touch at least one kept node.
  - Border: a relation pass collecting the member way ids of `admin_level=2` +
    `boundary=administrative`, then a way pass, then a node pass over only those ids (sorted
    `Vec` + `binary_search`, as in `features.rs`).
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Smoke run on the real file**, timed and backgrounded. Use a throwaway
  `#[ignore]` test or a `--dry-run` from Task 4 over one box around Toronto. Record the node
  count, the way count and the seconds in the commit message.
- [ ] **Step 6: Commit** `feat(tools): box-clipped OSM reader for facility streets [skip changelog]`, then push.

### Task 3: Endpoint screen and matcher (verbatim port)

**Files:**
- Create: `crates/ff-tools/src/world/facilities/screen.rs` (from `facility_endpoint_screen.py`)
- Create: `crates/ff-tools/src/world/facilities/matcher.rs` (from `facility_endpoint_match.py`;
  regex tables in `matcher_tables.rs` if the file passes 1000 lines)

**Interfaces:**
- Produces:
  - `pub fn screen_endpoint(facility_type: &str, name: &str, tags: Option<&[(String,String)]>) -> (bool, String)`
  - `pub struct RoleMatch { pub tier: u8, pub reason: String, pub kind: &'static str }`
    (`kind` is "assumed" iff tier == 1, otherwise "read")
  - `pub fn match_roles(tags: &[(String,String)], name: &str) -> BTreeMap<String, RoleMatch>`
  - `pub const TARGET_FACILITY_TYPES: &[&str]` (28), `HIGH_CONFIDENCE_TYPES`, `NAME_MATCHED_TYPES`
  - `pub const SCREEN_REFUSAL_PREFIX: &str`, `MATCHER_REFUSAL`, `BORDER_REFUSAL` (verbatim sentences)

- [ ] **Step 1: Port the Python tests as failing Rust tests.** The names and cases are listed in
  the notes 8, under test_facility_endpoint_match and
  test_facility_approaches `endpoint_screen_reads_the_object`. Copy each input tag set and each
  expected role, tier or sentence verbatim from the Python tests. Add:
  - `french_warehouse_name_is_not_a_wrong_type`: tags `{building: warehouse}` and the name
    "Entrepôt Laval". The result contains no role other than warehouse/dry_warehouse-family roles
    the tag alone allows, and nothing at tier 3.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Copy every regex and set verbatim from
  `facility_endpoint_match.py` lines 313-520. Python `re` with `\b` and Rust `regex` agree
  (both Unicode). Use `(?i)` where Python lowercases.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit** `feat(tools): port the facility endpoint screen and matcher [skip changelog]`, then push.

### Task 4: `facility-endpoints` command

**Files:**
- Create: `crates/ff-tools/src/world/facilities/endpoints.rs`
- Modify: `crates/ff-tools/src/main.rs` (`COMMANDS` entry, `#[cfg(feature = "world")]`)

**Interfaces:**
- Consumes: Tasks 1 to 3.
- Produces:
  - `pub fn main(argv: &[String]) -> Result<i32>`, with
    `cargo tools facility-endpoints --pbf PATH --country CA [--province ON;QC] [--radius-mi 6.4] [--accessed YYYY-MM-DD] [--write]`
  - `pub fn crosses_border(anchor: (f64,f64), obj: (f64,f64), segs: &[[(f64,f64);2]]) -> bool`
  - `pub fn assign(city_targets: &[Target], cands: &[Candidate], radius_mi: f64) -> Vec<(String, Option<usize>)>`
    (greedy, most constrained first, rank `(-tier, dist, name)`)
  - `pub fn endpoint_coverage(rows: &pyjson::Object) -> pyjson::Value`

- [ ] **Step 1: Write the failing tests.**
  - `classifies_a_lakefront_warehouse`: from Python `classifies_tiny_osm_fixture`, with hand-built
    candidates. The row is sourced, `approach_road == "local facility access road"`,
    `endpoint_screen == "passed"` and `match_kind == "read"`.
  - `no_candidate_is_a_labelled_fallback`: the reason starts "No high-confidence source-backed OSM
    facility endpoint found within 6.4 miles", and `approach_miles == 0.0`.
  - `windsor_refuses_a_detroit_candidate`: the anchor is Windsor (42.3149, -83.0364), the
    candidate is at (42.3314, -83.0458), and the border segment runs along the Detroit River
    (42.33, -83.07) to (42.30, -82.98). `crosses_border` is true and the row is a fallback.
  - `most_constrained_target_picks_first`: two targets, one with a single candidate. Each ends
    up with a distinct candidate.
  - `approach_miles_clamps`: 0.5 mi straight gives 2.1; 40 mi gives 35.0.
  - `coverage_adds_up`: `source_backed + fallback == facilities`, and `screen.not_screened == 0`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement**, following the notes 3.
  - Records match the "Sourced record" and fallback shapes there exactly.
  - Source wording: `"... from a local OpenStreetMap extract for {city}, {province}; ..."`, and
    `generated.family` names the Geofabrik Canada extract.
  - The merge is "keep every non-owned row; for owned cities, rebuild" (Canada has no prior rows),
    via `merge_rows`.
  - `sources[]` gets one entry per selected province pointing at the same file.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Dry run on Ontario.** Run (backgrounded)
  `cargo tools facility-endpoints --pbf <extracts>/canada-latest.osm.pbf --country CA --province ON`
  and read the printed coverage: sourced, fallback, screen passed or refused, trade_assumed.
  Paste it into the commit message.
- [ ] **Step 6: Commit** `feat(tools): facility-endpoints command [skip changelog]`, then push.

### Task 5: `local-approaches` command

**Files:**
- Create: `crates/ff-tools/src/world/facilities/local_approaches.rs`
- Modify: `crates/ff-tools/src/main.rs`; `crates/ff-core/tests/it/data_local_approaches.rs`
  (count pins, in Task 8)

**Interfaces:**
- Consumes: Tasks 1 and 2 (`read_clip` with `highway` ways, box = pin + 1.25 mi, for non-estimated targets only).
- Produces:
  - `pub fn main(argv) -> Result<i32>`, with `cargo tools local-approaches --pbf PATH --country CA [--province ..] [--write]`
  - `pub fn road_label_b(tags: &[(String,String)]) -> Option<String>` (stage B's own rule: motorway allowed, no `_link`; see notes section 4)
  - `pub fn representative_record(t: &Target) -> pyjson::Value`; `pub fn snapped_record(t: &Target, road: &str, dist_mi: f64) -> pyjson::Value`

- [ ] **Step 1: Write the failing tests.**
  - `estimated_target_never_reads_osm`: the road is "a service road", source_type is
    `representative_target_generated_context`, estimated and fallback are true, and
    `approach_miles = round1(clamp(straight*1.25+0.5, 2.1, 35))`.
  - `snap_prefers_named_street_over_service`.
  - `name_and_ref_written_even_when_equal` (stage B's quirk, kept for parity).
  - `beyond_1_25_mi_is_fallback_context`.
  - `city_service_rows_untouched`: a merge with an existing `city_service:` row keeps it identical.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement** per notes section 4. `turn_segments` are the two Python sentences.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit** `feat(tools): local-approaches command [skip changelog]`, then push.

### Task 6: `local-geometry` command (facility rows only)

**Files:**
- Create: `crates/ff-tools/src/world/facilities/local_geometry.rs`
- Modify: `crates/ff-tools/src/main.rs`

**Interfaces:**
- Consumes: `data/local_approaches.json` (Task 5 output). No OSM.
- Produces: `pub fn main(argv) -> Result<i32>`, with `cargo tools local-geometry --country CA [--province ..] [--write]`;
  `pub fn facility_geometry(b_row: &pyjson::Value, t: &Target) -> pyjson::Value`.
  City-service routing is out of scope: the command refuses `--city-services`, and the module doc says so.

- [ ] **Step 1: Write the failing tests.**
  - `facility_row_is_a_transform_of_b`: one segment `{road: B.road, miles: round2(max(B.miles, 0.4)), cue: "Use {road} for the local approach.", speed_mph: 25.0, turn_deg: 0.0}`,
    `turn_level: false`, `source_type: "nearest_road_context"`, plus the fallback_reason and final_hint sentences verbatim.
  - `missing_b_row_is_skipped_with_warning`.
  - `routing_decision_text_survives` (the generated text keeps "OpenRouteService driving-hgv").
- [ ] **Step 2 to 4:** run them failing, implement, then run them passing.
- [ ] **Step 5: Commit** `feat(tools): local-geometry command for facility rows [skip changelog]`, then push.

### Task 7: `facility-approaches` command, fallback rows and merge

**Files:**
- Create: `crates/ff-tools/src/world/facilities/approaches.rs` (targets, records, merge, write guard, coverage, CLI)
- Modify: `crates/ff-tools/src/main.rs`

**Interfaces:**
- Consumes: Tasks 1, 3 and 4; A and B rows from disk.
- Produces:
  - `pub fn main(argv) -> Result<i32>`, with
    `cargo tools facility-approaches --pbf PATH --country CA [--province ..] [--max-route-mi 18] [--only-ids a;b] [--no-route] [--write]`
  - `pub trait Router { fn route(&self, t: &ApproachTarget) -> RouteOutcome; }`, plus
    `pub struct NoRouter;` returning `RouteOutcome::NotAttempted` (PR 2 adds the real one)
  - `pub enum RouteOutcome { NotAttempted, Failed(RouteFailure), Chain(Chain) }` and
    `pub enum RouteFailure { NoStartRoad, NoTargetRoad, TerminalOffGraph, OverBudget, TruckBanned, Gated, Disconnected, BeyondRouteLimit, YardTooLong, ScreenRefused(String) }`
    with `fn code(&self) -> &'static str` (the Python strings)
  - `pub fn approach_record(t: &ApproachTarget, outcome: &RouteOutcome) -> pyjson::Value`
  - `pub fn merge_existing(old: &pyjson::Object, fresh: ..., owned: ...) -> (pyjson::Object, MergeSummary)` (notes 5.6)
  - `pub fn shared_turn_level_guard(old, merged) -> Result<()>` (refuses to write if any shared facility loses `turn_level`)
  - `pub fn approach_coverage(rows) -> pyjson::Value`

- [ ] **Step 1: Write the failing tests.**
  - `not_attempted_is_a_fallback_with_its_reason`: source_type is `facility_approach_fallback`,
    `total_miles == B.approach_miles`, and the fallback segment is "Use {road} for the facility approach.".
    The reason sentence for a source-backed endpoint that is not routed reads
    "Source-backed endpoint is outside this road-snap batch." ("Midwest" dropped).
  - `representative_endpoint_reason_wins_over_batch`.
  - `merge_keeps_old_turn_level_when_fresh_fails` and `truck_banned_demotes`, ported from the
    Python merge tests.
  - `write_guard_refuses_lost_turn_level`.
  - `coverage_matches_endpoint_coverage`: facilities, source_backed_endpoints and
    representative_fallback agree with Task 4's coverage on the same world.
- [ ] **Step 2 to 4:** run them failing, implement, then run them passing.
- [ ] **Step 5: Commit** `feat(tools): facility-approaches command with fallback rows [skip changelog]`, then push.

### Task 8: Canada data run, PR 1

**Files:**
- Modify: `data/facility_endpoints.json`, `data/local_approaches.json`, `data/local_geometry.json`, `data/facility_approaches.json`
- Modify: `crates/ff-core/tests/it/data_local_approaches.rs`, `data_local_geometry.rs` (count pins)
- Modify: `CHANGELOG.md`, `ROADMAP.md`
- Re-bake: `dist/freight_fate/data/world.ffdata` if it is tracked on this branch (check `git ls-files dist data/baked`)

- [ ] **Step 1: Run A, B, C and D (`--no-route`) with `--country CA --write`**, in that order and backgrounded.
- [ ] **Step 2: Check that non-Canadian rows are unchanged.**
  A Python one-off in the scratchpad compares each file's non-`-ca:` / non-`_ca` keys before and
  after with `json.load`. Expect zero differences, apart from the facility_endpoints reformat
  (compare by value, not bytes).
- [ ] **Step 3: Update the count pins** to the new totals, with a comment saying Canada added N.
- [ ] **Step 4: Re-bake** with `cargo run -p ff-core --bin ff-bake -- --data-dir data --out <tracked path>`,
  then the same command with `--check`.
- [ ] **Step 5: Tests.** Run the `test-runner` agent on `cargo test -p ff-core data_` and then
  `cargo test-all`. Expect a pass.
- [ ] **Step 6: Report the Quebec fallback ratio against Ontario's** in the PR body (Josh decision 2).
- [ ] **Step 7: CHANGELOG** (`### Changed` under Unreleased), e.g. "**Canadian freight sites
  now sit at real addresses.** Pickups and deliveries in Canada lead to the actual warehouse or
  yard when the map knows it." Run it through the skill. **ROADMAP:** reword line 130 to say
  endpoints and approaches landed, chains pending. Add unchecked bullets for decisions 1 and 2.
- [ ] **Step 8: Agent-server check** (close any running game first). Rebuild the release
  binary, then `scenario` a Toronto career and accept a load. Confirm the delivery approach miles
  and road come from the new rows, and paste the line heard.
- [ ] **Step 9: Commit** `data: Canadian facility endpoints and approaches (2.0)`, push, and open
  PR 1 against `feat/career-2.0` using the template sections and the decisions list.

---

## PR 2: street chains

### Task 9: Town judge from StatCan population centres

**Prerequisite:** download StatCan 2021 Population Centres boundary file
`lpc_000a21a_e.zip` (the digital file; done 2026-11-30, in `E:\osm\statcan`) into `<extracts>/statcan/` (ask first; do not fetch from the tool).

**Files:**
- Create: `crates/ff-tools/src/world/facilities/town.rs` (SHP polygon reader, inverse Lambert
  conformal conic for EPSG:3347, grid index, `TownJudge`)

**Interfaces:**
- Consumes: `radio/dbf.rs` for the attribute table.
- Produces:
  - `pub trait TownJudge { fn in_town(&self, lat: f64, lon: f64) -> bool; fn source_text(&self) -> &str; }`
  - `pub struct StatCanCentres` with `pub fn load(dir: &Path) -> Result<Self>`, which refuses
    when the files are missing (keep Python's refuse-to-run)
  - `pub fn lcc_3347_to_lonlat(x: f64, y: f64) -> (f64, f64)`. EPSG:3347 uses NAD83 / GRS80
    (a = 6378137, 1/f = 298.257222101), standard parallels 49 and 77, origin lat 63.390675,
    lon -91.866667, false easting 6200000 and false northing 3000000. Check these against the
    `.prj` in the zip and pin what the `.prj` says.

- [ ] **Step 1: Failing tests:** `lcc_round_trip_known_point` (forward then inverse within 1e-6
  deg), `downtown_toronto_is_in_town` (43.6532, -79.3832), and `rural_highway_7_is_not`
  (44.55, -77.60). The latter two are `#[ignore]` unless the files are present.
- [ ] **Step 2 to 4:** run them failing, implement, then run them passing.
- [ ] **Step 5: Commit** `feat(tools): StatCan population-centre town judge [skip changelog]`, then push.

### Task 10: Street router

**Files:**
- Create: `crates/ff-tools/src/world/facilities/router.rs` (graph, `road_label`, Dijkstra, failure diagnosis)
- Create: `crates/ff-tools/src/world/facilities/segments.rs` (`collapse_segments`, same-street merge, turn cues, bearings)

**Interfaces:**
- Consumes: `Clip` (Task 2) and `RouteFailure` (Task 7).
- Produces:
  - `pub struct RouteGraph` with `pub fn build(clip: &Clip, bbox: &BBox, opts: GraphOpts) -> RouteGraph`,
    where `GraphOpts { truck_legal: bool, yard_roads: bool }`
  - `pub fn road_label(tags: &[(String,String)]) -> Option<String>` (stage C/D rule: no motorway;
    links spoken by name only; "{name} ({ref})" unless equal ignoring case; "a service road" / "a side street")
  - `pub fn shortest(g: &RouteGraph, start: Start, end: (f64,f64), budget_mi: f64) -> Result<Vec<Edge>, RouteFailure>`,
    with `pub enum Start { Near(f64,f64), Terminal(i64) }`
  - `pub fn collapse_segments(edges: &[Edge], g: &RouteGraph, max_segments: Option<usize>) -> Vec<Segment>`
  - `pub struct Segment { road, miles, cue, speed_mph, turn_deg }`, with `limit_*` and `controls`
    filled by Task 12

- [ ] **Step 1: Port the failing tests** from `test_facility_approaches.py`:
  - `routes_tiny_facility_fixture`, rebuilt as a hand-made graph;
  - `says_what_an_unnamed_road_is`;
  - `search_budget_follows_the_endpoint` (6.4 to 6.6, floor 3.0);
  - `long_chain_keeps_facility_streets_and_folds_links`, including the road_label table.
  Copy the expected strings verbatim.
- [ ] **Step 2 to 4:** run them failing, implement (Dijkstra over `HashMap<i64, Vec<Edge>>` with
  `BinaryHeap`; constants from notes section 6), then run them passing.
- [ ] **Step 5: Commit** `feat(tools): street router for facility chains [skip changelog]`, then push.

### Task 11: Yard roads

**Files:**
- Create: `crates/ff-tools/src/world/facilities/yard_roads.rs`

**Interfaces:**
- Produces: `pub fn is_yard_road(tags) -> bool`, `pub fn bans_trucks(tags) -> bool`,
  `pub fn is_blocking_barrier(tags) -> bool`, and
  `pub fn yard_road_path(g: &RouteGraph, start: Start, end: i64) -> Option<Vec<Edge>>`
  (notes section 4, `yard_road_path`).

- [ ] **Step 1: Port the ten failing `test_yard_roads.py` cases** (notes section 8).
- [ ] **Step 2 to 4:** run them failing, implement, then run them passing.
- [ ] **Step 5: Commit** `feat(tools): yard-road rule for facility chains [skip changelog]`, then push.

### Task 12: Street detail (controls, limits, driveway, exit terminals)

**Files:**
- Create: `crates/ff-tools/src/world/facilities/street_chain.rs`

**Interfaces:**
- Consumes: Tasks 9 to 11, `data/street_limits.json`, and the world_source legs.
- Produces:
  - `pub fn annotate(segs: &mut [Segment], path: &[Edge], g: &RouteGraph, judge: &dyn TownJudge, limits: &StreetLimits, state: &str) -> StreetCounts`
  - `pub fn exit_terminals(legs: &..) -> HashMap<String, Vec<ExitTerminal>>`,
    `ExitTerminal { node: i64, lat, lon, exit: ExitRef }` (notes 5.2)
  - `pub fn street_coverage(rows) -> pyjson::Value`

- [ ] **Step 1: Port the failing `test_street_chain.py` cases** (notes section 8), skipping the
  chain_match and Census-file ones. Add:
  - `canadian_bare_maxspeed_is_kmh`: `maxspeed=50` on an Ontario street gives `limit_mph == 30.0`
    with `limit_source: read`. Confirm the 5 mph rounding against Python before pinning it; if
    Python kept 31.07 for statutory, statutory stays 31.07.
  - `ontario_town_statutory_is_31_07`, and a rural segment reading the Ontario rural row.
- [ ] **Step 2 to 4:** run them failing, implement, then run them passing.
- [ ] **Step 5: Commit** `feat(tools): street detail for facility chains [skip changelog]`, then push.

### Task 13: Wire the router in, build Canadian chains, PR 2

**Files:**
- Modify: `crates/ff-tools/src/world/facilities/approaches.rs` (`OsmRouter: Router`; exit chains per terminal)
- Modify: `data/facility_approaches.json`, the baked container, `CHANGELOG.md`, `ROADMAP.md`

- [ ] **Step 1: Failing test** `every_exit_chain_terminal_is_current`, in ff-core
  `tests/it/data_facility_approaches.rs`: each Canadian `exit_chains[].terminal_node` equals some
  interchange's `ramp_terminal_node_forward/backward` on a leg touching that city.
- [ ] **Step 2: Implement `OsmRouter`.** It builds one clip for the selected provinces' boxes
  (`GRAPH_PAD_MI` 1.5) and routes the default chain and every exit start
  (`max_segments=None`), with annotate on.
- [ ] **Step 3: Ontario first.** Run `--province ON --write`, backgrounded.
  - Read coverage: turn_level count, failure codes, the corner angle ratio (warn below 50%).
  - Spot-check five chains by reading the segments against a map.
- [ ] **Step 4: Agent-server drive** (close any running game first; rebuild the release binary).
  - Use `scenario` to set Facility streets on and a Toronto start, then `start_at departure`.
  - Listen for "Start on ...", the turn cues, a km/h limit read correctly, and the on-ramp join.
  - Paste the lines heard. Also check that the old 72 km/h stand-in stretch no longer appears out of Kingston.
- [ ] **Step 5: All provinces.** Run `--country CA --write`, re-bake and `--check`, then run the
  `test-runner` agent on `cargo test-all`, then the adversarial battery (backgrounded).
- [ ] **Step 6: CHANGELOG** ("**Canadian cities now have real streets to and from their freight
  sites.** With Facility streets on, you hear the turns and limits from the ramp to the gate.").
  **ROADMAP:** tick line 130 for Canada, leave the 60 US cities open, and add a chain_match
  follow-up bullet.
- [ ] **Step 7: Commit, push, open PR 2** against `feat/career-2.0`, with the checked test plan
  from Step 4.
