# Train effects and listening checks

This draft is based on [the train sound handoff](train-sound-handoff.md),
interface version 1. It includes no map data, train scheduler, new traffic
rule or speech. Use Learn game sounds → Trains to try the horn, crossing
bell, passing train and gates.

## Files and rights

[The manifest](train-sound-manifest.json) lists the key relative to
`assets/sounds/`. Append `.wav` for the filename. Each file is 48,000 Hz
mono signed PCM24. Frame ranges include the first index and exclude the
last. Null means play once to the end. The sealed variant has the same
duration and sample alignment as the clear one. Its source entry points
back to the corresponding clear master. See [credits](../assets/sounds/CREDITS.md)
for recording page links, rights, authors and changes.

The 12 groups in the handoff include six distinct two-axle cuts and three
in-cab tire impacts. Five horn sustains start with their own attack and
return to a later frame. Each has a dedicated release. The electronic
crossing bell has eight strikes in four seconds. The slower mechanical
texture uses a separate recording. Approach and departure are movements
of the same sounds. No prerecorded pass or baked-in pitch sweep plays.

The pinned pack lacks these files. Keep them loose on the feature branch.
Rebuild the effects pack locally with the existing packer to test them.
No pack URL or release pin changes here.

## Driving and Learn game sounds

The driving hooks from the first simulation slice now call the mixer.
They read the cab window and Trains volume each frame and drain one-shots
even when muted. A pause, Trains Off, a zero level or a co-driver jump
stops the active sounds. Sounds only uses the same rendering path as On.
The menu uses the train level for all four previews. The gates preview
plays three seconds of each direction. Driving plays each full seven-second
file unless interrupted.

The test `audio::output::tests::trains::train_hooks_drain_once_and_reset_on_pause_mute_and_off`
uses the simulator’s test placement API, a stopped driving state,
`Trip::set_route_rail` and the game's native Kira main track. It exercises
the trip and the audio hooks in isolation from road navigation. Its test
railway exists only in memory. It does not establish that any real route
has a crossing. The v1 script schedules the gate motor three seconds after
the bell. The first simulation slice issues GateDown at the start of the
warning. The mixer follows the event in each case.

## Audio path

`Audio::train_scene` takes the current scene, the events drained since
the previous frame and a mix. Call it even if the scene has emptied.
The caller drains events once. The renderer never infers an active
crossing from nearby track. The sim owns horn starts, silences, stops
and the number of axle groups. For a passive crossing the renderer also
rejects a stray bell or gate command.

Use the driver's glass fraction (0 closed, 1 open) and Trains volume
(0 to 1). The exterior views hear the open layers. Zero volume aborts
all tracks, including gate travel. The mixer follows the master and
speech duck independently of Outside sounds volume. The initial
interface supplies service and horn model but no propulsion type.
Two-stroke is the default. Four-stroke and inverter layers can be
selected explicitly for auditions. Do not infer electrification from
passenger service.

The point gain is 50 divided by distance in feet, capped at unity.
For a line it is the square root of that gain. Town multiplies it by
0.63. Below multiplies it by 0.52 and uses the filtered track. Tunnel
has no output. The Doppler factor uses closing speed in mph and an
assumed 767 mph sound speed with a 0.88 to 1.12 clamp. The clack's
own playback speed also reflects the axle group's speed.

Each source uses the traffic headphone processor at its horizontal
bearing, or the output panner for speakers. The pinned Hearken insert
has one processor per voice. To keep binaural direction and filtering
together, aligned clear and low-passed layers play simultaneously and
change gains as the window moves. This costs two tracks per loop and
four for the idle/power blend. A gate, axle event or individual release
uses one track. The renderer retains at most 24 handles plus short
outgoing fades. Crossing warnings outrank gates and tire sounds,
followed by engines, cars, bell and horn tails, then incidental
clatter. The normal fixture uses ten sustained tracks at its busiest.
The train mixer trims the sum of requested gains above 1.9.

## Reproduce the listening checks

From the repository root on Linux, using the pinned Rust toolchain and
native dependencies described in CLAUDE.md, run

```sh
FREIGHT_FATE_NO_SPEECH=1 SDL_AUDIODRIVER=dummy SDL_VIDEODRIVER=dummy \
FREIGHT_FATE_AUDIT_DIR="$PWD/target/train-audit" \
cargo test --locked -p freight-fate --lib audio::trains -- --nocapture
```

The tests use the native Hearken/Kira offline backend at 48 kHz with
linear gain, balance panning and the headphone insert. They measure
the rendered signal before PCM16 export. The scripted scene is the
shared fixture, stepped every 2,432 frames. The cab faces the rails
40 feet away. The train approaches from the left at 45 mph and leaves
to the right. The driver's window is 86 percent open, Trains volume
is 65 percent and the master is at unity. No truck or speech plays
over these captures. A separate check changes speech duck and window
on a held horn.

- `grade.wav` follows the full 75-second script with four horn blasts,
  two gate events and 64 axle groups.
- `overhead.wav` raises the track 26 feet and uses the bridge loop.
- `below.wav` lowers it 26 feet and applies below-road cover.
- `passenger.wav` uses a Canadian horn and passenger cars with electric
  power selected for this test.

The last three are controlled audio comparisons using the same motion.
They omit the crossing equipment. Both bridge comparisons omit the
horn and locomotive bell. No test creates a crossing on a real road.
The real-place comparisons, road pacing and owner listening review are
separate acceptance checks.

## Measured output

The first Linux capture used the setup above. Figures are dBFS from
the unamplified stereo WAVs. Peak is the largest absolute sample across
both channels in 75 seconds. The other columns use RMS across both
channels in the named intervals. The last column measures passage
after a fourth-order Butterworth high-pass at 2 kHz.

| Pass | Peak | Approach 0–8 s | Passage 23–31 s | Cars 37–45 s | Departure 66–74 s | Passage above 2 kHz |
|---|---:|---:|---:|---:|---:|---:|
| Gated freight | −12.9 | −35.6 | −30.9 | −30.7 | −46.4 | −43.0 |
| Freight overhead | −13.6 | −46.6 | −32.0 | −30.8 | −45.3 | −45.6 |
| Freight below | −23.4 | −55.8 | −40.9 | −40.0 | −54.7 | −72.5 |
| Passenger | −14.1 | −46.7 | −31.1 | −31.0 | −45.3 | −43.4 |

With the overhead track the left channel led by 4.0 dB at 19–23 seconds.
The right channel led by 4.0 dB at 55–59 seconds. Only the gated capture
had a stationary bell and gate travel. Each pass had 64 axle events.

The 61 loose files total 36,645,840 bytes. There are 34 loops and 27
one-shots. The largest sample peak of any asset was −3.74 dBFS. At every
loop boundary the absolute step from the final sample to the return
sample was less than 0.8 times that file's 99th percentile absolute
step between neighboring samples. This checks for discontinuities. A
listening review is still needed for changes in tone or repeated details.
