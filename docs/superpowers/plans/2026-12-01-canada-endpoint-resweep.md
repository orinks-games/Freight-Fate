# Canadian Endpoint Re-sweep and Matcher Words Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `cargo tools facility-endpoints` re-judges kept rows instead of rebuilding them, the site matcher reads French trade words and Canadian company names, and the Canadian data is re-run so more facilities stand at a real site with a street chain.

**Architecture:** A new pure module, `endpoints_resweep.rs`, takes one city's existing rows, targets, candidates and re-read object tags and returns the city's new rows plus a summary. `endpoints.rs` `main` calls it by default and keeps the present rebuild behind `--rebuild`. The word change is additions to `matcher_tables.rs` only, chosen from an `--unmatched-report` the command writes.

**Tech Stack:** Rust, the `ff-tools` crate (`crates/ff-tools/src/world/facilities/`), `crate::pyjson` for the data files, the Geofabrik Canada extract and StatCan population centres under `E:\osm`.

**Spec:** `docs/superpowers/specs/2026-12-01-canada-endpoint-resweep-design.md`. The Python being ported is `docs/superpowers/plans/research/py/build_facility_endpoints.py`, function `resweep` (lines 617-772), untracked in Daniel's worktree; `docs/superpowers/plans/research/python-pipeline.md` section "Re-sweep merge" summarises it.

## Global Constraints

- Work in `C:\Users\daniel\Documents\Freight-Fate-2.0` on `data/canada-endpoint-resweep`. PR against `feat/career-2.0`.
- Every US row of `data/facility_endpoints.json`, `local_approaches.json`, `local_geometry.json` and `facility_approaches.json` is byte-identical after the data re-run. Existing matcher tests pass unchanged.
- An estimated row is never touched (owner ruling, 2026-09-16).
- A kept row is byte for byte the old row apart from `endpoint_screen` (set to `passed`) and `endpoint_screen_reason` (removed).
- Refusal sentences are `screen::BORDER_REFUSAL` and `screen::MATCHER_REFUSAL`; do not write new ones.
- No word is added without a test naming a real object it matches and one it must not. Canada Post must not match `amenity=post_office`; a Loblaws, Sobeys or Metro shop must not match.
- Files stay at or under 1000 lines. Clippy with `-D warnings`, `cargo fmt --all --check`.
- Tooling-only commits carry `[skip changelog]`. The data commit carries a `CHANGELOG.md` bullet under `## Unreleased` written with the `writing-changelog-entries` skill, and `ROADMAP.md` moves in the same change.
- One test run in flight at a time; never pipe a test run to `tail`; background anything over about 30 seconds.
- Do not commit `docs/superpowers/plans/research/` or `assets/music.pak.bac`.

## Review Focus

1. A selected facility with no row in the file (a facility added to `cities.json` since the last run): it gets a fallback or a sourced row, never silently skipped. Test in Task 2.
2. A kept row's object is also the best candidate for another facility in the city: the other facility must not take it. Test in Task 1 and Task 2.
3. A sourced row whose object is gone from the extract: refused with the screen's "no longer in the local extract" sentence, replaced if a candidate exists. Test in Task 2.
4. A row written before `match_kind` existed (US rows): judged by the screen and border only, never by the matcher. Test in Task 2.
5. Accented and unaccented spellings ("Entrepôt" and "Entrepot"), and a French word inside an English one ("usine" must not match "business"). Test in Task 5.

---

### Task 1: `assign` honours reserved objects

**Files:**
- Modify: `crates/ff-tools/src/world/facilities/endpoints.rs` (`open_candidates`, `assign`, `city_rows`)
- Test: `crates/ff-tools/src/world/facilities/endpoints_tests.rs`

**Interfaces:**
- Produces: `pub fn assign(city_targets: &[Target], cands: &[Candidate], reserved: &HashSet<String>, radius_mi: f64) -> Vec<(String, Option<usize>)>`. `reserved` holds `source_ref` strings; a candidate whose `source_ref` is in it is never open.

