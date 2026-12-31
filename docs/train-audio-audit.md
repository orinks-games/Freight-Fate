# Train effects and listening checks

See [the authenticity review](train-authenticity.md) for the candidate changes. The capture tables and file totals below describe the earlier 5d97f974 build.

The RC connects [the train sound handoff](train-sound-handoff.md)
to mapped crossings during ordinary trips.
Use Learn game sounds → Trains to try the horn, crossing
bell, passing train and gates.

## Files and rights

[The manifest](train-sound-manifest.json) lists each key, filename and
SHA-256 inside `sounds.pak`. The RC uses 48,000 Hz mono Ogg Vorbis
(libvorbis quality 6). Frame ranges include the first index and exclude the
last. Null means play once to the end. The sealed variant has the same
duration and sample alignment as the clear one. Its source entry points
back to the corresponding clear master. See [credits](../assets/sounds/CREDITS.md)
for recording page links, rights, authors and changes.

The 12 groups in the handoff include six distinct two-axle cuts and three
in-cab tire impacts. Five horn sustains start with their own attack and
return to a later frame. Each has a dedicated release. The electronic
crossing bell has eight strikes in four seconds. The mechanical bell
uses six strikes in four seconds, an assumed slower rhythm made from
the public domain strike.
The locomotive strikes six times in 3.3 seconds using Locomotive's
specified 0.55 second interval. The S3L sustain now lasts 3.636 seconds.
It crossfades several phase-matched sections of the original hold. Approach
and departure are movements of the same sounds. No prerecorded pass or baked-in pitch sweep plays.

The pinned pack lacks these files. Keep them loose on the feature branch.
Rebuild the effects pack locally with the existing packer to test them.
No pack URL or release pin changes here.

## Driving and Learn game sounds

Both driving hooks call the mixer.
They read the cab window and Trains volume each frame and drain one-shots
even when muted. A pause, a zero level or a co-driver jump stops all active
train sounds. Rail encounters happen in ordinary trucking.
The menu uses the train level for all four previews. The gates preview
plays three seconds of each direction. Driving plays each full seven-second
file unless interrupted.

The test `audio::output::tests::trains::train_hooks_drain_once_and_reset_on_pause_and_mute`
uses the simulator’s test placement API, a stopped driving state,
`Trip::set_route_rail` and the game's native Kira main track. It exercises
the trip and the audio hooks in isolation from road navigation. Its test
railway exists only in memory. It does not establish that any real route
has a crossing. The v1 script schedules the gate motor three seconds after
the bell. The simulation issues GateDown at the start of the warning. The mixer follows the event in each case.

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
Two-stroke is the default. The E2 slot currently auditions a K5LA in normal driving. The scene retains its original identifier. Four-stroke and inverter layers can be
selected explicitly for auditions. Do not infer electrification from
passenger service.

An ordinary point uses 50 divided by distance in feet, capped at unity.
For a line it is the square root of that gain. Town multiplies it by
0.63. Below multiplies it by 0.52 and uses the filtered track. Tunnel
has no output. For an active warning on the driver's own road, the
horn and crossing bell use a longer reach. Their gain is the radius
divided by the hypotenuse of radius and distance. The radius is 1,450
feet for the horn and 260 feet for the bell. A closed window retains
38 percent of the clear layer plus 58 percent of the filtered one.
These are mix decisions for warning clarity. They have no effect on
horn timing, quiet zones, the stopping rule or the simulation's hearing
limits. A moving gate tracks its own signal mast. Both layers of a
release follow the locomotive as it moves and the window changes.

The Doppler factor uses closing speed in mph and an
assumed 767 mph sound speed with a 0.88 to 1.12 clamp. The clack's
own playback speed also reflects the axle group's speed.

Each source uses the traffic headphone processor at its horizontal
bearing, or the output panner for speakers. The pinned Hearken insert
has one processor per voice. To keep binaural direction and filtering
together, aligned clear and low-passed layers play simultaneously and
change gains as the window moves. This costs two tracks per loop and
four for the idle/power blend. Gate and axle events use one track each.
The horn release keeps both layers. The renderer retains at most 24 handles plus short
outgoing fades. Crossing warnings outrank gates and tire sounds,
followed by engines, cars, bell and horn tails, then incidental
clatter. The normal fixture uses ten sustained tracks at its busiest.
The train mixer trims the sum of requested gains above 1.9.

## Spoken crossing warnings

Keep both existing calls, “Train at the crossing.” and “Train coming.
Clear the crossing.”, at every speech level including Quiet and Urgent
only. The simulation decides when each applies. The audio update and
reset hooks always set `train_sounds_audible` to false. The scene and
events still go through the mixer at the selected volume.

Speech handles crossing events before the next audio update. The v1
flag cannot identify which crossing produced a sound or whether the
player received it. Even a working mixer can produce a silent block at
onset or lose it during suspension. A rendered horn at one crossing
therefore cannot authorize skipping the next warning at either crossing.

## Reproduce the listening checks

From the repository root on Linux, using the pinned Rust toolchain and
native dependencies described in CLAUDE.md, run

```sh
FREIGHT_FATE_NO_SPEECH=1 SDL_AUDIODRIVER=dummy SDL_VIDEODRIVER=dummy \
FREIGHT_FATE_AUDIT_DIR="$PWD/target/train-audit" \
cargo test --locked -p freight-fate --lib -- audio::trains:: audio::output::tests::trains:: --nocapture
```

The tests use the native Hearken/Kira offline backend at 48 kHz with
linear gain, balance panning and the headphone insert. They measure
the rendered signal before PCM16 export. The scripted scene is the
shared fixture, stepped every 2,432 frames. The cab faces the rails
40 feet away. The train approaches from the left at 45 mph and leaves
to the right. The driver's window is 86 percent open, Trains volume
is 65 percent and the master is at unity. No truck or speech plays
over the four scripted captures. A separate check changes speech duck and window
on a held horn.

