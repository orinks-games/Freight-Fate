# Train sound: handoff to Codex

Written 2026-12-30. On 2026-12-29 the owner moved all train sound and audio
work to Codex Cloud: making and processing the sounds, and the playback and
mixing code. This file is everything the sound side needs from this
project. It is kept current on the feature branch.

The feature is not part of 2.0. Nothing here merges, ships or is released
without the owner's word.

## Where things are

- Repository `orinks-games/freight-fate`, feature branch
  `claude/project-thread-rbsodp`, draft pull request 1147 against `dev`.
- The design: `docs/train-activity-design.md`. Its "Sound" section is the
  intent. Where this file and that section differ, this file is right.
- The interface: `crates/ff-core/src/sim/trains/scene.rs`, version 1.
- A scripted train pass in that shape:
  `crates/ff-core/src/sim/trains/scene_fixture.rs`.
- No sound branch exists. The earlier sound thread stopped before it made
  a file, a commit or any audio.

Cut the sound branch from the feature branch and open its pull request
against the feature branch, not against `dev`. That keeps it apart from
2.0.

## Who owns which files

The sound side owns these. No thread in this project edits them for
trains:

- `crates/freight-fate/src/states/driving_train_sounds.rs` (see "Hooks")
- New files under `crates/freight-fate/src/audio/` for trains, and any
  train lines in the files already there (`backend.rs`, `null.rs`,
  `hearken_backend*.rs`, `hearken_routing.rs`)
- The `train/` keys in `crates/ff-core/src/sound_catalog.rs` and
  `crates/ff-core/src/sound_catalog/`
- The train rows in `crates/freight-fate/src/states/learn_sounds.rs`
- `assets/sounds/train/`, the train entries in `assets/sounds/CREDITS.md`,
  and the sound pack pin in `crates/ff-tools/src/release/packs.rs`
- The audio tests for the above

This project owns these. The sound side reads them and asks for changes in
pull request 1147:

- `crates/ff-core/src/sim/trains/` (the simulation and the interface)
- The settings rows, the driving state's calls into the hooks, the spoken
  lines, the agent server, the map data

## Rules the sound must follow

- **Speech.** Train sounds sit under the speech duck like every other
  outside sound. The sound side adds no spoken line. The one line, "Train
  at the crossing.", belongs to the simulation.
- **Volume.** The player's "Trains volume" setting scales every train and
  crossing sound. "Outside sounds" does not.
- **Direction.** With headphones each source goes through the head model
  traffic uses (`Insert::Headphones` in `audio/hearken_traffic.rs`), by its
  bearing from the cab. With speakers it is panned.
- **Pitch.** Doppler follows `closing_mph`, to a limit of 12 percent.
- **Distance.** A point source falls 6 dB with each doubling of distance.
  A source marked `line_source` falls 3 dB.
- **Things in the way.** The cab window and the listening view muffle a
  train as they muffle the outside beds. `Cover::Town` is a fixed extra
  loss. `Cover::Below` is low-passed.
- **Cost.** A scene holds at most 12 lasting sources. Stay inside the
  voice budget traffic already has, or say what the new budget costs.
- **Listening.** Loudness and feel are judged by ear, by the owner or a
  listening reviewer. A build measures and renders. It never claims a
  listening result.
- **Sources.** Only sounds with a licence read on the source page go in.
  Each gets a row in `assets/sounds/CREDITS.md`. Unknown or copyrighted
  audio is rejected.
- **Pack.** Do not publish a sound pack. Keep new files loose under
  `assets/sounds/train/` and say that the pinned pack lacks them.

The levels, the fall-off curve beyond those two slopes, fades, the voice
budget and the head model are the sound side's decisions.

## The interface

The simulation fills one `SoundScene`. It holds facts. It never holds a
level, a pan or a file name.

Positions are feet from the driver's head in the truck's own frame:
`ahead_ft` along the direction of travel, `right_ft` to the driver's
right, `up_ft` above the driver's head. Time is real seconds. Near the
truck a train runs on the traffic clock, so the pacing setting does not
speed it up.

### Lasting sounds: `scene.sources`

A source sounds for as long as it is listed. When it is no longer listed,
it has stopped. `(owner, kind)` names one voice from step to step.

| `kind` | Where it is | `effort` | Listed within |
|---|---|---|---|
| `Engine` | The lead locomotive | 0 is idle, 1 is full power | 3,960 ft |
| `Horn` | The lead locomotive | 1 | 7,920 ft |
| `LocoBell` | The lead locomotive | 1 | 1,320 ft |
| `Cars` | The point of the train nearest the cab | The train's speed as a share of 70 mph | 2,640 ft |
| `CrossingBell` | The crossing's signal (see below) | 1 | 1,000 ft |