- [ ] **Step 1: Write the failing test** `a_reserved_object_is_not_assigned`: two targets of type `warehouse`, one candidate `way/7` in reach of both; with `reserved = {"way/7"}` both picks are `None`; with an empty set exactly one target takes index 0.
- [ ] **Step 2: Run** `cargo test -p ff-tools a_reserved_object_is_not_assigned` and see it fail to compile.
- [ ] **Step 3: Add the parameter.** `open_candidates` also filters `!reserved.contains(&c.source_ref)`. `city_rows` and the existing tests pass `&HashSet::new()`.
- [ ] **Step 4: Run** `cargo test -p ff-tools endpoints` and see every test pass.
- [ ] **Step 5: Commit** `refactor(tools): endpoint assignment honours reserved objects [skip changelog]`.

### Task 2: the per-city re-sweep

**Files:**
- Create: `crates/ff-tools/src/world/facilities/endpoints_resweep.rs`
- Create: `crates/ff-tools/src/world/facilities/endpoints_resweep_tests.rs`
- Modify: `crates/ff-tools/src/world/facilities/mod.rs` (two `mod` lines)
- Modify: `crates/ff-tools/src/world/facilities/endpoints_record.rs` (`sourced_record` gains `replaced: Option<Object>`, inserted as `"replaced"` when present; callers pass `None`)

**Interfaces:**
- Consumes: `assign` from Task 1; `screen::screen_endpoint(facility_type, name, Option<&TagList>) -> (bool, String)`; `matcher::match_roles(&TagList, &str) -> BTreeMap<String, RoleMatch>`; `endpoints::crosses_border`; `endpoints_record::{sourced_record, fallback_record}`.
- Produces:

```rust
/// Counts by outcome label: kept_passing, replaced, filled_fallback,
/// refused_unreplaced, fallback_unfilled, estimated_untouched, trade_assumed.
pub type Summary = BTreeMap<&'static str, i64>;

pub struct CityInput<'a> {
    pub targets: &'a [Target],
    /// Existing rows of this city by facility id; a target with no entry is
    /// treated as an unfilled fallback.
    pub existing: &'a BTreeMap<String, Object>,
    /// Border-screened candidates of this city.
    pub cands: &'a [Candidate],
    /// Re-read tags of the existing rows' objects, by source_ref.
    pub object_tags: &'a HashMap<String, Vec<(String, String)>>,
    pub border: &'a [[(f64, f64); 2]],
    pub radius_mi: f64,
    pub accessed: &'a str,
    /// The extract's file name, for the fallback sentence.
    pub extract: &'a str,
}

/// The city's rows after the re-sweep, in facility id order.
pub fn resweep_city(input: &CityInput, summary: &mut Summary) -> Vec<(String, Value)>;
```

Rules, in the order the Python applies them (`resweep`, lines 669-733):
1. An existing row with `"estimated": true` is returned unchanged; `estimated_untouched`.
2. A row with `"source_backed": true` is accepted when `screen_endpoint(type, endpoint_name, object_tags.get(source_ref))` accepts, and, only if the row has a `match_kind` key, `match_roles(tags, endpoint_name)` still contains the facility type (else `MATCHER_REFUSAL`), and the line from the city anchor (`targets[0].city_lat/lon`) to the row's `lat`/`lon` does not cross `border` (else `BORDER_REFUSAL`). Accepted: reserve its `source_ref`, set `endpoint_screen` to `passed`, remove `endpoint_screen_reason`; `kept_passing`.
3. Every other target is open. `assign(open, cands, &reserved, radius_mi)`.
4. Open with a pick: `sourced_record`, with `replaced = {endpoint_name, reason, accessed}` when the old row was sourced (`replaced`), else `filled_fallback`. A new row whose `match_kind` is `assumed` also counts `trade_assumed`.
5. Open without a pick: a sourced row keeps every field plus `endpoint_screen: refused` and `endpoint_screen_reason` (`refused_unreplaced`); a fallback row is returned unchanged; a target with no row gets `fallback_record` with the same sentence `city_rows` writes (`fallback_unfilled` for both).

