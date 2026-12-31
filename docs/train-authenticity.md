# Train sounds in the crossing release candidate

The 81-second preview used the original mix in #1148 at 5d97f974.
The revised mix keeps the simulation's timing and uses the K5LA for
the local train's WabcoE2 slot. The standard effects pack includes all
61 cuts as mono 48 kHz Ogg Vorbis at quality 6. The four-stroke pair
shares a five-millisecond rotation to smooth the decoded loop seam.
The source recordings and listening tests stay outside the pack.

## What was in the preview

- Both Marysville excerpts used the WABCO E2 air horn and its matching release.
  Both seeds drew local train 2. The new candidate uses the existing US K5LA
  and its corresponding cab layer and release for that assumed equipment slot.
  This trades one legacy variation for a more recognizable freight chord.
- The two-train exercise used K5LA. The second train reaches the truck near the
  end of the preview. The impact uses the game's existing OpenAI Sound collision
  effect. The release chime is a game cue.
- US-9 was already occupied. No approach horn started in that excerpt. I-95
  started the passenger car and engine layers without a crossing horn. The
  electronic cue nearby also played with all train keys suppressed.

Rail's metadata credits HarveyHenkelmann's recordings of individual air horns.
It does not identify a locomotive on the Kansas route, or establish whether
the horns were mounted on moving trains when recorded. The five attack excerpts
in the original trucking build each correlated above 0.99999 with the matching
first 400 ms of the Rail cut after conversion to 48 kHz. That establishes the
source lineage, not the listener's impression of the sound.

## All 61 files

Counts include both clear and sealed versions where present. The 1.1 kHz
sealed layers remain aligned with their clear counterparts. See the
[file manifest](train-sound-manifest.json) for exact keys and SHA-256 values,
and [credits](../assets/sounds/CREDITS.md#trains-and-crossings) for source
links, authors and terms. Rail references below are from
[Locomotive f7f7ca8](https://github.com/orinks-games/freight-fate-rail/blob/f7f7ca8307b1221d37a69d116c9bd88efdd6ea35/CREDITS.md).

| Family | Files | Listening decision and provenance |
|---|---:|---|
| horn_us, release_us | 4 | Keep HarveyHenkelmann’s CC0 K5LA. The separate chimes remain clear over cab noise. Use also for the old E2 slot. |
| horn_e2, release_e2 | 4 | Retain files for comparison. Bypass the thin single note during normal driving. HarveyHenkelmann, CC0. |
| horn_s3l, release_s3l | 4 | Keep the wavering Leslie chord and extended sustain. HarveyHenkelmann, CC0. |
| horn_s5t, release_s5t | 4 | Keep the harsher Leslie chord for short-line variety. HarveyHenkelmann, CC0. |
| horn_ca, release_ca | 4 | azumarill's VIA Rail horn recording, CC0. One sustained blast and its own cutoff. The Canadian slot covers passenger and non-local freight services. The actual horn model is unverified. |
| crossing_ebell_loop | 2 | Change the nearly pure electronic ping. Blend the existing model with the aligned attack from stephan's public-domain Rail US bell. Keep 120 strikes/minute. |
| crossing_mechanical_loop | 2 | Six recorded warning bell strikes from mycompasstv, CC0. Retain the 90/minute cadence for signals with lights. The source's location and mechanism are unverified. |
| loco_bell_loop | 2 | Keep stephan’s repitched strike at a separate 0.55 s interval. |
| crossing_gate_down, crossing_gate_up | 2 | Vary load and expose gear detail in the synthesized motor. Retain seven-second travel and the distinct stops. A real mechanism recording is still preferable. |
| loco_idle_loop, loco_power_loop, loco_four_loop | 6 | Replace generated/synthetic drones with Trains21's credited CC BY 3.0 recordings via Rail. The power recording can include neighboring equipment. |
| electric_loop | 2 | Add stephan's public-domain stationary motor to Rail's generated inverter and traction layers. Audition only until the scene specifies propulsion. |
| cars_slow_loop, cars_mid_loop, cars_fast_loop | 6 | Rebalance the airy beds with Rail's slow wheel texture. Both source cuts are from stephan’s public-domain onboard ride. The speed bands and metal/air synthesis remain. These are approximations of freight. |
| axle_clack_1 through 6 | 12 | Expose more of Cassiopeia sweet's public-domain joint impact from a Japanese passenger train. Vary pitch and spacing within each pair. Keep the simulation's axle schedule. |
| passenger_loop | 2 | Add Rail’s slow rolling texture and increase the moving layer from 0.39 to 0.62. Public-domain ride plus generated inverter and synthesis. Still subtle in a closed cab. |
| overhead_loop | 2 | Add the ride texture to the existing bridge bed. The girder sound is an OpenAI Sound effect. |
| tire_rail_1 through 3 | 3 | Keep the short modeled cab thumps. They follow actual truck axle groups and remain different from train clacks. |

## Boundaries and follow-up

The Canadian horn uses 32.135–35.145 s of Freesound 760516, with a
110 ms crossfade into the existing 180 ms loop point. Its separate release
uses 35.530–36.180 s. The chord stays near 606 and 909 Hz during the hold.
The mixer supplies motion and each blast's timing. The VIA recording is
a proxy for freight on the shared slot. Local horns keep their own selection.

Freesound 457125 supplies six strikes between 1.61 and 3.85 s. Overlapping
sections of each strike's own ring extend its decay at the original pitch.
Gated crossings keep the electronic bell and modeled motors. The Glendale
recording has other sounds over the gate motion, and the freight pass already
contains a moving horn. Both remain listening references only.

The v1 scene supplies service and speed without an electrification flag. The
ordinary drive uses the two-stroke profile even for the Northeast Corridor.
Four-stroke and electric sounds are available to the mixer for explicit tests.
No new selector or unsupported assumption about propulsion was added.
The I-95 passenger run does not demonstrate electric traction.

The CC0 Phelan pass from Extemporalist contains a fixed approach, other sounds
and a departure. Playing it as a moving bed would impose a second trajectory.
Rail's hump retarder, station ambience and compressed-air effects do not
establish a braking event. The simulation has no coupler, slack, braking or
air-valve event. Do not fire those sounds on a timer. The shared collision and
clearance cues were left intact. The two-train test uses controlled motion,
not a second collision on every trip.

Approval depends on the owner's listening verdict. Headphone direction,
hardware recovery, real screen-reader overlap and the licensed trucking pack
need separate checks. The native offline tests use loose effects and a speech
transcript. The earlier pinned pack lacks the new train assets.