- The horn is listed for one blast at a time and is absent in the gaps.
  Play the horn's release when it leaves the scene. The simulation times
  the pattern: long, long, short, long, begun 15 to 20 seconds before a
  public crossing, with the last blast held until the locomotive is on the
  crossing. There is no horn in a quiet zone.
- The distances are assumed values, set once in `SourceKind::hearing_ft`.
  The sound side may fade a source out sooner.
- The crossing bell and the gate one-shots stand where the crossing's
  signal is. A crossing with a mapped warning device sounds from that
  device: its `right_ft` may be positive, zero or negative, and its
  `ahead_ft` may put it short of the track or past it. A crossing with no
  mapped device sounds from the crossing itself: `right_ft` is 0, and
  `ahead_ft` is the distance to the track. That place is an
  approximation. Before 2026-12-31 every crossing bell stood 12 ft to the
  right. The scene's types did not change, and the interface is still
  version 1.
- With no mapped device, the bell stands on the road at the track. Its
  distance from the cab therefore reaches zero as the truck crosses: the
  review measured 0.07 ft. Before this change it was never under 12 ft.
  Floor the distance and the pan for a source this close.
- One crossing has one bell source. With several mapped devices, the
  simulation picks the one nearest the cab when the signal comes on, and
  the bell stays there until the signal goes off.
- `RouteCrossing` has a new field, `devices`. Code outside ff-core that
  builds a `RouteCrossing` field by field must add `devices: Vec::new()`
  or `..Default::default()`, or it does not compile.
- Each source has a `place`: the three distances, `closing_mph` (positive
  while the source and the cab close), `cover` (`Open`, `Town`, `Below`),
  and `on_bridge` (the track is on a bridge over the road here).

### One-shots: `scene.events`

An event is listed once, when it starts. Events collect in the scene until
the sound side takes them with `take_events`, so none is lost.

| `kind` | What it is | `owner` | `effort` |
|---|---|---|---|
| `Clack` | One axle group of the train crossing a joint or the road | The train | The train's speed as a share of 70 mph |
| `GateDown` | The gate arm starts down | The crossing | 1 |
| `GateUp` | The gate arm starts up | The crossing | 1 |
| `TireRail` | One axle group of the player's truck crossing the rails | The crossing | The truck's speed as a share of 70 mph |

The simulation adds at most 4 events in one step.

### Who makes the sound: `scene.trains` and `scene.crossings`

Look an `owner` up with `scene.train(owner)` or `scene.crossing(owner)`.

A train: `service` (`Freight` or `Passenger`), `horn` (the horn model),
`locomotives`, `cars`, `length_ft`, `speed_mph`, `phase` (`Approaching`,
`Passing`, `Departing`), and the `crossing` it is running at.