- [ ] **Step 1: Write the failing tests** in `endpoints_resweep_tests.rs`, reusing the `tags`, `target`, `cand` helper shapes from `endpoints_tests.rs` (copy them; they are private there). One test per name:
  - `a_passing_row_is_kept_and_its_object_reserved`: existing sourced row on `way/1` with `match_kind`, tags still state the trade, a second target of the same type and no other candidate. The first row equals the old row plus `endpoint_screen: passed`; the second is a fallback; summary `kept_passing == 1`, `fallback_unfilled == 1`.
  - `a_failing_row_with_a_candidate_is_replaced`: existing row on `way/1` whose re-read tags are `amenity=post_office`; candidate `way/2` in reach. New row has `source_ref == "way/2"` and `replaced.endpoint_name` equal to the old name, `replaced.reason` starting with `SCREEN_REFUSAL_PREFIX`, `replaced.accessed == accessed`.
  - `a_failing_row_with_no_candidate_is_refused_in_place`: same row, no candidates. Every old field is unchanged; `endpoint_screen == "refused"`; `endpoint_screen_reason` is set.
  - `a_row_whose_object_is_gone_is_refused`: `object_tags` empty; reason is "The endpoint's source object is no longer in the local extract."
  - `a_row_the_matcher_no_longer_reads_is_refused`: tags pass the screen for the type but `match_roles` does not return it; reason is `MATCHER_REFUSAL`. Build the fixture from a type in `screen::NAME_MATCHED_TYPES` with a name that lacks the trade word.
  - `a_row_without_match_kind_skips_the_matcher`: the same fixture with the `match_kind` key removed is kept.
  - `a_row_across_the_border_is_refused`: one border segment between the anchor and the row; reason is `BORDER_REFUSAL`.
  - `a_fallback_row_is_filled`: existing fallback row, one candidate; the new row is sourced, has no `replaced` key; `filled_fallback == 1`.
  - `an_estimated_row_is_untouched`: row with `estimated: true` and a candidate in reach; returned row equals the input; `estimated_untouched == 1`.
  - `a_target_with_no_row_gets_one`: `existing` empty, no candidates; one fallback row whose `fallback_reason` names the extract.
- [ ] **Step 2: Run** `cargo test -p ff-tools endpoints_resweep` and see it fail to compile.
- [ ] **Step 3: Implement** `resweep_city` and the `sourced_record` parameter.
- [ ] **Step 4: Run** `cargo test -p ff-tools endpoints` and see every test pass; `cargo clippy -p ff-tools --all-targets --locked -- -D warnings`.
- [ ] **Step 5: Commit** `feat(tools): re-judge a city's kept facility endpoints [skip changelog]`.

### Task 3: the command re-sweeps by default

**Files:**
- Modify: `crates/ff-tools/src/world/facilities/endpoints.rs` (`main`, `USAGE`, the module doc). If the file would pass 1000 lines, move `collect_candidates` and `CityBucket` to `endpoints_collect.rs`.

**Interfaces:**
- Consumes: `resweep_city`, `CityInput`, `Summary` from Task 2; `clip::read_object_tags(paths: &[PathBuf], refs: &[String]) -> Result<HashMap<String, Vec<(String, String)>>>`.
- Produces: flag `--rebuild`; `generated.resweep` in the payload.

- [ ] **Step 1: Write the failing test** `the_resweep_block_unions_provinces` for a new pure helper `resweep_block(prior: Option<&Object>, provinces: &BTreeSet<String>, summary: &Summary, radius_mi: f64, accessed: &str) -> Object`: prior `states: ["Ontario"]`, this run `{"Quebec"}` gives `states == ["Ontario", "Quebec"]`, `last_batch.states == ["Quebec"]`, `last_batch.kept_passing` from the summary, `matcher == "matcher::match_roles gated by screen::screen_endpoint"`, `accessed` and `radius_mi` set.
- [ ] **Step 2: Run** `cargo test -p ff-tools the_resweep_block_unions_provinces`; it fails to compile.
- [ ] **Step 3: Implement.** In `main`, unless `--rebuild` is passed or the output file has no rows for any selected city: collect the selected cities' sourced rows' `source_ref`s, call `read_object_tags` once, then per bucket call `resweep_city` with that city's existing rows (rows whose `city` matches) and an empty border slice (candidates are border-screened as filed; pass the city's border segments for the kept-row test, so `collect_candidates` must return them per bucket). Print the summary and a by-type breakdown to stdout. The `--only` scoping and the `generated.<run_key>` block stay as they are. With `--rebuild` the present code path runs unchanged.
- [ ] **Step 4: Run** `cargo test -p ff-tools`, redirected to a file; read the count. Then the proof on real data, dry run, no words changed yet:

