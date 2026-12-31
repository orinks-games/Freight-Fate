# Agent Contributor Guide

Freight Fate is a trucking simulation. Full contributor policy lives in
`CONTRIBUTING.md`; this file is the short version a coding agent needs at
authoring time.

## Writing rule: no accessibility or audio marketing talk

This applies to everything you write: READMEs, store and site descriptions,
release notes, changelogs, forum posts (audiogames.net and similar), commit
messages, PR text, and docs.

- Never describe a game or app as audio-first, blind-first, accessibility-first,
  truly accessible, designed with accessibility at the forefront, crafted for
  keyboard and screen reader use, specifically optimized for screen reader
  users, or anything that means the same thing.
- Exception for games: a game may say once, plainly, that it is an audio game
  for blind and visually impaired players (for example "An audio trucking game
  for blind and visually impaired players."). Say it one time, in the opening
  description, and nothing beyond that.
- Skip audio puffery too: "rich and immersive soundscapes", "a game designed to
  be heard", "sounds like you're really there", "your eyes don't matter, only
  your ears do", and the like.
- Why: the audience already takes accessibility and audio for granted. Saying
  so is filler. Describe what the thing actually does instead: its features,
  content, controls, and what changed.
- Facts are fine when they are specific and useful, for example "works with
  NVDA and JAWS" in a requirements list or a note about which keys open a menu.


**Career 1.9 is a native Rust game.** The Cargo workspace under `crates/`
(`ff-core`, `freight-fate`) is the shipping
runtime, on both `dev` and `main`. The Python game is gone (its last release
is the `v1.8.8.1` tag, and 1.8 gets no further releases), and so is the
Python tooling: building, packaging, translations and data indexing are the
`ff-tools` crate, run as `cargo tools <command>` (`cargo tools help` lists
them). The world data tree is
`data/`, the sounds and packs are under `assets/`. Write gameplay changes in
Rust.

## How the code fits together

Read this before opening files; the rest is discoverable from `lib.rs` docs.

- **`ff-core` is everything headless**: no window, audio device, screen
  reader or network, and the crate has no such dependencies, so the boundary
  is enforced by Cargo rather than convention. `data/` is the world (cities,
  legs, a Dijkstra graph; alternatives come from re-running the search with
  used legs penalised). `models/` is the career (profile, jobs, economy,
  trucks, credentials). `sim/` is the drive: one `Trip` struct owns the
  `TruckState`, `WeatherSystem` and `TrafficManager`, with the former Python
  mixins as extra `impl Trip` blocks in sibling files. The spoken-text rules
  (`speech_text`, `spoken_advice`, `speech_pacing`) live here too, so a
  transcript can be asserted without a game.
- **Every `ff-core` module keeps the name of the Python module it replaced**,
  and the port was line for line. That Python is history, not a reference
  to follow: it lives only in git (the parent of the commit "chore: delete
  the Python game"; `v1.8.8.1` is the last 1.8 release). `pyrandom` and
  `pyfmt` exist because the tests pin spoken strings byte for byte to what
  Python produced; do not "fix" their rounding or RNG.
- **World data has two shapes.** The JSON tree under `data/`
  (`FREIGHT_FATE_DATA_ROOT` overrides it) and the baked, memory-mapped
  `world.ffdata` container (`data/baked/`) that the shipped game reads. A loose
  JSON path that is missing on disk falls through to the container's copy, so
  a release with no tree still answers. Heavy per-leg data is decoded on first
  touch either way.
- **`freight-fate` is the game**: `app/` holds `GameContext`, the shared
  services every state receives, plus the state stack it owns
  (`Vec<Rc<RefCell<dyn State>>>`; a lifecycle call runs immediately unless it
  targets the state currently in its own handler, which is deferred until that
  handler returns). `states/` is one `State` per screen; menus embed a
  `MenuCore`, implement `Menu`, and get their `State` impl from
  `impl_state_for_menu!`. `DrivingState` is one struct with one `impl` block
  per `driving_*.rs` file, the way the Python mixins were split.
- **Two speech channels, never interchangeable.** `ctx.say` is the menu and
  screen-reader channel. `ctx.say_event` is the driving channel: it goes
  through the priority ladder, the anti-backlog pacer and the audio duck, and
  can be silenced or cut, so a driving cue on `say` bypasses every one of
  those protections. Both land in the `freight_fate.transcript` log target,
  which is what a session log with `FREIGHT_FATE_LOG_FILE` set reads as.
- **Speech and audio are pluggable and optional.** `speech/` has the live
  Prism backend on its own worker thread, a capture sink the tests read
  transcripts from, and fakes. `audio/` is the Hearken engine (the
  `hearken` git dependency: Kira playback, decoding and the radio) behind a
  backend trait with a null fallback. The Prism screen-reader and TTS library
  comes in through Hearken's speech crate (the `prismer` crate), compiled from source (CMake and a C++23 compiler) and
  linked into the executable; it opens the screen-reader client DLLs and
  Speech Dispatcher at run time, so a missing reader costs that reader, not
  the game.
  Hearken opens the sound device off the game thread, so a machine with no
  device still starts the game, silent, and the menu says so.
- **Environment variables are two different roots.** `FREIGHT_FATE_DATA_ROOT`
  is where world data comes from; `FREIGHT_FATE_DATA_DIR` is where settings,
  saves and the keyring-backed token go. The playtest harness redirects the
  second, never the first.
- **Off-loop work** (cloud saves, presence, the updater, Discord, the agent
  server) lives in its own module under `freight-fate` and talks to the loop
  through channels; see the Rust engineering practices below for the rules.

## Branches and PRs

- Open all feature, fix, data, and documentation PRs against `dev`.
  `main` is only for stable release, hotfix, or release-sync work.
- When creating a PR with `gh pr create`, build the body from the sections in
  `.github/PULL_REQUEST_TEMPLATE.md` (the template is not applied
  automatically outside the web UI): what changed and why, what players will
  notice, the test plan, accessibility impact, and the changelog checklist.
- When reviewing and merging a contributor's PR, always credit the PR author
  in the release notes for the first build that includes it. Use the
  contributor's name and GitHub handle, and link to the PR.

### Test plan

Every PR body carries a test plan a reviewer can check off, written from
the diff and then carried out before the PR is marked ready.

- **Write it from the change, not from a stock list.** Read the diff and
  write one checkbox per behavior it changes: the setup, the action, and
  what the player should hear (spoken line, earcon, sound bed) or what the
  career should show. Add the edge cases the change reaches: quiet
  verbosity, each place a menu can be opened from, a key pressed twice,
  a drive interrupted by rest, fuel, a scale or an inspection. Under
  "Automated checks" keep the commands that apply to the files touched.
- **Then drive it through the agent server** (`--agent-server`, described
  under Commands below). Build the release binary first, since `.mcp.json`
  runs `target\release\freightfate.exe`. Stage each item with `scenario`
  (career, city, clock, fuel, settings) or `start_at` (a road feature),
  turn `lockstep` on where timing matters, act with `press`, `select`,
  `pedal`, `cruise` and `hold`/`release`, and read the result with
  `listen`, `wait_for` and `status`. End with `quit_game` once every item
  is driven. To conserve token usage on multi-step drives, batch the steps
  into one command with `cargo tools agent-script` (see the
  `batched-agent-testing` skill in `.claude/skills/`) instead of making
  separate interactive MCP turns for each step.
- **Check a box only on what was heard**, and paste the line or cue under
  it. A box that needed `observe` to confirm is an accessibility finding:
  say what was missing from the spoken surface. A step that failed, or
  that this session could not run (no Windows desktop, no build tools),
  stays unchecked with one line saying why; never tick it on the strength
  of a unit test.
- **Timing, loudness and feel go under "Manual testing"**, unchecked, for
  a person to try by ear.
- After driving, update the PR body with the checked plan. A new push that
  changes behavior means re-driving the items it touches.

## Changelog gate (CI-enforced)

Release notes are built only from curated entries in `CHANGELOG.md`, never
from commit subjects. CI fails any PR that changes user-facing paths
(`data/`, `assets/`, `docs/`, `crates/` outside crate tests and benches,
`CHANGELOG.md`, `README.md`, `pyproject.toml`, release tooling) without one.

- Player-facing change: add a bullet under `## Unreleased` in the fitting
  section (`Added`, `Changed`, `Fixed`, ...). A bold lead sentence that
  says what is different now, then at most one sentence about what the
  player will hear or notice; under 25 words. Entries are read aloud by
  screen readers -- no jargon, tables, or decorative symbols. Follow the
  `writing-changelog-entries` skill in `.claude/skills/`; it says where the
  rationale, mechanism and sub-cases go instead.
- Nothing player-facing (refactors, CI, tests, tooling): put
  `[skip changelog]` or `changelog: none` in every commit message.
- Platform-only changes: `[skip desktop]` (phone/tablet only) or `[skip ios]`
  (desktop only) in every commit message and the PR title skips that side's
  push build. Put phone/tablet-only changelog bullets under `### Mobile` in
  `CHANGELOG.md` (never under `Added`/`Changed`/`Fixed`), so desktop release
  notes and desktop snapshots omit them; CI enforces this for `[skip desktop]`
  PRs. See `CONTRIBUTING.md`.

## Roadmap upkeep

`ROADMAP.md` tracks feature status per release line and must move with the
code, in the same change:

- Landing a roadmap feature (or a meaningful slice of one): check it off or
  reword its bullet to describe what actually shipped.
- Building something new that is not on the roadmap: add it to the current
  release-line section as you land it.
- Discovering follow-up work worth doing (deferred wiring, a needed data
  re-sweep, a known gap): record it as an unchecked bullet rather than
  leaving it only in commit messages or session memory.
- The release line's open work lives in two lists (owner rule 2026-09-24).
  "Release gate" is fixed: a new finding goes there only if it costs the
  drive (tier 1 under "Working with the owner" below). Everything else goes
  to "Found along the way" by default. The owner can promote any item. Keep
  the detail in the dated section, marked "(Release gate)" or "(Found along
  the way)", with a one-line checkbox in the list; landing a gate item ticks
  it in the gate.

## Commands

Everything is Rust: the game, and the tooling around it in `ff-tools`.

### Rust -- gameplay, and what CI gates

#### Rust engineering practices

- Make ownership and lifetime boundaries explicit. Prefer borrowing over
  cloning, model optional ownership with `Option`, and use RAII for ordinary
  cleanup. Keep `unsafe` blocks small, explain the invariant they rely on, and
  expose a safe wrapper rather than spreading raw handles or pointers.
- Do not put network access, IPC, thread joins, window-manager calls, or other
  potentially unbounded work in `Drop`. Give long-lived workers an explicit,
  idempotent shutdown method: signal cancellation first, stop accepting work,
  then wait only within a measured bound. Log each shutdown boundary so a
  tester's timestamps identify the component that stalled.
- Never block the game loop on speech, audio-device discovery, HTTP, cloud
  saves, Discord, or operating-system UI. Move the work off-loop and return
  results through bounded channels; define what is dropped, cancelled, or
  retained when a queue fills or shutdown begins.
- Treat `unwrap`, `expect`, indexing, and panics as assertions of an invariant,
  not routine error handling. Player data, devices, network responses, and OS
  services are fallible: return or log contextual errors and keep the game in a
  usable state.
- Follow the pinned toolchain and keep `cargo fmt`, Clippy with warnings denied,
  focused tests, the full crate tests, and the adversarial battery as separate
  gates. Do not enable Clippy's restriction group wholesale; justify individual
  stricter lints where they fit this codebase.
- Make state machines explicit (owner rule, 2026-11-09). When designing or
  building, find the implicit state machines -- a set of booleans that travel
  together, a connection that is "sort of open", a key whose meaning depends
  on history -- and make each one an enum in `ff-core` with one `next(event)`
  function and a transition test table. Choose the shape that serves the
  player (one spoken line or sound per transition), the developer (the enum
  is the only place the state moves) and the agent play tester (the agent
  server's `status` reports the state, and a scenario can set it) at once,
  without breaking anything that works. `docs/cb-radio-design.md` has a
  worked example.

References: [The Rust Programming Language: graceful shutdown and
cleanup](https://doc.rust-lang.org/book/ch21-03-graceful-shutdown-and-cleanup.html),
[Rust API Guidelines](https://rust-lang.github.io/api-guidelines/), and
[Clippy documentation](https://doc.rust-lang.org/stable/clippy/).

- Setup: install `rustup` (the pinned toolchain and its `rustfmt`/Clippy
  components come from `rust-toolchain.toml` via `rustup show`). CMake 3.24+ is needed (Prism, SDL2 and libopus compile from
  source); Linux also needs ALSA's headers (`libasound2-dev`) and GCC 13,
  macOS the Xcode Command Line Tools. The engine is Hearken: one workspace
  dependency, the `hearken` facade crate, fetched by Cargo from
  `https://github.com/orinks-games/hearken` (branch `main`, the commit pinned
  by `Cargo.lock`). Game code takes its services and leaf types through
  `crate::speech`, `crate::audio` and the re-exports in `states::base`,
  `controller`, `bindings` and `app::held_keys`, never Hearken's app shell
  (`Ctx`, `App`, its screens; the `rust.yml` checks job greps for it). There
  is no native audio library to install.
- Building against a local Hearken checkout: add this override to
  `~/.cargo/config.toml` (or a config file passed with `--config`). It is
  **untracked: never commit it**, and remove it before re-locking, because
  `Cargo.lock` must pin a Hearken commit that exists on GitHub. Once the
  Hearken change is pushed, `cargo update -p hearken` pins it.
  ```toml
  [patch."https://github.com/orinks-games/hearken"]
  hearken = { path = "/path/to/hearken/crates/hearken" }
  hearken-app = { path = "/path/to/hearken/crates/hearken-app" }
  hearken-speech = { path = "/path/to/hearken/crates/hearken-speech" }
  hearken-audio = { path = "/path/to/hearken/crates/hearken-audio" }
  hearken-radio = { path = "/path/to/hearken/crates/hearken-radio" }
  hearken-synth = { path = "/path/to/hearken/crates/hearken-synth" }
  ```
- Before the first source run or test and after a sound pack update, run
  `cargo tools fetch-sounds-pack`. It verifies the cached effects and fetches
  the pinned version when needed. Keep local edits in the loose sources.
  Run the game with `hearken play --source`.
- Format: `cargo fmt --all --check`
- Lint: `cargo clippy --all-targets --locked -- -D warnings`. Warnings are
  errors, and `--all-targets` means test and bench code is linted too.
- Tests: `cargo test -p ff-core` and `cargo test -p freight-fate` (CI runs
  both in ONE invocation, `cargo test -p ff-core -p freight-fate`, so the
  build is shared). Integration tests live in `crates/<crate>/tests/it/*.rs`,
  wired in through that directory's `main.rs` -- one test binary named `it`
  per crate, deliberately, so add a `mod` line there rather than a new
  top-level file. The exceptions: `crates/ff-core/tests/data_baked.rs`
  and `data_map_correction.rs` each point the process at a different data
  root, `crates/freight-fate/tests/classic_startup.rs` needs a process
  where the 1.5 classics are not yet registered, and
  `crates/freight-fate/tests/frame_time/` times frames against the wall
  clock, which sibling tests' threads would contend for, so each keeps its
  own binary.
  `crates/freight-fate/tests/agent_server.rs` is agent tooling, not the game:
  `test = false` in the crate's Cargo.toml keeps it out of a plain
  `cargo test`, so run it by name (`cargo test -p freight-fate --test
  agent_server`) after touching the agent server. CI runs it as its own step.
  `crates/freight-fate/tests/real_window.rs` is the same kind of opt-in: it
  opens the real game window and plays a drive by sight through the visual
  display, so it needs a desktop and a scratch `FREIGHT_FATE_DATA_DIR`
  (`FREIGHT_FATE_WINDOW_SHOTS` saves captures of the window); see the file.
- One test: `cargo test -p freight-fate --test it <name_filter> -- --nocapture`
  (`--test it` skips the unit-test and doc-test binaries; the filter is a
  substring of the test path).
- **Focused tests while you iterate, the full run once before you push.**
  `cargo test -p ff-core <name_filter>` while the change is in motion. The
  full pair at the end, exactly once, because that is where the surprises
  live: a change to spoken text can strand an assertion in a file three
  directories from anything obviously related.
- **A plain `cargo test` skips the slow tests; `cargo test-all` runs them.**
  Every test marked `#[cfg_attr(not(feature = "slow-tests"), ignore =
  "...")]` -- the whole-map sweeps: a 500-mile delivery per state line,
  every facility exit, every kind of destination, ~96 job origins, plus a
  few other multi-second drives -- is skipped by a plain run, local or CI.
  They cost several times the rest of the suite together. `cargo test-all`
  (an alias for `cargo test -p ff-core -p freight-fate --features
  freight-fate/slow-tests`) and the nightly Tests workflow run them, so a
  sweep failure surfaces within a day. Run `cargo test-all` before pushing a
  change to driving, traffic, the assists or world data, and before a PR is
  called ready or a stable release is tagged. A new test that drives more than a second or
  two of the map should carry that attribute; one that pins a single
  behaviour should not.
- Adversarial battery: `cargo run -p freight-fate --bin freightfate --
  --break-battery`. Every registered scenario, deliberately unreasonable play
  against the real driving state. `--list-break-scenarios` names them,
  `--break-scenario NAME --transcript` runs one and prints what was said.
  **The battery is NOT part of `cargo test`**, so a green test run says
  nothing about whether floor-it-through-town still behaves -- which is
  exactly what a change to driving, traffic, speech or world data breaks.
  Run it after the tests pass. Rust has no `xfail`, so a scenario that starts
  passing is a verdict change you fix or record, not something to leave.
- The playtest harness is a library module, `crates/freight-fate/src/playtest/`
  (`harness`, `menu`, `sandbox`, `road`, `breaker`), reachable from both the
  tests and the binary. Everything in it runs headless and isolated -- dummy
  SDL drivers, no speech, a throwaway `FREIGHT_FATE_DATA_DIR` -- so it never
  touches the operator's real settings, saves or keyring.
- Agent-server testing: run `cargo run -p freight-fate --bin freightfate --
  --agent-server` when live gameplay verification is authorized. It provides
  MCP tools over standard input/output. It is the `agent-server` Cargo
  feature, on by default and left out of player builds
  (`cargo tools build-release` builds with `--no-default-features`), so a
  packaged build in `target/release` has no agent server until the next
  plain `cargo build`. Use `listen`, `menu`, `press`,
  `select`, `pedal`, `hold`, `release`, and `wait_for` to play one sandboxed
  game through the normal controls. `scenario` puts the sandbox career in
  any situation first (city, level, business status, cash, credentials,
  clock, fuel, damage, rest, seeds, any setting) and reopens the terminal;
  `start_at` stages a drive at a road feature. Neither is limited: the
  sandbox is a throwaway copy. `lockstep` (on) freezes the world between
  tool calls, so time passes only inside `wait`, `pedal` and `wait_for`.
  Use it wherever a round trip would cost road, such as steering with lane
  keeping off or braking for a hazard. Leave it off when the owner is
  driving alongside. Check spoken readouts and event output
  for the changed behavior, then end the session with `quit_game`. Treat
  `observe` as diagnostic state, and record any information the driver needed
  but could not hear. By default the window is minimized and the operator's
  keyboard is dropped so typing elsewhere never becomes truck input; add
  `--operator-keys` (this repo's `.mcp.json` does) when the owner wants to
  play alongside the agent and take the wheel with the real keyboard.
  **`.mcp.json` launches `target\release\freightfate.exe` directly, NOT
  `cargo run`** -- so BUILD IT FIRST (`cargo build --release -p freight-fate
  --bin freightfate`) and rebuild after every change you mean to drive, or
  you will playtest the last build and not know it. It used to go through
  cargo, which made every spawn wait on the workspace build lock: any
  background test or clippy run held it past the client's 30-second timeout,
  the server never came up, and the tools stayed dead for the rest of the
  session (2026-09-12 and again 2026-09-19). `quit_game` ends the server
  process, so the next tool call spawns a fresh one -- do not quit until the
  drive is finished, and never hold the single-instance slot with a second
  copy of the game while the MCP is trying to spawn.
  Keep this check separate from unit tests and the
  adversarial battery. Recorded speech does not establish how speech sounds
  to the owner; that still needs the owner's listening pass.
  On Windows, native speech checks need access to the desktop's speech
  services. Codex's restricted shell can block initialization even when the
  same check passes with normal Windows access. Use the authorized elevated
  tool path for that verification; keep the game's save sandbox enabled.
- CI runs no tests per push (owner rule 2026-11-04: test locally or in a
  cloud session; no paid CI for these games). `.github/workflows/rust.yml`
  is one no-build checks job on GitHub's hosted runners (fmt, the
  translation files, `cargo tools test-targets`, the Hearken leaf-type
  grep) that finishes in well under a minute, and `changelog.yml` is the
  changelog gate. The full suite (clippy, `cargo test-all`, the agent
  server test) is `.github/workflows/tests.yml`, once a night on the heads of dev and feat/career-2.1,
  and on request for any branch; it publishes nothing and nothing waits on
  it. The Career 1.9 snapshot build (each push to `dev`, and once a night
  as a fallback) builds and packages only. So a session runs `cargo
  test-all`, clippy and the adversarial battery itself before a PR is ready
  and before a stable release.
  Every compiling job goes through `.github/actions/rust-setup` (the
  platform's build dependencies, the pinned toolchain, sccache and rust-cache). SDL2 is
  vendored for `windows-x86_64` alone. macOS and Linux build from
  source (Hearken comes through Cargo, Prism is compiled from source, and SDL2 is compiled
  in statically via the crate's `bundled` + `static-link` features -- NEVER
  Homebrew's sdl2, which is sdl2-compat and loads SDL3 at runtime, dying on
  player Macs; on Linux a system libSDL2 differs per distro). The Career
  1.9 snapshot workflow packages all three platforms in six jobs (Prepare,
  one Build per platform, Release), and each Linux build boots its own
  tarball and AppImage on seven distributions through
  `tools/linux_smoke.sh` before uploading them. The Linux release build runs on `ubuntu-22.04`
  on purpose: the executable's glibc floor is its build host's. Locally,
  build Linux under WSL (`sudo apt install` the SDL2 and ALSA -dev set the
  workflow lists, then the same commands); a run there with `~/.asoundrc` routing
  ALSA's default device to PulseAudio has real sound and speech.

### Tools -- build, release, data, translations

- `cargo tools help` lists every command. The ones CI runs on a light job
  (release notes, the changelog gate, translations, the test-target check)
  build without the game: `cargo run -p ff-tools --no-default-features --
  <command>`.
- Tests: `cargo test -p ff-tools`, locally; no CI runs them.
- Sound effects use the music host. Rebuild with `cargo tools pack-sounds
  --require-licensed`, publish the result as `sounds-<first eight SHA-256 digits>.pak`
  alongside the existing files and update the URL and digest in
  `crates/ff-tools/src/release/packs.rs`. Follow the dry-run and preservation
  checks in `assets/radio-packs/README.md`. Leave old versions live.
- Radio station packs: `cargo tools fetch-radio-packs` downloads every
  pinned station pack into `assets/`, where a source checkout plays them,
  so tests and agent drives have every station. `music.pak` holds only the
  menus' music, the sleeper berth and the ads; see
  `assets/radio-packs/README.md`.
- Git hooks: `git config core.hooksPath .githooks` once per clone (cargo fmt
  and the world index check on commit, the changelog gate on push).

### Career backup catalog

After every map, town or achievement change, regenerate the export with
`cargo run --locked -p ff-core --bin ff-invariants -- crates/ff-core/tests/profile_integrity_invariants.json`.
Repeat with `--check` appended and commit any changed output. Pair that exact
Career 2.0 export with the website's `data/freight-fate-profile-invariants-career-2.json`
before rollout. Keep the 1.9 export separate.

### Translations

- Spoken text is translated at the speech boundary (`ff_core::l10n`, wired in
  `GameContext::say`/`say_event` through `app/language.rs`), so code stays in
  English. After changing any player-facing string, run
  `cargo tools l10n-extract`; CI's `l10n-extract --check` fails while
  `lang/` is stale. `cargo tools l10n-check --stats` checks the
  language files. A line assembled from pieces the extractor cannot see goes
  in `lang/extra.pot` as a template.
- Headless runs stay English. `FREIGHT_FATE_LANG=es` forces a language for a
  run (harness and agent server included), and `FREIGHT_FATE_L10N_MISSES=path`
  writes every line no translation matched.

### Running tests

- Headless runs: set `FREIGHT_FATE_NO_SPEECH=1` (CI also uses
  `SDL_VIDEODRIVER=dummy` and `SDL_AUDIODRIVER=dummy`).
- **Exactly one test run in flight anywhere, ever.** Parallel agents each
  building the Cargo workspace at full job count is the recurring way this machine falls over. Cap concurrent
  agents' builds with `CARGO_BUILD_JOBS`.
- Never pipe a test run to `tail`: the shell reports the pipeline's status,
  so `cargo test | tail` exits 0 while the tests fail. Redirect to a file and
  read the count.

## Accessibility expectations

- Every gameplay path must stay usable by keyboard and screen reader.
- **Silence over redundant speech** (owner rule, 2026-09-21). Speak only what
  the player needs and does not already know. A control that a mode
  deliberately disables does nothing and says nothing: no refusal line, no
  error tick, no explanation of the intentional no-op. Do not add lines that
  restate a setting the player chose, confirm the obvious, or describe what
  the screen already does. The information lives where the player goes to
  look for it (the settings help, the Tab screens, the manual), not in a
  reply to every key press.
- Spoken text is player-facing: no maintainer or CI jargon, and never replace
  spoken information with visual-only cues.
- If you touch menu items, prompts, warnings, settings, or status text, test
  the spoken result and say how in the PR.
- Use the canonical spoken noun for each concept from `docs/ontology.md`.
  Synonyms for one thing cost screen reader users a re-read. Adding a concept
  means adding a row there in the same change.
- Devin's testing agent may use Computer Use, desktop UI automation, and
  OS-level process interaction to validate the real Freight Fate window and
  packaged builds. Run those tests with isolated save data and production
  online features disabled; never automate the owner's active game window or
  careers. The deterministic transcript/playtest harness and automated tests
  remain required for repeatable assertions. If desktop automation cannot
  reliably exercise or observe a behavior, fall back to
  `freightfate --agent-server` for agent-driven play through the normal input
  and audio seams. Its audited sandbox never uses the owner's careers. The one
  online exception is `--staging`, only when the owner asks for a site check:
  its own `saves-agent-staging` directory, no careers and no identity copied
  in, its own driver on the staging backend (through the orinks-net `dev`
  preview; the owner enters its spoken code there the first time), cloud
  backup on, presence off. No agent session ever reaches
  production: `--online`, which carried the real driver identity, was removed
  on 2026-09-25.

## World and route data

- `data/world_source/` is the edited tree; the game loads the indexed
  `data/world_data/` tree. After editing the source, regenerate with
  `cargo tools index-world` and verify with `--check` -- CI and
  tests expect the two in sync.
- Both trees are sharded by the state a leg starts in (`legs/TX.json`) so a
  one-leg edit is a small reviewable diff instead of a 60 MB blob. Keep a
  leg in the shard of the state it starts in.
- Data must be deterministic and load offline. Add source notes for
  real-world facilities, stops, and limits. No raw OpenStreetMap tags in
  player-facing names.
- Enriching a leg (real checkpoints, truck-stop POIs, fine grades) or
  finishing a new corridor: follow `docs/map-enrichment-recipe.md` exactly --
  it encodes the judgment rules and the spoken-text invariants. The Python
  map tools it names were deleted (they are in git history); port the one a
  job needs into `ff-tools` before using it.
- The shipped game reads a single baked container, not the JSON tree. After
  a data change re-bake it with `cargo run -p ff-core --bin ff-bake --
  --data-dir data --out dist/freight_fate/data/world.ffdata`,
  and prove a committed container matches its tree with the same command plus
  `--check`, which re-bakes to a temp file and compares bytes.
- After data changes run the world and route tests: the `data_*` and `sim_*`
  cases in `crates/ff-core/tests/it/` -- e.g. `cargo test -p ff-core
  data_world`.

### Provenance: read, derived, or assumed -- never blurred

A baked number nobody can tell apart from a measurement is the recurring bug
in this data. Upstream rarely asserts anything false; we fill its gaps, or
mis-derive from it, then store the result in a `source`-carrying record that
reads as a survey.

- **Say which KIND of value it is.** `source` must state **read** (upstream
  asserts it), **derived** (name the input and the formula), or **assumed**
  (a fallback, because upstream is silent).
- **A silent upstream is not a reading.** Filling a gap is fine; shipping the
  fill in the same shape as the real readings is what hides it. Prefer a
  published statutory or design value to a guess, and label it either way.
- **A bake that mostly assumed says so loudly** -- on stdout, and as a ratio
  in the layer's `meta`.
- **Screen derived values against the physical limit for their class**, and
  screen for **self-contradiction, not extremity**: real roads are sometimes
  brutal, so a record is suspect when it disagrees with ITSELF (a steep slope
  on ground classed level, an arc longer than its own span). Worked example:
  `crates/ff-core/src/data/curves.rs`.
- **Never tune a threshold until it looks right.** Derive it from a published
  standard, or calibrate against real data and report how well it separates.
- **Screen at load; never edit the bake.** A screen that deletes what it
  rejects cannot be re-judged when the rule turns out too broad.
- **Prefer official sources**: state DOT design manuals (AASHTO controls,
  free) for grade and curve ceilings; FHWA HPMS for terrain, lanes, AADT and
  curve class; USGS 3DEP for elevation; FHWA NBI for bridges; state vehicle
  codes for truck limits; 23 CFR 658 App. A for truck-legal routes.

Which layers are screened, and what each measured, belongs in `ROADMAP.md`.
This file is how to behave; that one is where things stand.

## Working with the owner

Rules Josh set on 2026-08-21, after each was learned the hard way.

**Fix it; do not flag it.** Finding a real defect means fixing it END TO END
before reporting: the code, the regression test that would have caught it,
CHANGELOG and ROADMAP if either moves, the full suite plus the adversarial
battery, the commit and push, and the living-document reply to whoever
reported it. Then one short report of what changed. Ask first only when the
work spends money, is hard to reverse, or turns on a design rule only the
owner sets -- "it is a separate report" is not a reason to hand it back.

**Report short.** One or two sentences: what changed, and what is different
now. Not a status board. No inventory of every file touched, no "found and
fixed" lists, no narration of things tried and reverted, no restating numbers
already given. A bug you hit and fixed is not news -- say it is fixed, or say
nothing. Reported 2026-08-24, on a closing summary with five headed sections
that left the owner unsure whether the bugs in it were fixed or still open.

Longer only when he asks for analysis, a decision needs context, or something
is still broken.

**Stay steerable: background anything that would block.** A foreground tool
call holds the turn and queues whatever the owner types next. Background any
single call over ~30 seconds (full suites, the adversarial battery, OSM
scans, release builds, world re-bakes). Then go do something that needs
neither the CPU nor the result -- never sit in a foreground `until ... sleep`
loop waiting for a background task, which throws away the whole point. At
most four background agents; exactly ONE test run in flight anywhere, ever.
And never pipe a test run to `tail`: the shell reports the pipeline's status,
so `cargo test | tail` exits 0 while the tests fail. Redirect to a file and
read the count.

**A manual playtest means the OWNER drives it.** Speech on, at the wheel,
hearing it -- that is the only thing that answers whether something feels
right. `--headless` is a different tool for a different question ("does this
machinery fire at all", "does the transcript contain the line"). It never
substitutes: reporting a bench as the playtest he asked for hands him a
verdict nobody listened to.

**Launch the scenario for him, with the watcher on it.** Handing over a
command to paste is half the job. Start it -- `cargo run --release -p
freight-fate --bin freightfate -- --playtest-road --find <feature>` for a
road feature, `... -- --playtest-sandbox --launch` for anything needing
dispatch, a dock or the menus -- in the background, and put
`cargo tools playtest-watch` on that session's log under the Monitor tool so its
stdout becomes live notifications. It reports errors and any network call
immediately (a sandboxed session must never reach the site), checks in every
few minutes on where the drive got to, and summarises when the game exits.
Then say what to drive and what to listen for, and let him drive. One game at
a time: `SingleInstanceGuard` refuses a second window. Log paths are
`logs/playtest.log` for `--playtest-road` and `logs/playtest-manual.log` for
`--playtest-sandbox` (`--log PATH` overrides either).

**Triage by what it costs the driver, not by whether it sounds like a
bug.** Rule set 2026-08-23, after a "does the horn line read in quiet?"
question took a three-mode bench and a catalog check to answer "yes, by
design" while a real adaptive-cruise fault sat unread.

Order of work:
  1. It costs the drive -- the truck ignores an instruction, progress or
     cargo is lost, or a spoken line is untrue in a way that causes the
     mistake. Drop everything.
  2. It makes the drive harder -- information missing, wrong, cut off, or
     buried. Fix in turn.
  3. Preference, polish, or working as intended. Answer, do not
     investigate at length, and batch them.

TIER 3 IS ANSWERED FROM WHAT IS ALREADY WRITTEN DOWN. If the design is
recorded -- a docstring, the sound catalog, ontology.md -- quote it and
move on. Needing a bench to find out whether behaviour is intended means
the intent is not written anywhere, and THAT is the finding: record it,
then answer. What must never happen is asserting "by design" without
either evidence or a source, which is how a real bug gets closed.

WHAT THIS RULE MUST NOT DO is filter on how a report sounds. "Not sure if
those curves are supposed to be there" was a chain of bends that damaged
a load; "the U key didn't keep up" was a readout frozen three minutes at
a time. Both read as tier 3 and were tier 1 and 2. Judge the cost after
looking, not the wording before.

ASK FOR THE LOG EARLY on anything about speed, traffic or the assists.
Two wrong diagnoses of Brandon's cruise report came from reading code;
his log settled it in minutes. A report of that kind with no log is
worth one cheap check and then a request, not an investigation.

**Everything written in the living document is for a player.** No file names,
function names, constants, commit hashes, or internal vocabulary ("zone
builder", "the runtime", "provenance", "regression"), and no counts only a
maintainer wants. Say what the TRUCK did and what it does now. The status
words -- FIXED, PARTLY FIXED, OPEN, RECORDED -- are shared vocabulary and
stay. Re-read the document immediately before writing a reply, and read it
back afterwards; testers keep editing for a minute or two after the save that
fired the watcher.

**Tell a research subagent to write its findings file FIRST and rewrite it as
it goes.** One instructed to write at the end loses everything if the host
dies. Subagents also never background their own commands -- a detached
process outlives the agent that started it.

## Code conventions

- Keep practical code files at or below 1000 lines; split oversized modules.
- Match the surrounding code's naming, comment density, and idiom.