A crossing: `warning` (`Gates`, `Lights`, `Passive`), `bell` (`Electronic`
or `Mechanical`), `signal` (`Warning`, `Occupied`, `Clearing`), and
`on_route` (true where the player's own road crosses the track).

A passive crossing has no bell and no gates, so it has no `CrossingBell`
source and no gate events. An idle crossing is not in the scene.

### Which sound to play

The scene answers this with facts. The keys in the right-hand column are
proposals: the sound side names its own keys.

| Fact in the scene | Sound |
|---|---|
| `horn: NathanK5la` | Locomotive's `horn/nathan_k5la` and its release |
| `horn: NathanK3la` | Locomotive's `horn/nathan_k3la` and its release |
| `horn: LeslieS3l`, `LeslieS5t`, `WabcoE2` | Locomotive's `horn/leslie_s3l`, `horn/leslie_s5t`, `horn/wabco_e2` and their releases |
| `Engine`, by `effort` | `train/loco_idle_loop` at 0, `train/loco_power_loop` at 1 |
| `Cars`, `service: Freight`, by `train.cars_band()` | `train/cars_slow_loop` under 27.5 mph, `train/cars_mid_loop` under 47.5 mph, `train/cars_fast_loop` above |
| `Cars`, `service: Passenger` | `train/passenger_loop` |
| `Cars` with `place.on_bridge` | `train/overhead_loop` |
| `CrossingBell`, `bell: Electronic` | `train/crossing_ebell_loop` |
| `CrossingBell`, `bell: Mechanical` | Locomotive's `crossing/us_bell` |
| `LocoBell` | Locomotive's `loco/bell` |

The simulation picks the horn model: K5LA for road freight and passenger
trains in the United States, K3LA in Canada, and one of the three older
horns for a branch or short line. The pick is an assumption. No source
says which horn a given train carries.

The bell kind is an assumption too: a gated crossing gets the electronic
bell and a crossing with lights alone the mechanical one.

### What will not change without notice

`INTERFACE_VERSION` in `scene.rs` is 1. A change to a field or a meaning
raises it, and this file changes in the same commit. New kinds may be
added: `SourceKind`, `EventKind`, `Cover` and `HornModel` are marked
`non_exhaustive`, so a match on them needs a fallback arm.

## The scripted pass

`scene_fixture::stopped_at_gated_crossing(from_s, to_s)` returns the scene
at `to_s` with the one-shots that start in that window. It is a script,
not the simulation. Use it to build, measure and render before the
simulation is wired in, and in tests afterwards.

The truck is stopped 40 feet short of a gated crossing. A freight train of
2 locomotives and 30 cars comes from the left at 45 mph.

| Second | What happens |
|---|---|
| 0 | The crossing bell starts. |
| 3 | The gates start down. |
| 5 | The locomotive's bell starts. |
| 8 to 25 | The horn: long, long, short, and a long held to the crossing. |
| 25 | The head reaches the road. |
| 25 to 52.2 | One clack as each axle group crosses the road, 64 in all. |
| 27 | The locomotive's bell stops. |
| 52.2 | The tail clears. |
| 53.2 | The gates start up. |
| 60.2 | The crossing bell stops. |
| 75 | The script ends, with the train still within hearing. |

A scene converts to and from JSON (`serde`), so a pass can be written to a
file and read back.

## Hooks

On the feature branch since the first simulation slice was merged.

- `Trip::train_scene(&self) -> &SoundScene` and
  `Trip::take_train_events(&mut self) -> Vec<Event>`
  (`crates/ff-core/src/sim/trip_trains.rs`). The simulation fills the scene
  on every step of the drive.
- `crates/freight-fate/src/states/driving_train_sounds.rs` holds two
  functions on `DrivingState`. Both are empty, apart from one line that
  throws the one-shots away so that none piles up. The sound side fills
  them and owns the file:
  - `update_train_sounds(&mut self, ctx: &mut GameContext, dt: f64)` is
    called once a frame, straight after `update_traffic_sounds` in
    `states/driving_updates/frame.rs`.
  - `reset_train_sounds(&mut self, ctx: &mut GameContext)` is called when
    the pause menu opens, when it rebuilds, and when the drive ends.
- One setting, read by the sound side: `ctx.settings.trains_volume` runs
  from 0 to 1 and starts at 0.65. A settings file from before the feature
  starts at that player's "Outside sounds" level.
- **Changed on 2026-12-29 by the owner: there is no "Trains" selector.**
  `TrainsMode`, `Settings::trains_mode()`, `Trip::set_trains_mode` and the
  `mode` field of `RailInput` leave the feature branch in the simulation
  merge that follows this commit. A sound
  branch cut before that removal uses them in three places:
  `states/driving_train_sounds.rs` (the import and the `Off` condition),
  `audio/output/tests/trains.rs` (the import, the `mode` argument and the
  Sounds only and Off cases) and `docs/train-audio-audit.md` (one
  sentence). Delete them. Nothing replaces them: with no train near, the
  scene is empty.
- Two sounds are played by the simulation's side of the game, from sounds
  the game already has. Do not play them again: the green light sound
  (`events/ramp_light_green`) when a crossing releases the truck, and the
  collision sound (`vehicle/collision`) when a train and the truck meet.
- Every trip reads its railways from the map. Nebraska and Kansas have
  them so far: 70 crossings at grade, 204 places the track passes over or
  under, and 265 stretches beside the road.
- Agent server, for a capture in a real drive:
  - `start_at` takes the features `rail_crossing`, `rail_beside` and
    `rail_bridge`. On a route with railway records it stages the truck
    before the route's own first one. On a route with none it lays a
    hand-made railway. A `rail` object (`kind`, `ahead_mi`, `warning`,
    `train_due`) puts one at any mile.
  - The `train` tool acts on the drive under way: `due` (the next railway
    reached draws a train), `place` and `signal`.
  - The `trains` field of the STATE line reports the truck at the
    crossing, the crossing's signal, each train and the number
    of sources in the scene.
  - A real crossing to stage: US-77 from Lincoln, Nebraska to Junction
    City, Kansas, crossing `fra:813785H` near mile 73.2. It has gates and a
    60 mph line. Driven on 2026-12-30 from mile 71.6 with All assists: the
    truck stopped short of the line and pulled away when it cleared.

Patterns to copy, all on the branch:

- `crates/freight-fate/src/audio/hearken_traffic.rs`: positioned buses.
- `crates/freight-fate/src/states/driving_traffic_sounds.rs`: sources that
  follow their vehicles, slot by slot.
- `crates/freight-fate/src/audio/output/tests/`: tests that render the
  mixer's output and measure it.

"Learn game sounds" gains four entries, with this wording: "Train horn",
"Crossing bell", "Train passing", "Crossing gates". Its coverage test
(`tests/it/states_learn_sounds.rs`) must pass.

## Sounds to make

All are mono, 48 kHz, 24-bit WAV. Each is recorded or made as heard from
50 feet beside the track, unless the row says otherwise. No file carries
motion or a pitch slide. The game adds distance, direction and Doppler.

| Key | What it is | Length | Start and end |
|---|---|---|---|
| `train/crossing_ebell_loop` | Electronic crossing bell: the steady two-tone ring at a modern gated crossing | 4.0 s | Seamless loop. Whole strikes only. Level constant. |
| `train/crossing_gate_down` | Gate motor running and the arm coming to rest | 7 s | One shot. Starts on the motor. Ends on a soft stop with 0.3 s of tail. |
| `train/crossing_gate_up` | Gate motor raising the arm | 7 s | One shot. Ends when the motor stops. |
| `train/loco_idle_loop` | Road freight diesel at idle | 8 s | Seamless loop. No air release, no bell. |
| `train/loco_power_loop` | The same locomotive pulling hard at steady speed | 10 s | Seamless loop. Constant pitch. |
| `train/cars_slow_loop` | Freight cars rolling at 15 to 25 mph on welded rail | 12 s | Seamless loop. No single event a listener would notice repeating. |
| `train/cars_mid_loop` | The same at 30 to 45 mph | 12 s | Seamless loop. |
| `train/cars_fast_loop` | The same at 50 to 70 mph | 12 s | Seamless loop. |
| `train/axle_clack_1` to `_6` | One two-axle truck crossing a joint: two close hits | 0.35 to 0.5 s | One shots. Dry. Cut 5 ms before the first hit. Six takes that differ. |
| `train/passenger_loop` | A passenger train rolling at 60 to 79 mph: lighter cars and the hum of head-end power | 10 s | Seamless loop. |
| `train/tire_rail_1` to `_3` | One truck axle crossing a rail, heard in the cab: a short double thump | 0.25 s | One shots. Three takes. |
| `train/overhead_loop` | A freight train on a steel bridge, heard from the road below | 8 s | Seamless loop. Low rumble and girder ring. |

Rows the Locomotive sounds may already cover. The sound side decides, by
measuring and by a listening review:

- `train/loco_idle_loop` and `train/loco_power_loop`: Locomotive's
  `engine/diesel_two_stroke` (idle) and `engine/emd_power` or
  `engine/ge_power`. Its cuts are filtered for a cab. A trackside cut
  would be made again from the source video.
- `train/overhead_loop`: Locomotive's `rolling/bridge`, an 8 second loop
  of a girder bridge under a freight train.
- `train/axle_clack_*`: Locomotive's `rolling/impact`, one axle strike.

## Locomotive's sounds: licence check

Checked 2026-12-30 against `CREDITS.md` on branch `feat/v1-cab-audio`
(commit `f7f7ca8`) of `orinks-games/freight-fate-rail`. For each recording
the Wikimedia Commons file page was read, and the licence tag on that page
is quoted below. The exact cuts are in that repository's
`crates/ffl-tools/src/sounds/mod.rs`.

Cleared means the licence was read on the source page. It says nothing
about how a file sounds. No file was downloaded, played or measured.
Locomotive's files are mono Ogg Vorbis at 44.1 kHz, by its credits.

| Locomotive key | Source | Licence tag read | Status |
|---|---|---|---|
| `horn/nathan_k5la`, `release/nathan_k5la` | Commons `AirChime_K5LA.ogg`, own work by HarveyHenkelmann, 2009 | `cc-zero` | Cleared |
| `horn/leslie_s3l`, `release/leslie_s3l` | Commons `Leslie_S-3L.ogg`, same author | `cc-zero` | Cleared |
| `horn/leslie_s5t`, `release/leslie_s5t` | Commons `Leslie_S-5T.ogg`, same author | `cc-zero` | Cleared |
| `horn/wabco_e2`, `release/wabco_e2` | Commons `WABCO_E2.ogg`, same author | `cc-zero` | Cleared |
| `loco/bell`, `crossing/us_bell`, `crossing/mechanical_bell` | Commons `Striking_a_bell_15cm_large.ogg`, by stephan, moved from pdsounds.org | `PD-author`, `PD-pdsounds.org` | Cleared. The pdsounds.org page itself was not opened. |
| `world/passing_train` | Commons `Freight_train_passes_Phelan,_startles_Canadian_geese.flac`, own work by Extemporalist, 2021 | `self\|cc-zero` | Cleared. A whole pass with its own motion. The recording has geese in it. |
| `rolling/joints`, `rolling/impact` | Commons `Rail_Joint_sound_OER_MSE.ogg`, by Cassiopeia sweet, 2011 | `PD-self` | Cleared. It is a Japanese electric passenger train, not North American freight. |
| `rolling/flange_squeal` | Commons `Звук_при_работе_вагонного_замедлителя.ogg`, own work by Ural-66, 2017 | `self\|cc-zero` | Cleared. It is a hump yard retarder. |
| `rolling/welded`, `rolling/slow` | Commons `Complete_train_ride_4_minutes.ogg`, by stephan, moved from pdsounds.org | `PD-author`, `PD-pdsounds.org` | Cleared. Recorded inside a passenger train. |
| `crossing/euro_electronic` | Commons `Level_crossing_Belgium_2022.ogg`, own work by Bert76 | `self\|cc-zero` | Cleared. A Belgian signal, not for North America. |
| `engine/diesel_two_stroke`, `engine/emd_departure`, `engine/emd_power`, `engine/ge_power` | YouTube video `8ymROEyWl_g` by Trains21, 2021 | The YouTube page reads "Creative Commons Attribution license (reuse allowed)". Locomotive credits it as CC BY 3.0. | Cleared with attribution: the author, the source link, the licence link and the changes stay with the clips. The Commons copy's licence review has no reviewer yet. |
| `horn/nathan_k3la`, `release/nathan_k3la` | Made for Locomotive with OpenAI Sound. The take's hash is in `sound-specs/generated/sources.json`. | No third-party recording | The owner's own sound. It approximates a K3LA and is not a recording of one. |
| `rolling/bridge`, `rolling/tunnel` | Made for Locomotive with OpenAI Sound, same manifest | No third-party recording | The owner's own sounds. |
| `cab/brake_release`, `cab/independent_release`, `engine/diesel_room` | Freesound 146325 by themanitou | Not read: Freesound refuses cloud sessions | Unconfirmed. Not proposed for use here. |

Nothing was rejected on its licence. Two corrections to earlier notes: the
K3LA horn is an OpenAI Sound take, not a genny sound, and Locomotive's
optional `local/crossing/us_bell` is an OpenAI Sound take as well.

## Still open

- Every sound in "Sounds to make". None exists.
- Whether Locomotive's files serve as they are. They were cut for a cab at
  44.1 kHz. The sound side measures them and decides.
- Captures. The design names five test places for them (pairs 1, 3, 5, 6
  and 7 under "Test places"). Each capture needs the head position, the
  output (headphones or speakers) and its measurements written beside it.
- A listening review by the owner or a reviewer who can hear.
- Whether Hearken can low-pass a positioned loop live. In November it had
  no live low-pass for an unpositioned loop. Read Hearken's source before
  building `Cover::Below` and the window muffling.

## What the sound side waits on

- Nothing blocks a start. The hooks are in, and the scripted pass gives a
  scene without a drive.
- Railways outside Nebraska and Kansas. Elsewhere `start_at` lays a
  hand-made railway.

## The warning when no sound can carry it

In Quiet and Urgent only speech the game may leave "Train at the crossing."
to the bell and the horn, as it leaves a red light to the light's sound.
The warning must never be silent (owner, 2026-12-29). So the game speaks
it at every speech level unless the sound side has said, in this drive,
that its output can be heard. Silence is never the default.

The sound side says so through one field on `DrivingState`:

- `train_sounds_audible: bool`. The game's side sets it false when a drive
  starts, resumes or is staged, and never sets it true.
- `update_train_sounds` sets it each frame. Set it true only when a train
  sound started now would reach the player: a real sound device is open
  and has not been lost, the run is not headless or on a dummy driver, and
  the train mix is not muted or silenced. Set it false in every other
  case, and in `reset_train_sounds`.
- A sound branch that never sets the field is safe: both crossing calls
  are then spoken at every speech level.

The game's side, in `states/driving_trains.rs`, leaves the call to the
sounds only when all of these hold: the field is true, "Trains volume" is
above zero, the master volume is above zero, and the crossing has a bell
or a sounded horn. No sound code is read for that. The Learn game sounds
entry is no longer part of the test.

This field is an addition to the hooks, not a change to interface version
1 in `scene.rs`. If the sound side adds another case in which a crossing
bell or a horn does not play, make the field false for it.