```
cargo tools facility-endpoints --pbf E:\osm\canada-latest.osm.pbf --country CA
```

Expected: `kept_passing` 437, `fallback_unfilled` 803, every other count 0 apart from `estimated_untouched`. Any `replaced` or `refused_unreplaced` here is a finding: read the rows before going on. (Confirm the extract's exact file name in `E:\osm` first.)
- [ ] **Step 5: Run it with `--write`** and confirm `git diff --stat data/facility_endpoints.json` shows only the `generated`, `sources` and `endpoint_screen` changes; `git diff` shows no US row touched.
- [ ] **Step 6: Commit** `feat(tools): facility-endpoints re-sweeps kept rows by default [skip changelog]` (the tooling), and the data file change, if any, in its own commit.

### Task 4: the unmatched-object report

**Files:**
- Modify: `crates/ff-tools/src/world/facilities/endpoints.rs` (or `endpoints_collect.rs`)
- Test: `crates/ff-tools/src/world/facilities/endpoints_tests.rs`

**Interfaces:**
- Produces: option `--unmatched-report FILE`. A TSV, one line per named site object in reach of a city that still has an unfilled fallback and for which `candidate_from_tags` returned `None`: `province, city, source_ref, name, tags as k=v;k=v, the fallback facility types of that city`. Sorted by province, city, name. Pure helper `unmatched_line(province: &str, city: &str, source_ref: &str, name: &str, tags: &TagList, wanted: &[String]) -> String`.

- [ ] **Step 1: Write the failing test** `an_unmatched_line_is_tab_separated`: tags `building=warehouse, name=Entrepôt Tremblay` gives `"Quebec\tfixture_qc_ca\tway/9\tEntrepôt Tremblay\tbuilding=warehouse;name=Entrepôt Tremblay\tdry_warehouse;warehouse"`; a tab or newline inside a tag value is replaced by a space.
- [ ] **Step 2: Run** it; it fails to compile.
- [ ] **Step 3: Implement**; `collect_candidates` keeps the unmatched objects per bucket only when the option is given.
- [ ] **Step 4: Run** `cargo test -p ff-tools endpoints`, then write the report to the session scratchpad (not the repo) with a dry run.
- [ ] **Step 5: Commit** `feat(tools): report the named sites the endpoint matcher reads no trade from [skip changelog]`.

### Task 5: French and Canadian words

**Files:**
- Modify: `crates/ff-tools/src/world/facilities/matcher_tables.rs`
- Test: the matcher's existing test module (find it with `grep -rn "mod tests\|matcher_tests" crates/ff-tools/src/world/facilities/`)

**Interfaces:**
- Consumes: the Task 4 report.
- Produces: additions to the existing `name_words!` patterns only; no new roles, no change to `match_roles` unless a word needs a rule the tables cannot state.

- [ ] **Step 1: Read the report.** Count objects by the words in their names; list the top French trade words and Canadian company names with how many fallback facilities each could fill and which role they belong to. Starting candidates to confirm or drop against the report: `entrepôt|entrepot|entreposage` (warehouse), `usine|fabrication|fabricant|manufacture` (manufacturing), `centre de distribution` (warehouse), `transport|camionnage` (warehouse, only if the objects are carriers' terminals), `scierie` (forest), `carrière|carriere|sablière|gravière` (quarry), `béton|beton|asphalte` (materials), `meunerie|élévateur à grains` (elevator), `laiterie|fromagerie|abattoir|boulangerie` (food), and the names Loblaw, Sobeys, Metro, Canadian Tire, Canada Post or Postes Canada, Purolator, Day & Ross, Maple Leaf, Olymel, Agropur, Saputo, Irving, Richardson, Viterra, Cargill, Resolute, Kruger, Cascades, Domtar. Write the kept list, with counts and three example objects each, to `docs/superpowers/plans/research/canada-matcher-words.md` (untracked) for the PR body.
- [ ] **Step 2: Write the failing tests**, one per kept word, each from a real object in the report (name and tags copied, `source_ref` in a comment): the object matches the expected role. Plus the refusals:
  - `usine_does_not_match_inside_business`: name "Smith Business Centre", `building=industrial`, no manufacturing role from the name.
  - `a_post_office_is_not_a_canada_post_plant`: `amenity=post_office`, name "Canada Post" gives no role.
  - `a_supermarket_is_not_a_distribution_centre`: `shop=supermarket`, name "Loblaws" (and one each for Sobeys and Metro) gives no role.
  - `entrepot_reads_with_and_without_the_accent`: both spellings match warehouse.
- [ ] **Step 3: Run** `cargo test -p ff-tools matcher`; the new tests fail.
- [ ] **Step 4: Add the words** to the fitting patterns. A French word that is also an English word with another meaning (for example "transport", "fabrication", "manufacture") is added only if the report shows it does not sweep in the wrong places; say so in the research note.
- [ ] **Step 5: Run** `cargo test -p ff-tools` (file, read the count). Every earlier matcher test passes unchanged.
- [ ] **Step 6: Dry-run the endpoints.** Expected: `kept_passing` still 437 (a drop means a new word broke a kept row: stop and read it), `filled_fallback` above 0, `replaced` 0. Record the per-province before and after counts in the research note. Read at least twenty filled rows by eye, across types and provinces, for wrong-kind matches; a wrong one means tightening the word and a test for it.
- [ ] **Step 7: Commit** `feat(tools): the site matcher reads French trade words and Canadian carriers and shippers [skip changelog]`.

### Task 6: the Canadian data re-run

**Files:**
- Modify: `data/facility_endpoints.json`, `data/local_approaches.json`, `data/local_geometry.json`, `data/facility_approaches.json`, the indexed and baked data they feed, `CHANGELOG.md`, `ROADMAP.md`, `lang/` if any spoken string moved.

- [ ] **Step 1: Endpoints** with `--write`.
- [ ] **Step 2: The later stages**, with the commands and arguments the last run used. Read them from `generated` in each data file and from `git log -3 --format=%B -- data/facility_approaches.json`; the StatCan file is under `E:\osm\statcan\`. Each is a dry run first, then `--write`. Background each and read its coverage output.
- [ ] **Step 3: Prove the US rows are untouched:** for each of the four files, compare the rows whose `state` is not a Canadian province between `HEAD` and the working tree (a short script in the scratchpad, or `git diff` filtered by key); zero differences.
- [ ] **Step 4: Regenerate and check:** `cargo tools index-world` then `--check`; the bake with `cargo run -p ff-core --bin ff-bake -- --data-dir data --out dist/freight_fate/data/world.ffdata` and its `--check` if a container is committed; `cargo tools l10n-extract --check`.
- [ ] **Step 5: Tests:** `cargo test -p ff-core data_` and `sim_` (focused), then `cargo test-all` once, in the background, output to a file; clippy; then the adversarial battery. One at a time.
- [ ] **Step 6: Docs.** `ROADMAP.md`: tick the re-sweep bullet (2026-11-29), reword the French and Canadian words bullet to what shipped with the new Quebec and Ontario counts, update the numbers in the "Canadian street chains landed" and "117 Canadian sites" bullets, and add an unchecked bullet for anything found. `CHANGELOG.md`: one bullet under `## Unreleased`, via the `writing-changelog-entries` skill, saying more Canadian deliveries end on real streets.
- [ ] **Step 7: Commit** the data and docs together (no skip tag), push to `fork`, open the PR against `feat/career-2.0` from `.github/PULL_REQUEST_TEMPLATE.md`.

### Task 7: drive it

- [ ] **Step 1:** `cargo build --release -p freight-fate --bin freightfate` in the 2.0 worktree.
- [ ] **Step 2:** Write the test plan from the diff: a departure from one newly filled Quebec site and a delivery to one newly filled Ontario site, each naming the streets the chain should speak. Drive short pieces through the agent server from a session opened in `Freight-Fate-2.0`; offer Daniel the wheel for the full delivery (`--playtest-sandbox --launch` with `cargo tools playtest-watch` on the log).
- [ ] **Step 3:** Update the PR body with what was heard under each box.