- `grade.wav` follows the full 75-second script with four horn blasts,
  two gate events and 64 axle groups.
- `overhead.wav` raises the track 26 feet and uses the bridge loop.
- `below.wav` lowers it 26 feet and applies below-road cover.
- `passenger.wav` uses a Canadian horn and passenger cars with electric
  power selected for this test.

The last three are controlled audio comparisons using the same motion.
They omit the crossing equipment. Both bridge comparisons omit the
horn and locomotive bell. The commands also write a second set of files
using the agent server wrapper, including mapped drives with the truck.

## Native output

Linux, default features, simulation and map at `f4baf9bd0`. All levels
are dBFS in the unamplified stereo PCM16 files. Peak is the largest
absolute sample across both channels in 74.987 seconds. Other columns
use RMS across both channels. The last column measures passage after
a fourth-order Butterworth high-pass at 2 kHz.

| Pass | Peak | Approach 0–8 s | Passage 23–31 s | Cars 37–45 s | Departure 66–74 s | Passage above 2 kHz |
|---|---:|---:|---:|---:|---:|---:|
| Gated freight | −9.5 | −33.0 | −26.8 | −29.7 | −46.4 | −38.6 |
| Freight overhead | −13.6 | −46.6 | −32.0 | −30.8 | −45.3 | −45.6 |
| Freight below | −23.4 | −55.8 | −40.9 | −40.0 | −54.7 | −72.5 |
| Passenger | −14.1 | −46.7 | −31.1 | −31.0 | −45.3 | −43.5 |

Overhead, the left channel led by 4.0 dB at 19–23 seconds. The right
channel led by 4.0 dB at 55–59 seconds. A low component in that pass
moved from 93.5 Hz at 12–19 seconds to 88.1 Hz at 38–45 seconds and
83.1 Hz at 61–68 seconds. Each pass had 64 axle events. Frequencies
use the left channel, a Hann window and a 0.1 Hz FFT grid.

### Closed cab with other sounds

`train_approach_over_diesel_rain_and_traffic` holds the approach horn at
the 9.1 second position. It uses the interstate condo truck at 1,350 rpm
and 75 percent throttle, Trains volume 65 percent, roof rain gain 0.42
and distant freeway gain 0.35. Only the named layers play in each row.
The two RMS columns use seconds 0.5–2.4. The band uses a fourth-order
Butterworth bandpass. Peak includes startup.

| Capture | Peak | RMS | 500–2,500 Hz RMS |
|---|---:|---:|---:|
| engine | −16.89 | −27.74 | −36.05 |
| warning (K5LA alone) | −14.19 | −26.74 | −27.91 |
| road (engine, rain, traffic) | −15.57 | −27.47 | −35.37 |
| together | −11.32 | −24.15 | −27.16 |
| duck (same, speech multiplier 0.5) | −17.55 | −30.01 | −33.01 |
| mono (same, multiplier 1) | −12.78 | −24.72 | −28.07 |

The isolated horn exceeded the road mix by 7.46 dB in the measured band.
A 776.5 Hz horn partial rose to 824.9 Hz, consistent with 45 mph closing
speed. Mono channels matched after settling. The half-gain speech duck
reduced the total by 5.86 dB. No screen reader was mixed in. These
measurements cannot establish intelligibility or subjective realism.

### Mapped drives through install_ears

`train_mapped_encounters_through_the_drive_and_main_track` uses the
game's drive rig with full lane keeping, 45 mph cruise, headphones and
Urgent only speech. It requests a train draw with `due` and takes the
rail records from the route. Audio goes through the installed TeeAudio
wrapper, Hearken and Kira. Each WAV has a matching 50 ms CSV trace.

| Route and FRA record | Duration | Peak | Result |
|---|---:|---:|---|
| US-77 toward Junction City, 813785H | 82.15 s | −10.28 | One spoken warning, both gate directions, horn and electronic bell |
| US-30 toward Grand Island, 920350G | 5.85 s | −13.94 | Track below the road |
| US-385 toward Sidney, 089035A | 103.60 s | −10.11 | Train on bridge and overhead loop confirmed |

On US-77 the hold began at 11.1 seconds. Speed fell below 0.5 mph at
45.4 seconds. The last held position was 32.5 feet short. The hold
ended after 66.45 seconds, cruise resumed and the truck passed the
rail position at 68.2 seconds. It reached 27.56 mph by the end.
Neither separation triggered a rail hold, crossing equipment or a
spoken train warning. US-385 includes a road stop and an intersection
where route mileage advances in one step. All three finished without
a train collision or damage. The spoken call is counted in the driving
log. The WAVs contain only the game mix.

The regression tests cover a silent first sample, 1.25 seconds with
no further callback, a block discarded during suspension, valid silent
horn replacements and two crossings with only one horn. They also
cover device loss and reopening, missing clips, headless playback,
mute and reset. These are controlled tests. Physical unplug and
recovery and headphone listening remain manual checks.

### File checks

The 61 loose files total 37,841,400 bytes. There are 34 loops and 27
one-shots. The largest sample peak of any asset was −3.74 dBFS. At every
loop boundary the absolute step from the final sample to the return
sample was less than 0.8 times that file's 99th percentile absolute
step between neighboring samples. This checks for discontinuities. A
listening review is still needed for changes in tone or repeated details.
Counting peaks in the 5 ms RMS envelopes gave 120 strikes per minute
for the electronic bell, 90 for the mechanical bell and 109 for the
locomotive bell before Doppler.
