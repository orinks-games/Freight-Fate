# Sound and Music Credits

Sound effects in this directory come from a few sources, documented per file in
the tables below: original effects created for Freight Fate (no third-party
recordings or samples), weather and road loops produced with ElevenLabs sound
effects tooling, driving sounds cut from
commercially licensed sample libraries (see "Licensed Driving Sounds" below),
and outdoor recordings from OpenGameArt, Freesound and Free Sounds Library under
CC0 or CC BY, credited below.
The main menu, Open Road, and Night Haul themes are Suno remakes created by the project owner. The July 2026 radio-station batch
(fifty-two tracks marked "2026-07 Zero batch" below) was composed with Suno V5
through the
Zero capability marketplace, with original lyrics written for Freight Fate;
those tracks are subject to the applicable Suno terms for the generating
account.

The original sound_lib weather loops were generated for Freight Fate with
ElevenLabs sound effects tooling. They remain available as fallbacks.

## Cab and roadside field recordings

OpenAI Sound provided original pickup exhaust, motorhome fan and engine
shutdown recordings. We combined short sections with the existing vehicle
loops and each engine family's own idle.

Free Sounds Library shares the following recordings under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Freight Fate uses
excerpts from the creator's downloads. We cut, retimed, filtered and mixed
the recordings for the individual sounds below.

- [Truck Engine Start Sound](https://www.freesoundslibrary.com/truck-engine-start-sound/)
  ([video](https://www.youtube.com/watch?v=QgDruaZ9FuQ)) supplies part of
  the engine catching and winding down in all eight truck families.
- [Motorcycle Engine Sound Effect](https://www.freesoundslibrary.com/motorcycle-engine-sound-effect/)
  ([video](https://www.youtube.com/watch?v=AxCCHNJWywY)) adds exhaust detail
  to both passing motorcycles.
- [Inside Car While Raining](https://www.freesoundslibrary.com/inside-car-while-raining/)
  ([video](https://www.youtube.com/watch?v=2xbbzn76lwc)) provides separate
  passages for light drops on the windshield and the roof.
- [Mourning Dove Sound Effect](https://www.freesoundslibrary.com/mourning-dove-sound-effect/)
  ([video](https://www.youtube.com/watch?v=iQwnDl7T3h4)) is the dawn dove call.

The following Freesound contributors released their recordings under
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).

- YellowJacketStudios recorded the Ford LTL 9000
  [starting](https://freesound.org/people/YellowJacketStudios/sounds/435656/)
  and [stopping](https://freesound.org/people/YellowJacketStudios/sounds/435667/).
  The truck starters and shutdowns, auxiliary starter, several truck detail
  layers and passing diesels use edited sections.
- [Truck engines by kyles](https://freesound.org/people/kyles/sounds/637922/)
  add diesel firing detail during ignition, in selected cabs and in traffic.
  [Van Engine Start then Idle by joeffl](https://freesound.org/people/joeffl/sounds/842194/)
  contributes to the smaller trucks, RV, SUVs and van.
- LeonardoPaoletti recorded rain on the
  [windshield](https://freesound.org/people/LeonardoPaoletti/sounds/168556/)
  and [hood](https://freesound.org/people/LeonardoPaoletti/sounds/168557/).
  [Ice storm by tammarpokk](https://freesound.org/people/tammarpokk/sounds/420596/)
  adds individual impacts to light and freezing rain.
  [Rain and hail by AlaskanMariner](https://freesound.org/people/AlaskanMariner/sounds/805118/)
  adds the harder patter of sleet.
- [Spring birds by hargissssound](https://freesound.org/people/hargissssound/sounds/683566/)
  accompany daytime travel. [Frog calls by flapknot](https://freesound.org/people/flapknot/sounds/191505/)
  and [Redwing Blackbird by greysound](https://freesound.org/people/greysound/sounds/583608/)
  supply the individual waterside calls.

The cab weather mix combines field recordings with original OpenAI Sound
effects. The new stereo loops run at 48 kHz.

- `cab/drops_{light,medium,heavy,ice}.ogg` carries windshield impacts.
  Heavier rain and sleet include material from derjuli credited below.
- `weather/cab_roof_{light,heavy,ice}.ogg` carries rain overhead.
  The heavy roof layer includes material from Borgory credited below.
- `weather/crosswind.ogg` and `weather/snow_gust.ogg` use separate wind
  edits. `weather/distant_roll.ogg` is a single thunder event.
- OpenAI Sound generated the rain on the loading canopy in
  `weather/dock_canopy.ogg` and on open concrete in `weather/yard_rain.ogg`.
  The canopy mix includes short reflections from the dock.
- `vehicle/slipstream.ogg` uses air flowing around the cab from OpenAI
  Sound. A longer stereo edit evens out the wind on the two sides of the
  cab so it doesn't suggest another vehicle passing on the right.

The original project sound effects, and the ElevenLabs-generated assets
(original project assets subject to the applicable ElevenLabs terms for the
generating account), are part of Freight Fate and covered by the project's
PolyForm Noncommercial License (see `LICENSE` at the repository root): free to
use and share for noncommercial purposes, all other rights reserved by the
project owner. They are not dedicated to the public domain.

[Darren Duff](https://darrenduff.com/) shared the original driver yawn and
Classic engine recordings. The project owner confirmed permission to
distribute these recordings in Freight Fate. Both the fatigue warning and
Learn game sounds use the original yawn.

## Vehicle Sounds

| Sound | File | Description |
| --- | --- | --- |
| Classic truck idle | `engine_classic/idle.ogg` | Original in-cab idle loop shared by Darren Duff. |
| Classic truck start | `engine/start.ogg` | Original in-cab starter shared by Darren Duff, centered with DC offset removed. |
| Classic truck shutdown | `engine/shutdown.ogg` | Original in-cab shutdown shared by Darren Duff, centered with a 3 dB gain adjustment. |
| Gear shift, interior and automatic bank | `vehicle/gear_shift.ogg`, `vehicle/shift_auto_01.ogg` to `_15` | Real in-cab mechanical shift cuts from CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/) Freesound recordings: "Ford 115 T350 - Gearstickwav" by Sadiquecat (https://freesound.org/people/Sadiquecat/sounds/819019/) and "busshift.wav" by Mihacappy (https://freesound.org/people/Mihacappy/sounds/803768/), soft-limited and LUFS-matched on 2026-12-03 |
| Automatic shift in the cab | `vehicle/shift_cab_01.ogg` through `vehicle/shift_cab_08.ogg` | Original pneumatic valve, air discharge and gear actuator sounds generated with OpenAI Sound for Freight Fate. Eight short variations combine the vent sound and the gear engaging. The turbo has its own separate recording. |
| Parking brake release, interior | `vehicle/brake_release.ogg` | Uses the same original OpenAI Sound recording as `action/brake_release.ogg`. |
| Parking brake set, interior | `vehicle/brake_set.ogg` | Uses the same original OpenAI Sound recording as `action/brake_set.ogg`. |
| Air dryer purge | `vehicle/air_dryer_purge.ogg` | ElevenLabs-generated compressor cut-out purge, played when air pressure is ready |
| Menu controls and feedback | `action/ui_{menu_move,menu_select,menu_back,menu_open,tick,notify,warning,error,pause,unpause,cash,job_complete,level_up}.ogg` | Original button, dial, latch and dashboard tones generated with OpenAI Sound for Freight Fate. Cut, layered and balanced for repeated presses alongside speech. |
| Road edges and markings | `action/{edge_clip,edge_strip,edge_shoulder,lane_line_cross,rumble_strip,transverse_strips}.ogg` | OpenAI Sound tire impacts, gravel and road textures edited for each wheel contact and strip pattern. |
| Windshield fog, frost and clearing | `action/{fog_cue,frost_cue,glass_clear}.ogg` | Original OpenAI Sound vent and ice takes for Freight Fate. The clear cue adds the dashboard’s rising two-note confirmation. |
| Driver fatigue | `driver/yawn.ogg` and `action/yawn.ogg` | Original driver yawn shared by Darren Duff, used with permission for Freight Fate. |
| Patrol car | `action/police_siren.ogg` | Two original OpenAI Sound siren takes. Two short yelps lead into a wail that sustains between 0.60 and 3.40 seconds. |
| Air, brakes and controls | `action/{air_pressurize,air_dryer_purge_cab,low_air_buzzer,brake_set,brake_release,brake_air,ebrake,tire_screech,gear_shift,gear_grind}.ogg` | Original OpenAI Sound effects mixed for the cab. Some in-cab cuts use the MIT KEMAR measurements below. Older vehicle sounds remain as fallbacks where available. |
| Turn signal lever | `action/signal_engage.ogg`, `action/turn_signal_off.ogg` | Edited OpenAI Sound switch and detent recordings placed near the steering wheel with MIT KEMAR measurements. The separate flasher ticks toward the signaled side. |
| Dashboard flasher | `action/turn_signal.ogg` | Original in-cab indicator generated with OpenAI Sound. A paired relay tick and softer return are separate from the lever. |
| Foot brake pedal | `action/brake_apply_01.ogg` through `_06.ogg` | Six edits of pedal, valve and air-line sounds generated with OpenAI Sound and placed below the dashboard using the MIT KEMAR measurements. The first is also `action/brake_air.ogg`. The game shuffles the six presses. Older packs can still use the licensed clunks or the single air sound. |
| Mono direction taps | `guide/mono_{left,right}.ogg` | An OpenAI Sound relay resonance edited to one low tap for left and two higher taps for right. |
| Driver assistance and enforcement | `action/{keeper_lock,curve_servo,blind_spot_chirp,lane_keep_dropout,signature}.ogg` | Instrument speaker and relay sounds generated with OpenAI Sound, tuned and cut into the matching rising, falling and repeated patterns. |
| Lane guide | `action/lane_guide_tone.ogg` | Sustained resonance from an OpenAI Sound relay take, levelled and looped at the guide’s original pitch. |
| Dashboard alerts and navigation | `action/{hazard_warning,hazard_clear,traffic_slowing,turn_ahead,turn_left,turn_right,inspection_warning,weigh_station_warning,scale_green,scale_red,ramp_light_green,ramp_light_red,construction_zone,lane_centered,overspeed_chime}.ogg` | Dashboard chimes, transponder beeps and switch recordings generated with OpenAI Sound for Freight Fate. Each signal has its own pitch, rhythm or attack. Steering and turn information survives a mono mix. |
| Brakes, reversing and impacts | `action/{brake_squeal,brake_hiss_bed,splitter_click,reverse,collision,spike_strip}.ogg` | OpenAI Sound recordings of brakes, compressed air, switchgear, a backup alarm, tires, metal and glass. Edited with cab reflections and MIT KEMAR measurements. |
| Low air buzzer | `vehicle/low_air_buzzer.ogg` | ElevenLabs-generated low-air-pressure / spring-brake warning buzzer |
| Asphalt, highway tread and tire spray | `vehicle/{asphalt,tread_hum,tire_spray}.ogg` | Original in-cab tire and wet pavement takes generated with OpenAI Sound for Freight Fate. Edited into three seamless loops for road speed, surface and water depth. |
| Highway road bed (fallback) | `vehicle/road.ogg` | ElevenLabs-generated in-cab road ambience; raised 6 dB on 2026-10-08 and spectrally smoothed on 2026-11-26 to remove rhythmic pulsing |
| Road seam fallback and debris strike | `vehicle/road_joint.ogg` | A short edit of the CC0 1.0 steer tire and bridge sounds credited below. |
| Road seams, steer and drive axles | `vehicle/seam_steer_01.ogg` to `_04`, `vehicle/seam_drive_01.ogg` to `_04` | Eight distinct mono interior bump cuts from CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/) Freesound recordings: "Car Suspension Bumps" by buddhafish (https://freesound.org/people/buddhafish/sounds/327717/), "Car driving over expansion joints" by blaukreuz (https://freesound.org/people/blaukreuz/sounds/241011/), and "over the bridge Highway drive interior" by gecop (https://freesound.org/people/gecop/sounds/521767/), filtered for the cab and layered with eight individual tire slaps generated with OpenAI Sound. The two axle groups keep distinct attacks and suspension weight. |
| Bridge end joint | `vehicle/bridge_joint_01.ogg` to `_03` | Three distinct expansion-joint impact cuts from "Car driving over expansion joints" by blaukreuz (https://freesound.org/people/blaukreuz/sounds/241011/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/), trimmed to one tire hit apiece and layered with isolated truck floor impacts generated with OpenAI Sound |
| Concrete bridge deck bed | `vehicle/bridge_deck.ogg` | Quiet sections of "over the bridge Highway drive interior" by gecop (https://freesound.org/people/gecop/sounds/521767/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/), edited between the original bumps and mixed with OpenAI Sound deck and tire recordings so joint impacts follow axle travel |
| Concrete and unpaved roads | `vehicle/concrete_roll.ogg`, `vehicle/grooved_roll.ogg`, `vehicle/gravel_roll.ogg` | OpenAI Sound truck tire, road resonance and crushed stone takes. Grooved concrete keeps the underlying rolling texture with a brighter band of tire noise. |
| Steel grate deck hum | `vehicle/grate_hum.ogg` | Seamless equal-power loop cut from "Brooklyn Bridge steel grate" by Mike_Leister (https://freesound.org/people/Mike_Leister/sounds/488092/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/), band-shaped for in-cab playback |
| Low-speed cab rumble, turbo whistle and pressure release | `cab/diesel.ogg`, `vehicle/cab_turbine.ogg`, `vehicle/cab_turbine_release.ogg` | Generated with OpenAI Sound for Freight Fate. Separate RPM and boost loops, with a short pressure release filtered for the driver's seat. |
| Truck-specific diesel engines | `diesel/{fleet,classic,city,mountain,aero,heavy,vocational,touring}/{start,idle,low,pull,high,stop}.wav` | OpenAI Sound diesel recordings with field-recorded starters, firing and shutdowns credited above. In the driver's seat the mix also uses idle, pull and coast from the licensed Mack below. Each family has four phase-aligned layers. At 1,200 RPM, idle spans 92 crank revolutions, low spans 76, pull spans 68 and high spans 52. These 48 kHz stereo recordings keep the firing order in time as the mechanical textures repeat at different intervals. The starter ends on the idle blend at half speed. The long-nose family uses the directory name `classic`, separate from the original Classic player setting. |
| Individual truck engine detail | `diesel/character/<model>.wav` | Each model has a separate synchronized layer of mechanical detail cut from OpenAI Sound and the diesel field recordings above. This layer spans 44 crank revolutions. The mix follows engine load and RPM. |
| Exterior diesel sound | `diesel/{fleet,classic,city,mountain,aero,heavy,vocational,touring}/{bay,stack}.wav` | Original OpenAI Sound recordings for Freight Fate, edited for each engine family. The engine bay and exhaust layers span 56 and 60 crank revolutions respectively at 1,200 RPM. Both use the MIT KEMAR measurements described below and short pavement reflections. |
| Diesel turbochargers | `diesel/{fleet,classic,city,mountain,aero,heavy,vocational,touring}/{boost,unload}.ogg` | Turbocharger, intake and compressed air sounds generated with OpenAI Sound for Freight Fate. Each family has a loop and a separate release, edited with the MIT KEMAR measurements below. Trucks without a turbo play neither. The shared cab sounds remain available with older packs and the other engine choices. |
| Cattle behind the cab | `livestock/{settled_loop,restless_loop,scramble_loop,down_loop,gate_hit}.ogg` | Original cattle, hoof, rail and gate sounds generated with OpenAI Sound for Freight Fate. Four loops and a gate impact placed behind the cab with the MIT KEMAR measurements below. |
| Electric windows | `controls/power_window/{lower_switch,lower,bottom,raise_switch,raise,seal}.wav` | Original door switch, electric regulator, glass and seal sounds generated with OpenAI Sound for Freight Fate. Travel, switch and end stops are separate. The game places the mechanism on the driver’s side. The air-operated window recordings below remain available. |
| Cab switches and knobs | `controls/<model>/{rocker,detent,cruise,radio}.wav` | Mechanical clicks generated with OpenAI Sound for Freight Fate. Each model has its own edits, blending contacts, housings and short reflections from the cab. |
| Fallback turbo spool and boost release | `vehicle/turbo_spool.wav`, `vehicle/turbo_blowoff.wav` | Licensed Mack truck recordings with a synthesized compressor tone that rises with boost. See Licensed Driving Sounds below. |
| Rear axle under load | `vehicle/driveline_whine.ogg` | A steady section of gear mesh generated with OpenAI Sound, filtered, speed matched and looped. |
| Cars, SUVs, minivans, sports cars and patrol cars | `traffic/car_loop{,_2,_3}.ogg`, `traffic/suv_loop{,_2}.ogg`, `traffic/{minivan,sports_car,trooper}_loop.ogg` | The moving patrol car combines a stationary V8 and tires recorded on the road. See Road recordings below. Others blend road recordings with OpenAI Sound engine and tire layers. The SUVs and minivan also use the van recording above. Hearken positions each vehicle as it moves. |
| Trucks, buses and tractors | `traffic/semi_loop{,_2,_3}.ogg`, `traffic/pickup_loop{,_2}.ogg`, `traffic/{tanker,car_hauler,box_truck,bus,rv,tractor}_loop.ogg` | Recorded diesel and road detail from BigSoundBank and the trucks and van above, mixed with OpenAI Sound for each vehicle. |
| Motorcycles | `traffic/motorcycle_loop{,_2}.ogg` | Free Sounds Library cruiser and sport exhaust, OpenAI Sound engine layers and recorded road texture from BigSoundBank. |
| Passing and crossing traffic | `traffic/{car,trooper}_pass.ogg`, `traffic/{car,pickup,box_truck,semi,motorcycle,bus,tractor}_cross.ogg` | BigSoundBank car and truck passes. The patrol car combines two recorded cars. The pickup, box truck, semi and bus retain part of the original OpenAI Sound mix. The motorcycle and tractor use cleaned OpenAI Sound takes. |
| Patrol car on the left and overtaking car on the right | `traffic/field/{patrol,overtake}_{headphones,speakers}.ogg` | The same road recordings, edited for each direction of travel. The headphone versions use Hearken with the MIT KEMAR measurements below. |
| Cab air horns | `vehicle/horn_{dual,long,bright}.wav` | Three separate cuts from [markuse’s truck horns](https://freesound.org/people/markuse/sounds/272203/), CC0 1.0. Each has its own attack, matched sustain and recorded release. The original rig horn is listed under Licensed Driving Sounds. |
| Distant freeway traffic | `traffic/{distant_freeway,highway_bed}.ogg` | Distant road and truck traffic generated with OpenAI Sound and mixed into two stereo loops. |
| Listening mode comparison | `traffic/listen_{headphones,speakers}.ogg` | The same truck crossing from left to right, rendered through Hearken in both listening modes. The headphone mix uses the MIT KEMAR measurements below. |
| Lane drift | `vehicle/lane_drift.ogg` | ElevenLabs-generated directional lane drift beep |
| Lane centered | `vehicle/lane_centered.ogg` | ElevenLabs-generated centered-lane confirmation chime |
| Turn signal | `vehicle/turn_signal.ogg` | Original synthesized flasher cycle, a relay tick then a softer tock, rendered with the genny CLI from `sound-test/turn_signal.json` (2026-09-29); replaced an ElevenLabs-generated click recording |
| Blinker off | `vehicle/turn_signal_off.ogg` | Original synthesized turn signal stalk click, rendered with the genny CLI from `sound-test/turn_signal.json` (2026-09-29) |
| Tire screech | `vehicle/tire_screech.ogg` | ElevenLabs-generated emergency-braking skid for microsleep forced stops |
| Brake squeal | `vehicle/brake_squeal.ogg` | ElevenLabs-generated overheated-brake squeal past the fade temperature |
| Air pressurization fill | `vehicle/air_pressurize.ogg` | Original parametric DSP loop (seeded frequency-domain synthesis, `sound-test/air_fallback.py`); superseded by the Career 1.9 sound-pack version |
| Jake brake growl | `engine/jake_1600.wav` | Recorded engine brake with the exhaust pulses aligned over 144 crank revolutions at 1,600 RPM. The game adjusts the pitch to the engine and filters the sound through the cab. |
| Edge-boundary ladder | `vehicle/edge_clip.wav`, `vehicle/edge_strip.wav`, `vehicle/edge_shoulder.wav` | Original synthesized boundary loops (deterministic pulse-train DSP from the `sound-test/edge_nav.py` audition machinery, baked by `sound-test/edge_ladder.py`); intermittent / periodic / aperiodic structural states |
| Turn-signal tone | `vehicle/signal_tone.wav` | OpenAI Sound instrument speaker and relay takes edited to a short signal pulse. |
| Dead-man's-curve strips | `vehicle/transverse_strips.wav` | Original synthesized transverse rumble-bar crossing (`sound-test/transverse_strips.py`): three grouped bar sets under all axles, the real DOT hairpin warning |
| Lane locator tock | `vehicle/lane_locator.wav` | Low relay tap and instrument resonance generated with OpenAI Sound, edited for repeated directional use. |
| Curve and stop-bar pulse | `vehicle/curve_bink.wav` | Short high dashboard chime from OpenAI Sound instrument speaker and relay takes. |
| Lane-line marker roll | `vehicle/lane_line_cross.wav` | Original synthesized raised-marker crossing (`sound-test/transverse_strips.py`): the five-hit axle roll of a tractor-trailer crossing a lane line, panned to the crossed side |
| Stop-bar solid tone | `vehicle/bar_solid.wav` | Steady 400 Hz portion of an OpenAI Sound dashboard reminder, retuned and looped for the final approach. |
| Liquid surge, tank trailer | `action/{liquid_wash,liquid_hit,liquid_hit_lateral}.ogg` | Water moving inside a hollow tank and metal impacts generated with OpenAI Sound for Freight Fate. The return from the tank wall emphasizes a different frequency range for each axis. |
| Liquid surge, tank trailer (fallback) | `vehicle/liquid_wash.wav`, `vehicle/liquid_hit.wav`, `vehicle/liquid_hit_lateral.wav` | Original synthesized tank-surge layer (deterministic seeded spectral-domain DSP, `sound-test/liquid_surge.py`): a wash bed held only while the liquid is running, plus the arrival slap through the shell's modal ring, fore-aft and lateral distinguished by ring. Banded 1.5-4 kHz on purpose -- the engine and road beds own everything below a kilohertz and the jake runs at full gain during exactly the deceleration that produces surge |

The 21 moving traffic sounds loop continuously. Each vehicle keeps the
same recording throughout a pass.
In Headphones mode, Hearken positions the nearby vehicles using Bill Gardner
and Keith Martin's [HRTF Measurements of a KEMAR Dummy-Head Microphone](https://sound.media.mit.edu/resources/KEMAR.html),
MIT Media Lab, 1994. The same measurements position the truck-specific
diesel, switches, windshield and roof sounds in the stereo assets.
The HRTF data is copyright 1994 MIT Media Laboratory.

## Road recordings

The moving patrol car combines [Therancher01’s Crown Victoria V8](https://freesound.org/people/Therancher01/sounds/610774/) with [AndrewAlexander’s Honda CR-V on the highway](https://freesound.org/people/AndrewAlexander/sounds/369045/). Both recordings are [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). Steady sections of engine and road noise form one mono loop. Hearken positions it as the car moves.

The traffic mixes use these [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) field recordings from BigSoundBank.

- Rolling traffic includes [road noise](https://bigsoundbank.com/car-on-a-road-s1286.html) and a [truck engine](https://bigsoundbank.com/truck-engine-s1145.html).
- Cars include a [car at 50 km/h](https://bigsoundbank.com/car-passing-50km-h-12-s2996.html), [two cars at 90 km/h](https://bigsoundbank.com/2-cars-passing-at-90-km-h-s3435.html), a [car at 90 km/h](https://bigsoundbank.com/car-passage-at-90km-h-s0389.html), [city car 3](https://bigsoundbank.com/car-passing-50km-h-3-s2987.html) and [city car 4](https://bigsoundbank.com/car-passing-50km-h-4-s2988.html).
- Heavy vehicles include [truck 1](https://bigsoundbank.com/truck-passage-1-s1255.html), [truck 2](https://bigsoundbank.com/truck-passage-2-s1256.html), [truck 3](https://bigsoundbank.com/truck-passage-3-s1257.html) and a [truck at 50 km/h](https://bigsoundbank.com/truck-passage-50km-h-1-s2999.html).

## Licensed Driving Sounds

The encrypted sound pack includes commercially licensed sounds
obtained through Splice. The original source recordings remain local and are
not distributed in this repository.

| Sound | File | Source |
| --- | --- | --- |
| Manual lever and range selector | `vehicle/shift_manual_01.wav` to `_15`, `cab/splitter_click.wav` | Splice "Large Vehicles". Five lever cuts and one selector click from Mack E7-460 (`SemiTruckMac_S08IN.887`, `.888`, `.896`) and 1997 Mack 427 (`SemiTruck_S08IN.859`) cab recordings. The five lever cuts repeat across the fifteen slots. |
| Truck air horn | `vehicle/horn.ogg` | Splice "Large Vehicles" pack, `SemiTruckHorn_S08IN.869`. Trimmed and filtered for the cab, with a phase-matched sustain and the recorded release. The cab mix brings the horn above heavy rain. |
| Cab engine, idle to governed speed, on and off the throttle | `engine_stereo/idle.wav`, `low`, `mid`, `midhigh`, `high`, `high_pull`, and the `_coast` loops | Splice "Large Vehicles" pack: in-cab recordings of a 1997 Mack 427 (`SemiTruck_S08IN.858`, `.859`), each loop time-warped to one steady RPM and cut to whole engine cycles |
| Highway pull at 1,858 RPM | `engine_stereo/ladder/p1858.wav` | Splice "Large Vehicles" pack. Three in-cab passages from the 1997 Mack 427 (`SemiTruck_S08IN.858` and `.859`), matched to a steady RPM and crossfaded. |
| Turbo spool and release | `vehicle/turbo_spool.wav`, `vehicle/turbo_blowoff.wav` | Splice Large Vehicles. Under-hood air and release from a Mack (`SemiTruckStart_BWU.103`), compressor whistle from a Mack E7-460 (`SemiTruckMac_S08IN.888`), and an original synthesized vane tone. |

## Cab Sounds

Cab recordings include the driver’s window, climate controls, wipers, rain on the windshield and frost or fog cues.

| Sound | File | Source |
| --- | --- | --- |
| Driver window switch, travel and stops | `cab/window_lower_switch.wav`, `cab/window_lower.wav`, `cab/window_bottom.wav`, `cab/window_raise_switch.wav`, `cab/window_raise.wav`, `cab/window_seal.wav` | Splice "Large Vehicles" pack. Air-operated semi window recorded in both directions (`SemiTruckWindow_S08IN.923` down and `.924` up), cut to two seconds of travel with separate switch clicks, lower stop and closing seal. |
| Legacy window motor | `cab/window_motor.ogg` | "car_window_close.wav" by AndrewAlexander (https://freesound.org/people/AndrewAlexander/sounds/369060/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); trimmed and crossfaded to 2.14s and calibrated to -23.0 dBFS RMS |
| Open-window highway wind rush | `cab/wind.ogg` | ElevenLabs Sound Effects v3 (`eleven_text_to_sound_v3`); seamless equal-power loop (4.4s) calibrated to -22.0 dBFS RMS |
| Cab fan, auxiliary diesel and trailer refrigeration | `cab/blower.ogg`, `vehicle/apu_diesel.ogg`, `vehicle/reefer_unit.ogg`, `vehicle/reefer_compressor.ogg` | Generated with OpenAI Sound for Freight Fate. Separate vent air, small diesel, unloaded refrigeration and working compressor loops, filtered from the driver's seat. |
| Auxiliary diesel and compressor changes | `vehicle/{apu_start,apu_stop,reefer_engage}.ogg` | OpenAI Sound starter, wind-down and refrigeration contactor with an excerpt from the Ford starter above. Mixed behind the driver with short reflections and MIT KEMAR measurements. |
| Wet and dry wipers | `cab/blade_{wet,dry}_{low,high}_{a,b}.ogg` | Rubber, water, motor and linkage from OpenAI Sound edited into paired outward and return strokes. Dry strokes also use the CC0 recording by RutgerMuller listed below. These and the cab fan, auxiliary diesel and refrigeration use the MIT KEMAR measurements credited below. |
| Cab fan (fallback) | `cab/fan.ogg` | ElevenLabs Sound Effects v3 (`eleven_text_to_sound_v3`); seamless equal-power loop (4.4s) calibrated to -24.0 dBFS RMS |
| A/C compressor clutch engagement | `cab/ac_clutch.ogg` | "12 Volt Solenoid Clicks" by shdwtek (https://freesound.org/people/shdwtek/sounds/679204/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); single 0.18s solenoid click, band-limited 80 Hz-7.5 kHz with 2.4 kHz presence boost and calibrated to -20.4 dBFS RMS |
| Front wipers, low and high, wet and dry (fallback) | `cab/wiper_{swipe,squeak}_{low,high}_{a,b}.ogg` | Original synthesized motor, two blades, pivots and short cab reflections. Driver-seat positioning uses Bill Gardner and Keith Martin, [HRTF Measurements of a KEMAR Dummy-Head Microphone](https://sound.media.mit.edu/resources/KEMAR.html), MIT Media Lab, 1994. |
| Wet windshield wiper swipe (fallback) | `cab/wiper_swipe.ogg` | ElevenLabs Sound Effects v3 (`eleven_text_to_sound_v3`); trimmed to 0.54s, high-passed at 80 Hz with 1.8 kHz presence boost and calibrated to -21.1 dBFS RMS |
| Dry windshield wiper squeak (fallback) | `cab/wiper_squeak.ogg` | "car windshield wipers spray water squeaky.wav" by RutgerMuller (https://freesound.org/people/RutgerMuller/sounds/50905/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); single 0.54s dry squeak pass sliced from the clip and calibrated to -22.0 dBFS RMS |
| Light rain on windshield | `cab/rain_glass_light.ogg` | 19-second fallback edit of the light windshield layer credited above. |
| Moderate rain on windshield | `cab/rain_glass_medium.ogg` | "Rain on car roof interior / Regen auf Autodach" by Borgory (https://freesound.org/people/Borgory/sounds/650774/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); seamless 4.5s loop, high-passed at 100 Hz and calibrated to -23.5 dBFS RMS |
| Heavy rain on windshield | `cab/rain_glass_heavy.ogg` | "Inside a car in the rain" by derjuli (https://freesound.org/people/derjuli/sounds/448125/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); seamless 4.5s loop, high-passed at 80 Hz and calibrated to -21.5 dBFS RMS |
| Windshield frost onset cue | `cab/frost_cue.ogg` | "Ice crackles under pressure" by Wigglesworth (https://freesound.org/people/Wigglesworth/sounds/838106/), CC0 1.0 (https://creativecommons.org/publicdomain/zero/1.0/); 0.60s crystalline crackle slice, high-passed at 200 Hz and calibrated to -22.5 dBFS RMS |
| Windshield interior fog onset cue | `cab/fog_cue.ogg` | ElevenLabs Sound Effects v3 (`eleven_text_to_sound_v3`); 0.72s soft non-vocal condensation swell, high-passed at 220 Hz with 3 kHz treble boost and calibrated to -20.7 dBFS RMS |
| Windshield clear cue | `cab/glass_clear.ogg` | ElevenLabs Sound Effects v3 (`eleven_text_to_sound_v3`); 0.65s defroster air whoosh with rising two-note chime, high-passed at 120 Hz and calibrated to -21.0 dBFS RMS |

## Weather

| Sound | File | Description |
| --- | --- | --- |
| Light rain | `weather/rain_light.ogg` | 29-second fallback edit of the light roof layer credited above. |
| Heavy rain | `weather/rain_heavy.ogg` | Original synthesis of a dense shower on the roof. 23-second stereo loop under the recorded windshield layer. |
| Snow and wind | `weather/snow_wind.ogg` | Original synthesis of dry snow and gusts moving across the cab. 31-second stereo loop. |
| Fog horn | `weather/fog_horn.ogg` | Distant fog-horn ambience without engine bed |
| Wind | `weather/wind.ogg` | Original synthesis of low gusts around the door and air passing the window seals. 37-second stereo loop. |
| Thunder | `weather/thunder.ogg` | Filtered in-cab thunder one-shot |

## Route Events And POIs

| Sound | File | Description |
| --- | --- | --- |
| Hazard warning | `events/hazard_warning.ogg` | Short in-drive hazard cue |
| Construction zone | `events/construction_zone.ogg` | Short construction-zone cue |
| Traffic slowing | `events/traffic_slowing.ogg` | Short traffic-slowing cue |
| Toll charged | `events/toll_charged.ogg` | ElevenLabs-generated low, soft dashboard bong |
| State crossing | `events/state_crossing.ogg` | Short route milestone cue |
| Inspection warning | `events/inspection_warning.ogg` | Short inspection/weigh-station cue |
| Scale warning | `events/weigh_station_warning.ogg` | Procedural (numpy) two-part low-thump-then-beep cue for the open-scale approach notice, generated with `tools/generate_sounds.py --weigh-station-warning`, no ElevenLabs credits |
| Local turn left | `events/turn_left.ogg` | ElevenLabs-generated falling two-note turn chime, panned left at playback |
| Local turn right | `events/turn_right.ogg` | Rising mirror of the left-turn chime (note order swapped via `tools/mirror_turn_chime.py`), panned right at playback |
| Local turn ahead | `events/turn_ahead.ogg` | ElevenLabs-generated single-tone straight-ahead cue, loudness-normalized |
| Ramp light red | `events/ramp_light_red.ogg` | ElevenLabs-generated low two-tone stop cue for a red ramp-terminal light |
| Ramp light green | `events/ramp_light_green.ogg` | ElevenLabs-generated go cue for a green ramp-terminal light, loudness-normalized |
| Police siren | `events/police_siren.ogg` | ElevenLabs-generated trooper pull-over siren wail |
| CB receiver | `events/cb_radio_chatter.ogg` | A brief carrier closing and microphone release from two nonverbal sections generated with OpenAI Sound. |
| Spike strip | `events/spike_strip.ogg` | ElevenLabs-generated spike-strip puncture/air-hiss for felony stops |
| Hazard clear | `events/hazard_clear.ogg` | ElevenLabs-generated confirmation cue when a hazard has been safely passed |
| Dock gate | `facility/dock_gate.ogg` | Gate latch and a short roll of the door, generated with OpenAI Sound for Freight Fate. Edited together with softer peaks for check-in and delivery. |
| Rest stop at night | `poi/rest_stop_night.ogg` | Generated with OpenAI Sound for Freight Fate. Distant traffic passing the parked trucks at night. Mixed for continuous stereo playback. |
| Weigh station lane | `poi/weigh_station_lane.ogg` | Generated with OpenAI Sound for Freight Fate. Truck tires rolling across the scale with quieter traffic in the next lane. Mixed for continuous stereo playback. |
| Facility gate | `poi/facility_gate.ogg` | A distant yard tractor and occasional metal sounds at a freight gate, generated with OpenAI Sound for Freight Fate. Mixed without the gravel pass so the yard stays dry in clear weather. |
| Trailer exchanges | `poi/{swap_loaded,swap_empty}.ogg` | Original fifth wheel, landing gear and air line takes generated with OpenAI Sound for Freight Fate. Mixed into two eight-second exchanges with MIT KEMAR positioning. |
| Loading and unloading | `poi/{freight,bulk,cattle}_{load,unload}.ogg` | Original dock, tanker and cattle takes generated with OpenAI Sound for Freight Fate. Edited into six seven-second scenes moving toward or away from the cab with MIT KEMAR positioning. |
| Truck refueling | `vehicle/fuel_pump.ogg` | OpenAI Sound recordings of a nozzle, liquid flow and tank resonance, edited into a short fill with the spring shutoff. The mix uses the MIT KEMAR measurements. |
| Dock and deliver (fallback) | `poi/dock_and_deliver.ogg` | Destination docking action cue |
| Main menu, night | `ambient/menu_night_lot.ogg` | Distant traffic, a parked truck and occasional crickets generated with OpenAI Sound. |
| Main menu, owner-operator by day | `ambient/menu_yard.ogg` | Truck yard, diesel idle and distant road traffic generated with OpenAI Sound. |
| Main menu, company driver or new player by day | `ambient/menu_dispatch_office.ogg` | Office room tone, paperwork and trucks outside the window generated with OpenAI Sound. |
| Truck stop by day | `ambient/truck_stop.ogg` | Generated with OpenAI Sound for Freight Fate. Truck plaza in daylight with nearby tractors pulling in and distant highway traffic. Mixed for continuous stereo playback. |
| Warehouse interior | `ambient/warehouse.ogg` | Generated with OpenAI Sound for Freight Fate. Pallet wheels, a dock plate and a roller door inside a loading bay. Mixed for continuous stereo playback. |
| Roadside wildlife | `ambient/{song_near,hedge_chirp,morning_dove,owl_distant,frog_bank,reed_call}.ogg` | The dove, blackbird and frogs use the field recordings above. OpenAI Sound generated the other calls. Edited as mono sources so Hearken can position each call relative to the moving truck. |
| Insects at night | `ambient/insects.ogg` | Individual chirps from “Crickets Ambient Noise - loopable” by Wolfgang_, CC0 1.0 (https://opengameart.org/content/crickets-ambient-noise-loopable), combined with original cricket calls generated with OpenAI Sound for Freight Fate. Different groups answer across a 43-second stereo loop, positioned with the MIT KEMAR measurements. |
| Insects at night, window up | `ambient/insects_sealed.ogg` | The same calls at the same times, filtered through closed glass and mixed lower to leave room for rain and wipers. |
| Birds by day | `ambient/birds_day.ogg` | Filtered 45-second loop of the New Jersey spring birds credited above. |
| Birds by day, window up | `ambient/birds_day_sealed.ogg` | The same recording, filtered to sound through a closed cab window |
| River under a bridge | `ambient/river.ogg` | "Stream Sounds" (stream1) by kurt (https://opengameart.org/content/stream-sounds), licensed CC BY 3.0 (https://creativecommons.org/licenses/by/3.0/), filtered and mixed quietly with a broader river current generated with OpenAI Sound |
| River under a bridge, window up | `ambient/river_sealed.ogg` | The same river mix, including kurt’s stream under CC BY 3.0 above, filtered through the closed cab and aligned with the open-window loop. |

## Music

| Track | File | Description |
| --- | --- | --- |
| Headlights West | `music/menu_theme.ogg` | Suno remake for the main menu |
| Keys To The Rig | `music/menu_first_rig.ogg` | First-owned-truck career menu bed |
| Regional Lines | `music/menu_regional_carrier.ogg` | Regional carrier career menu bed |
| Yard Lights | `music/menu_fleet_owner.ogg` | Fleet-owner career menu bed |
| Coast To Coast Ledger | `music/menu_coast_to_coast.ogg` | Coast-to-coast career menu bed |
| Million Mile Morning | `music/menu_legendary_haul.ogg` | Late-career menu bed |
| Midnight Keys | `music/menu_theme_night.ogg` | Night piano ballad menu bed (career loaded after dark) |
| Open Road | `music/open_road.ogg` | Suno remake for daytime driving |
| Desert Two-Lane | `music/drive_desert_two_lane.ogg` | Spacious daytime desert drive bed |
| Mountain Grade | `music/drive_mountain_grade.ogg` | Measured daytime mountain drive bed |
| Rain-Day Cruise | `music/drive_rain_day_cruise.ogg` | Gentle rainy daytime drive bed |
| Urban Roll | `music/drive_urban_roll.ogg` | Light heavy-traffic daytime drive bed |
| Dawn Push | `music/drive_dawn_push.ogg` | Soft early-morning daytime drive bed |
| Night Haul | `music/night_haul.ogg` | Suno remake for night driving |
| Midnight Interstate | `music/night_midnight_interstate.ogg` | Quiet nighttime highway bed |
| Neon Truck Stop | `music/night_neon_truck_stop.ogg` | Soft night truck-stop approach bed |
| Rainy Night Miles | `music/night_rainy_miles.ogg` | Sparse rainy night drive bed |
| Lonely Plains | `music/night_lonely_plains.ogg` | Open nighttime plains drive bed |
| Mountain Night Pass | `music/night_mountain_pass.ogg` | Quiet mountain night drive bed |
| Small Hours | `music/night_small_hours.ogg` | Late-night piano ballad drive bed |
| Headlights West, from Freight Fate 1.5 | `music/classic_menu_theme.ogg` | Procedurally generated by the game's own `tools/generate_audio.py` (removed in e751db73); restored byte for byte from v1.5.0 |
| Open Road, from Freight Fate 1.5 | `music/classic_open_road.ogg` | Procedurally generated by the game's own `tools/generate_audio.py` (removed in e751db73); restored byte for byte from v1.5.0 |
| Night Haul, from Freight Fate 1.5 | `music/classic_night_haul.ogg` | Procedurally generated by the game's own `tools/generate_audio.py` (removed in e751db73); restored byte for byte from v1.5.0 |
| Backroads Sunrise | `music/radio_country_backroads.ogg` | ElevenLabs-composed country song for regional radio |
| Two-Lane Towns | `music/radio_country_two_lane.ogg` | ElevenLabs-composed classic country song for regional radio |
| Diesel Heart | `music/radio_country_diesel_heart.ogg` | ElevenLabs-composed country rock song for regional radio |
| Open Throttle | `music/radio_rock_open_throttle.ogg` | ElevenLabs-composed highway rock anthem for regional radio |
| Night Shift | `music/radio_rock_night_shift.ogg` | ElevenLabs-composed organ-driven rock song for regional radio |
| Chrome Horizon | `music/radio_rock_chrome_horizon.ogg` | ElevenLabs-composed heartland rock song for regional radio |
| Delta Mile | `music/radio_blues_delta_mile.ogg` | ElevenLabs-composed delta blues song for regional radio |
| Crossroad Coffee | `music/radio_blues_crossroad_coffee.ogg` | ElevenLabs-composed soul blues song for regional radio |
| Low Beams | `music/radio_night_low_beams.ogg` | ElevenLabs-composed late-night jazz instrumental for the Night Line and the night menu rotation |
| High Plains Wind | `music/drive_high_plains_wind.ogg` | Suno-composed warm high-plains Americana bed for the in-game radio (2026-07 Zero batch) |
| Open Sky Run | `music/drive_open_sky_run.ogg` | Suno-composed breezy open-sky Americana bed for the in-game radio (2026-07 Zero batch) |
| Golden Hour Freeway | `music/drive_golden_hour_freeway.ogg` | Suno-composed golden-hour heartland drive bed for the in-game radio (2026-07 Zero batch) |
| Amber Lanes | `music/drive_amber_lanes.ogg` | Suno-composed warm sunset freeway drive bed for the in-game radio (2026-07 Zero batch) |
| River Valley Roll | `music/drive_river_valley_roll.ogg` | Suno-composed rolling folk-rock valley bed for the in-game radio (2026-07 Zero batch) |
| Green Mile Bend | `music/drive_green_mile_bend.ogg` | Suno-composed easy fingerpicked river-road bed for the in-game radio (2026-07 Zero batch) |
| County Line Cruise | `music/drive_county_line_cruise.ogg` | Suno-composed laid-back twangy cruising bed for the in-game radio (2026-07 Zero batch) |
| Two-Lane Daydream | `music/drive_two_lane_daydream.ogg` | Suno-composed relaxed two-lane country-rock bed for the in-game radio (2026-07 Zero batch) |
| Chrome Creek | `music/drive_chrome_creek.ogg` | Suno-composed breezy slide-guitar roots bed for the in-game radio (2026-07 Zero batch) |
| Silver Current | `music/drive_silver_current.ogg` | Suno-composed sparkling slide-guitar morning bed for the in-game radio (2026-07 Zero batch) |
| Quiet Mile | `music/night_quiet_mile.ogg` | Suno-composed calm electric-piano night bed for the in-game radio (2026-07 Zero batch) |
| Soft Shoulder | `music/night_soft_shoulder.ogg` | Suno-composed soft ambient night-highway bed for the in-game radio (2026-07 Zero batch) |
| Starlight Grade | `music/night_starlight_grade.ogg` | Suno-composed gentle piano mountain-night bed for the in-game radio (2026-07 Zero batch) |
| High Beam Hush | `music/night_high_beam_hush.ogg` | Suno-composed hushed strings-and-piano night bed for the in-game radio (2026-07 Zero batch) |
| Last Diner Open | `music/radio_night_last_diner.ogg` | Suno-composed quiet late-night diner ballad for the in-game radio (2026-07 Zero batch) |
| Third Shift Waltz | `music/radio_night_third_shift_waltz.ogg` | Suno-composed gentle waltz for night workers for the in-game radio (2026-07 Zero batch) |
| More Nashville Jazzicals | `music/radio_jazz_nashville_jazzicals.opus` | Suno-composed smoky Nashville crossover jazz instrumental for the in-game radio (2026-08 originals batch) |
| When Some Nashville Cats Got Jazzy | `music/radio_jazz_nashville_cats.opus` | Suno-composed playful swing-country jazz instrumental for the in-game radio (2026-08 originals batch) |
| That Nashville Sound in the 80's | `music/radio_jazz_eighties_sound.opus` | Suno-composed smooth eighties countrypolitan instrumental for the in-game radio (2026-08 originals batch) |
| That Nashville Sound in the 90's | `music/radio_jazz_nineties_sound.opus` | Suno-composed polished nineties Nashville-pop instrumental for the in-game radio (2026-08 originals batch) |
| Happens in Nashville Tonight | `music/radio_jazz_nashville_tonight.opus` | Suno-composed after-hours downtown jazz instrumental for the in-game radio (2026-08 originals batch) |
| A Caring Touch | `music/radio_jazz_caring_touch.opus` | Suno-composed gentle late-evening ballad instrumental for the in-game radio (2026-08 originals batch) |
| Penny for Your Thoughts | `music/radio_jazz_penny_thoughts.opus` | Suno-composed thoughtful brushed-drums jazz instrumental for the in-game radio (2026-08 originals batch) |
| Texico Station Fill Up | `music/radio_country_texico_fill_up.opus` | Suno-composed bouncy truck-stop country instrumental for the in-game radio (2026-08 originals batch) |
| Crucial Load Needed in Arkansas | `music/radio_country_arkansas_load.opus` | Suno-composed urgent dispatch-run country instrumental for the in-game radio (2026-08 originals batch) |
| Kentucky Rain Called Me Home | `music/radio_country_kentucky_rain.opus` | Suno-composed rain-soaked homecoming country instrumental for the in-game radio (2026-08 originals batch) |
| Texian Style | `music/radio_country_texian_style.opus` | Suno-composed swaggering Texas country instrumental for the in-game radio (2026-08 originals batch) |
| Texas Country on a Tuesday Evening | `music/radio_country_tuesday_texas.opus` | Suno-composed easygoing weeknight Texas country instrumental for the in-game radio (2026-08 originals batch) |
| Thursday Night in Fort Worth | `music/radio_country_fort_worth_thursday.opus` | Suno-composed honky-tonk Thursday-night country instrumental for the in-game radio (2026-08 originals batch) |
| Texas Wants You Back, and So Do I | `music/radio_country_texas_wants_you.opus` | Suno-composed yearning Texas ballad instrumental for the in-game radio (2026-08 originals batch) |
| Alabama Called | `music/radio_country_alabama_called.opus` | Suno-composed southbound homesick country instrumental for the in-game radio (2026-08 originals batch) |
| Carolina Groovin | `music/radio_country_carolina_groovin.opus` | Suno-composed funky Carolina country-groove instrumental for the in-game radio (2026-08 originals batch) |
| Over Yonder | `music/radio_country_over_yonder.opus` | Suno-composed front-porch country stroll instrumental for the in-game radio (2026-08 originals batch) |
| Canoe Trail | `music/drive_canoe_trail.opus` | Suno-composed easy pastoral fingerpicked bed for the daytime driving rotation (2026-08 originals batch) |
| On the Gunflint | `music/drive_gunflint.opus` | Suno-composed wide northwoods Americana bed for the daytime driving rotation (2026-08 originals batch) |
| A Little Boat Trip I Took Once | `music/drive_little_boat_trip.opus` | Suno-composed lazy riverside country bed for the daytime driving rotation (2026-08 originals batch) |
| Dancing Firelight | `music/drive_dancing_firelight.opus` | Suno-composed warm campfire country-folk bed for the daytime driving rotation (2026-08 originals batch) |
| Always Around When You Need Me | `music/drive_always_around.opus` | Suno-composed steady companionable country bed for the daytime driving rotation (2026-08 originals batch) |
| Under the Starlight | `music/night_under_starlight.opus` | Suno-composed open-sky nighttime country bed for the night driving rotation (2026-08 originals batch) |
| Gettin Ever So Slightly Darker Tonight | `music/night_slightly_darker.opus` | Suno-composed moody dusk-into-night country bed for the night driving rotation (2026-08 originals batch) |
| Why the Stars Said I Love You That Night | `music/night_stars_said_love.opus` | Suno-composed tender starlit country waltz bed for the night driving rotation (2026-08 originals batch) |
| Her Real Words to Me That Night | `music/night_her_real_words.opus` | Suno-composed slow confessional night ballad bed for the night driving rotation (2026-08 originals batch) |
| When You Were on My Mind | `music/night_on_my_mind.opus` | Suno-composed wistful late-night country bed for the night driving rotation (2026-08 originals batch) |
| Call Me When You Get This | `music/night_call_me.opus` | Suno-composed quiet waiting-by-the-phone night bed for the night driving rotation (2026-08 originals batch) |
| Maroon Coloured Scarf | `music/night_maroon_scarf.opus` | Suno-composed soft keepsake night ballad bed for the night driving rotation (2026-08 originals batch) |
| When We Took That Train I Knew It Was It | `music/night_train_knew.opus` | Suno-composed rolling nighttime train-memory bed for the night driving rotation (2026-08 originals batch) |
| Progress for Progress's Sake | `music/menu_progress.opus` | Suno-composed seasoned late-career country bed for the menu milestone rotation (2026-08 originals batch) |
| County Fair | `music/radio_country_county_fair.ogg` | Suno-composed upbeat county-fair country song for the in-game radio (2026-07 Zero batch) |
| Porch Light | `music/radio_country_porch_light.ogg` | Suno-composed warm homecoming country song for the in-game radio (2026-07 Zero batch) |
| Wildflower Mile | `music/radio_country_wildflower_mile.ogg` | Suno-composed hopeful springtime country song for the in-game radio (2026-07 Zero batch) |
| Dust and Daylight | `music/radio_country_dust_and_daylight.ogg` | Suno-composed gritty outlaw country song for the in-game radio (2026-07 Zero batch) |
| Blue Ridge Morning | `music/radio_country_blue_ridge_morning.ogg` | Suno-composed upbeat bluegrass instrumental for the in-game radio (2026-07 Zero batch) |
| Appalachian Sunrise | `music/radio_country_appalachian_sunrise.ogg` | Suno-composed bright mountain bluegrass instrumental for the in-game radio (2026-07 Zero batch) |
| Steel String Sunday | `music/radio_country_steel_string_sunday.ogg` | Suno-composed lazy pedal-steel instrumental for the in-game radio and the day menu rotation (2026-07 Zero batch) |
| Dobro Dusk | `music/radio_country_dobro_dusk.ogg` | Suno-composed mellow dobro country instrumental for the in-game radio and the day menu rotation (2026-07 Zero batch) |
| Mile Marker Moon | `music/radio_country_mile_marker_moon.ogg` | Suno-composed moonlit homesick country waltz for the in-game radio (2026-07 Zero batch) |
| Paper Town | `music/radio_country_paper_town.ogg` | Suno-composed wistful small-town country song for the in-game radio (2026-07 Zero batch) |
| Tailgate Summer | `music/radio_country_tailgate_summer.ogg` | Suno-composed rowdy lakeside party country song for the in-game radio (2026-07 Zero batch) |
| Grandpa's Radio | `music/radio_country_grandpas_radio.ogg` | Suno-composed tender heirloom-radio country ballad for the in-game radio (2026-07 Zero batch) |
| Dust on the Highway | `music/radio_country_dust_on_the_highway.opus` | Suno-composed driving outlaw country-rock instrumental for the in-game radio (2026-08) |
| Thunder County | `music/radio_rock_thunder_county.ogg` | Suno-composed storm-charged seventies rock anthem for the in-game radio (2026-07 Zero batch) |
| Midnight Arcade | `music/radio_rock_midnight_arcade.ogg` | Suno-composed neon eighties arena rock song for the in-game radio (2026-07 Zero batch) |
| Neon Avenue | `music/radio_rock_neon_avenue.ogg` | Suno-composed late-night organ-driven rock groove for the in-game radio (2026-07 Zero batch) |
| Ember Sky | `music/radio_rock_ember_sky.ogg` | Suno-composed hopeful heartland rock song for the in-game radio (2026-07 Zero batch) |
| Glass Highway | `music/radio_rock_glass_highway.ogg` | Suno-composed melodic highway rock instrumental for the in-game radio and the day menu rotation (2026-07 Zero batch) |
| Mercury Miles | `music/radio_rock_mercury_miles.ogg` | Suno-composed soaring lead-guitar rock instrumental for the in-game radio (2026-07 Zero batch) |
| Switchback | `music/radio_rock_switchback.ogg` | Suno-composed funky seventies rock instrumental for the in-game radio (2026-07 Zero batch) |
| Hairpin | `music/radio_rock_hairpin.ogg` | Suno-composed wah-driven mountain rock instrumental for the in-game radio (2026-07 Zero batch) |
| Wildfire Line | `music/radio_rock_wildfire_line.ogg` | Suno-composed driving fire-crew hard rock anthem for the in-game radio (2026-07 Zero batch) |
| Silver Falcon | `music/radio_rock_silver_falcon.ogg` | Suno-composed female-fronted muscle-car rocker for the in-game radio (2026-07 Zero batch) |
| Last Ferry Home | `music/radio_rock_last_ferry_home.ogg` | Suno-composed warm harbor-dusk rock song for the in-game radio (2026-07 Zero batch) |
| Static and Stars | `music/radio_rock_static_and_stars.ogg` | Suno-composed wide-open night-sky heartland rock for the in-game radio (2026-07 Zero batch) |
| Greywater Quay | `music/radio_rock_greywater_quay.ogg` | Suno-composed folk-rock tribute to Saltwake's Greywater Quay for the in-game radio (2026-07 Zero batch) |
| Inland Sea | `music/radio_rock_inland_sea.ogg` | Suno-composed heartland rock song about the Great Salt Lake for the in-game radio (2026-07 Zero batch) |
| Lights Over Superior | `music/radio_rock_lights_over_superior.ogg` | Suno-composed northern-lights rock instrumental for the in-game radio and the day menu rotation (2026-09 batch) |
| Raincheck | `music/radio_blues_raincheck.ogg` | Suno-composed slow rained-out electric blues for the in-game radio (2026-07 Zero batch) |
| Magnolia Porch | `music/radio_blues_magnolia_porch.ogg` | Suno-composed warm porch-evening southern soul for the in-game radio (2026-07 Zero batch) |
| Neon and Bourbon | `music/radio_blues_neon_bourbon.ogg` | Suno-composed smoky Chicago bar-band blues for the in-game radio (2026-07 Zero batch) |
| Freight Yard Moon | `music/radio_blues_freight_yard_moon.ogg` | Suno-composed midnight rail-yard blues instrumental for the in-game radio and the night menu rotation (2026-07 Zero batch) |
| Midnight Siding | `music/radio_blues_midnight_siding.ogg` | Suno-composed slow-burning night blues instrumental for the in-game radio and the night menu rotation (2026-07 Zero batch) |
| Slow Train Shuffle | `music/radio_blues_slow_train_shuffle.ogg` | Suno-composed rolling harmonica blues instrumental for the in-game radio (2026-07 Zero batch) |
| Boxcar Stroll | `music/radio_blues_boxcar_stroll.ogg` | Suno-composed easy boxcar harmonica instrumental for the in-game radio (2026-07 Zero batch) |
| Grits and Gasoline | `music/radio_blues_grits_and_gasoline.ogg` | Suno-composed greasy roadside blues rocker for the in-game radio (2026-07 Zero batch) |
| Paycheck Friday | `music/radio_blues_paycheck_friday.ogg` | Suno-composed swinging horn-section jump blues for the in-game radio (2026-07 Zero batch) |
| Levee Moon | `music/radio_blues_levee_moon.ogg` | Suno-composed smoky riverside delta soul for the in-game radio (2026-07 Zero batch) |
| Jukebox in the Corner | `music/radio_oldies_jukebox_in_the_corner.opus` | ElevenLabs Eleven Music-composed bright doo-wop number about a truck-stop jukebox for the in-game radio (2026-08-14 station-identity batch) |
| Milkshake Moon | `music/radio_oldies_milkshake_moon.opus` | ElevenLabs Eleven Music-composed slow-dance doo-wop ballad for the in-game radio (2026-08-14 station-identity batch) |
| Chrome Fins | `music/radio_oldies_chrome_fins.opus` | ElevenLabs Eleven Music-composed surf-rock instrumental about chrome tailfins for the in-game radio (2026-08-14 station-identity batch) |
| Hop in the Hardtop | `music/radio_oldies_hop_in_the_hardtop.opus` | ElevenLabs Eleven Music-composed jump-blues rock and roll dance number for the in-game radio (2026-08-14 station-identity batch) |
| Soda Shop Sweetheart | `music/radio_oldies_soda_shop_sweetheart.opus` | ElevenLabs Eleven Music-composed girl-group pop song with wall-of-sound sparkle for the in-game radio (2026-08-14 station-identity batch) |
| Drive-In Picture Show | `music/radio_oldies_drive_in_picture_show.opus` | ElevenLabs Eleven Music-composed twist-beat rocker about drive-in movie nights for the in-game radio (2026-08-14 station-identity batch) |
| Transistor Summer | `music/radio_oldies_transistor_summer.opus` | ElevenLabs Eleven Music-composed sunny beach-pop tune about a pocket radio for the in-game radio (2026-08-14 station-identity batch) |
| Sock Hop Saturday | `music/radio_oldies_sock_hop_saturday.opus` | ElevenLabs Eleven Music-composed piano-pounding rock and roll dance-floor filler for the in-game radio (2026-08-14 station-identity batch) |
| Wide Is the River | `music/radio_gospel_wide_is_the_river.opus` | ElevenLabs Eleven Music-composed full-choir southern gospel song about crossing over for the in-game radio (2026-08-14 station-identity batch) |
| Set My Burden Down | `music/radio_gospel_set_my_burden_down.opus` | ElevenLabs Eleven Music-composed slow-building spiritual of release and rest for the in-game radio (2026-08-14 station-identity batch) |
| Morning Will Come | `music/radio_gospel_morning_will_come.opus` | ElevenLabs Eleven Music-composed gentle piano gospel ballad of hope before dawn for the in-game radio (2026-08-14 station-identity batch) |
| Camino de Flores | `music/radio_tejano_camino_de_flores.opus` | ElevenLabs Eleven Music-composed flower-strewn Tejano cumbia for the road home, sung in Spanish, for the in-game radio (2026-08-14 station-identity batch) |
| Mi Troquita | `music/radio_tejano_mi_troquita.opus` | ElevenLabs Eleven Music-composed affectionate Tejano conjunto polka about a beloved truck, sung in Spanish, for the in-game radio (2026-08-14 station-identity batch) |
| Luna de Laredo | `music/radio_tejano_luna_de_laredo.opus` | ElevenLabs Eleven Music-composed romantic border-moon Tejano ranchera ballad, sung in Spanish, for the in-game radio (2026-08-14 station-identity batch) |
| Afterglow Avenue | `music/radio_synthwave_afterglow_avenue.opus` | ElevenLabs Eleven Music-composed dreamwave song with soft vocals about the last mile home for the in-game radio (2026-08-14 station-identity batch) |
| Hands on the Wheel | `music/radio_gospel_hands_on_the_wheel.opus` | ElevenLabs Eleven Music (music_v2_5) trucker gospel shuffle of faith on the road, for the in-game radio (2026-09-11 song batch) |
| Hallelujah Highway | `music/radio_gospel_hallelujah_highway.opus` | ElevenLabs Eleven Music (music_v2_5) hand-clapping up-tempo gospel celebration, for the in-game radio (2026-09-11 song batch) |
| Old Church Bell | `music/radio_gospel_old_church_bell.opus` | ElevenLabs Eleven Music (music_v2_5) close-harmony gospel quartet remembering a country church, for the in-game radio (2026-09-11 song batch) |
| Sunday Sunrise | `music/radio_gospel_sunday_sunrise.opus` | ElevenLabs Eleven Music (music_v2_5) instrumental organ-and-steel Sunday meditation, for the in-game radio (2026-09-11 song batch) |
| Carry Me Home | `music/radio_gospel_carry_me_home.opus` | ElevenLabs Eleven Music (music_v2_5) slow spiritual with a deep soloist and choir, for the in-game radio (2026-09-11 song batch) |
| Baila Conmigo | `music/radio_tejano_baila_conmigo.opus` | ElevenLabs Eleven Music (music_v2_5) dance-floor Tejano cumbia invitation, sung in Spanish, for the in-game radio (2026-09-11 song batch) |
| Acordeón del Alma | `music/radio_tejano_acordeon_del_alma.opus` | ElevenLabs Eleven Music (music_v2_5) Tejano accordion showcase instrumental, for the in-game radio (2026-09-11 song batch) |
| Polvo del Camino | `music/radio_tejano_polvo_del_camino.opus` | ElevenLabs Eleven Music (music_v2_5) road-dust conjunto tune for long hauls, sung in Spanish, for the in-game radio (2026-09-11 song batch) |
| Corazón de Cromo | `music/radio_tejano_corazon_de_cromo.opus` | ElevenLabs Eleven Music (music_v2_5) modern Tejano pop song with a chrome heart, sung in Spanish, for the in-game radio (2026-09-11 song batch) |
| Cumbia del Mercado | `music/radio_tejano_cumbia_del_mercado.opus` | ElevenLabs Eleven Music (music_v2_5) market-day cumbia instrumental, for the in-game radio (2026-09-11 song batch) |
| Midnight Grid | `music/radio_synthwave_midnight_grid.opus` | ElevenLabs Eleven Music (music_v2_5) pulsing retrowave instrumental for empty city freeways, for the in-game radio (2026-09-11 song batch) |
| Sodium Lights | `music/radio_synthwave_sodium_lights.opus` | ElevenLabs Eleven Music (music_v2_5) amber-lit synthwave nocturne of highway lamps, for the in-game radio (2026-09-11 song batch) |
| Starlight Odometer | `music/radio_synthwave_starlight_odometer.opus` | ElevenLabs Eleven Music (music_v2_5) glittering night-drive arpeggio instrumental, for the in-game radio (2026-09-11 song batch) |
| Neon Mirage | `music/radio_synthwave_neon_mirage.opus` | ElevenLabs Eleven Music (music_v2_5) desert-heat retrowave shimmer instrumental, for the in-game radio (2026-09-11 song batch) |
| Taillight River | `music/radio_synthwave_taillight_river.opus` | ElevenLabs Eleven Music (music_v2_5) flowing red-light synthwave meditation for slow lanes, for the in-game radio (2026-09-11 song batch) |
| Analog Heart | `music/radio_synthwave_analog_heart.opus` | ElevenLabs Eleven Music (music_v2_5) synthpop love song for machines that feel, for the in-game radio (2026-09-11 song batch) |
| Desert Satellites | `music/radio_synthwave_desert_satellites.opus` | ElevenLabs Eleven Music (music_v2_5) wide-sky ambient synthwave finale, for the in-game radio (2026-09-11 song batch) |
| Paper Cup Moon | `music/radio_night_paper_cup_moon.opus` | ElevenLabs Eleven Music (music_v2_5) quiet ballad of vending-machine coffee at midnight, for the Night Line (2026-09-11 song batch) |
| Idle Hearts | `music/radio_night_idle_hearts.opus` | ElevenLabs Eleven Music (music_v2_5) slow duet for two trucks idling side by side, for the Night Line (2026-09-11 song batch) |

## Radio Hosts And Static

The 2026-08-14 station-identity batch gave all 19 in-game stations a real
host, three station IDs (two sung jingles and a spoken legal ID), and a
shared pool of fictional ads. Every host line, ad read, and legal-ID script
is original writing for Freight Fate; no real station, host, or business is
represented.

| Sound | File | Source |
| --- | --- | --- |
| Roadhouse host breaks | `music/host_roadhouse_01.opus` … `music/host_roadhouse_08.opus` | ElevenLabs `eleven_v4` host segments for the Freight Fate Roadhouse, voice Clyde, re-read 2026-11-25 |
| Night Line host breaks | `music/host_nightline_01.opus` … `music/host_nightline_08.opus` | ElevenLabs TTS host segments for the Freight Fate Night Line; regenerated 2026-08-14 |
| Host breaks, other 17 stations (The Rawhide, Big Wheel Country, Prairie Line, Big Sky Country, The Grind, Desert Rock, Chrome, The Ridge, The Sound, The Delta, Bayou Soul, Southern Soul, Nashville After Hours, Cruisin' Gold, Glory Road, Puro Tejano, Neon Drive) | `music/host_<station>_01.opus` … `music/host_<station>_08.opus` | ElevenLabs TTS host segments, eight per station, 2026-08-14 station-identity batch |
| Station jingles, all 19 stations | `music/id_<station>_01.opus`, `music/id_<station>_02.opus` | ElevenLabs Eleven Music sung station jingles, two per station, 2026-08-14 station-identity batch |
| Roadhouse IDs 4–7, Neon Drive IDs 4–7, and Desert Rock IDs 4 and 5 | `music/id_roadhouse_04.opus` … `_07.opus`, `music/id_neondrive_04.opus` … `_07.opus`, `music/id_desertrock_04.opus`, `music/id_desertrock_05.opus` | Suno station IDs, written for Freight Fate (2026-09-25 pack) |
| Roadhouse Coast to Coast ID | `music/id_roadhouse_08.opus` | Suno station ID, written for Freight Fate |
| Roadhouse legal ID and liners | `music/id_roadhouse_03.opus`, `music/id_roadhouse_09.opus`, `music/id_roadhouse_10.opus` | ElevenLabs `eleven_v4` spoken legal ID and two spoken liners, voice Clyde, 2026-11-25 |
| Station legal IDs, the other 18 stations | `music/id_<station>_03.opus` | ElevenLabs TTS spoken legal ID, run through the in-repo imaging chain (tools/radio_generate_content.py) and mixed with the imaging beds below, 2026-08-14 station-identity batch |
| Radio ad reads (18 fictional ads: travel centers, a diner, tire and truck-wash shops, insurance, boots, headsets, and more) | `music/ad_*.opus` | ElevenLabs TTS ad reads for the shared radio ad rotation, 2026-08-14 station-identity batch |
| Carrier hiring ads for fifteen 2.0 carriers | `music/ad_northstar_freight_hiring.opus`, `music/ad_prairie_link_hiring.opus`, `music/ad_summit_value_hiring.opus`, `music/ad_great_lakes_training_hiring.opus`, `music/ad_winterset_refrigerated_hiring.opus`, `music/ad_double_springs_hiring.opus`, `music/ad_open_hearth_hiring.opus`, `music/ad_longspur_hiring.opus`, `music/ad_great_shield_hiring.opus`, `music/ad_chehalis_freight_hiring.opus`, `music/ad_tehachapi_hiring.opus`, `music/ad_lone_mesa_hiring.opus`, `music/ad_androscoggin_hiring.opus`, `music/ad_chatanika_freight_hiring.opus`, `music/ad_olentangy_valley_hiring.opus` | ElevenLabs `eleven_v4` reads (Hale, Beth, Rachelle, Laurel, A. Michael Smith, Noah, Ivan Smith, Chad, Jerry B., Coach Dave, Piper) mixed over Eleven Music v2.5 instrumental beds, written for Freight Fate |
| Radio imaging beds | `radio/imaging/radio_imaging_impact.ogg`, `radio_imaging_riser.ogg`, `radio_imaging_shimmer.ogg`, `radio_imaging_stinger.ogg`, `radio_imaging_whoosh_long.ogg`, `radio_imaging_whoosh_short.ogg` | ElevenLabs Sound Effects API beds, mixed under the spoken station legal IDs by the in-repo imaging chain, 2026-08-14 station-identity batch |
| FM receiver | `radio/static_burst.ogg`, `radio/fm_hiss_loop.ogg`, `radio/picket_01.ogg` to `radio/picket_06.ogg` | Tuning, carrier noise and short interruptions from an original receiver effect generated with OpenAI Sound. |
| Overspeed dash chime | `vehicle/overspeed_chime.ogg` | Procedurally synthesized two-partial bell strike (deterministic numpy/soundfile recipe, 2026-07-14) |
| UI tick | `ui/tick.ogg` | Original synthesized 32 ms wooden keypress tick (`sound-test/audio_polish_2_0.py`, 2026-12-03) |

## Trains and crossings

The cuts below use [Freight Fate: Locomotive at f7f7ca8](https://github.com/orinks-games/freight-fate-rail/tree/f7f7ca8307b1221d37a69d116c9bd88efdd6ea35/sounds)
and new effects made for the trucking game. The 61 mono 48 kHz cuts are
encoded as Ogg Vorbis (quality 6) in `sounds.pak`. The four-stroke diesel
and its filtered version start five milliseconds later in the same loop.
The source tree's `docs/train-sound-manifest.json` identifies the sources,
lengths, loop frames, measured levels and file hashes. The suffix
`_sealed` means the same material with a 1.1 kHz low-pass filter.

| Train keys | Source and rights | Edits |
|---|---|---|
| `horn_us`, `release_us` | HarveyHenkelmann, [AirChime K5LA](https://commons.wikimedia.org/wiki/File:AirChime_K5LA.ogg), CC0 1.0 | Resampled attack and sustain, blended seam and separate cutoff |
| `horn_s3l`, `release_s3l` | HarveyHenkelmann, [Leslie S-3L](https://commons.wikimedia.org/wiki/File:Leslie_S-3L.ogg), CC0 1.0 | Retained attack and cutoff. Aligned and crossfaded multiple parts of the hold for a 3.636 s sustain |
| `horn_s5t`, `release_s5t` | HarveyHenkelmann, [Leslie S-5T](https://commons.wikimedia.org/wiki/File:Leslie_S-5T.ogg), CC0 1.0 | Resampled attack and sustain, blended seam and separate cutoff |
| `horn_e2`, `release_e2` | HarveyHenkelmann, [WABCO E2](https://commons.wikimedia.org/wiki/File:WABCO_E2.ogg), CC0 1.0 | Resampled attack and sustain, blended seam and separate cutoff |
| `horn_ca`, `release_ca` | azumarill, [VIA Rail Train Horn Close Up Version 2](https://freesound.org/people/azumarill/sounds/760516/), [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | One blast, mixed to mono, resampled, rumble filtered, level stabilized and sustain crossfaded. Separate recorded cutoff and decay. |
| `crossing_mechanical_loop` | mycompasstv, [Railway Crossing Warning Bell Signal](https://freesound.org/people/mycompasstv/sounds/457125/), [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) | Six strikes mixed to mono, filtered and leveled. Each ring extended with its own decay and spaced at 90 strikes per minute. |
| `loco_bell_loop` | stephan, [Striking a bell](https://commons.wikimedia.org/wiki/File:Striking_a_bell_15cm_large.ogg), public domain | Rail's pitched strikes, layered every 0.55 s for the locomotive |
| `crossing_ebell_loop` | stephan, [Striking a bell](https://commons.wikimedia.org/wiki/File:Striking_a_bell_15cm_large.ogg), public domain, and Freight Fate synthesis | Rail US bell strike aligned with the synthetic attack, two per second |
| `crossing_gate_down`, `crossing_gate_up` | Original synthesis for Freight Fate | Motor load modulation, gear emphasis and mechanical stops |
| `axle_clack_1` through `_6` | Cassiopeia sweet, [Rail Joint sound OER MSE](https://commons.wikimedia.org/wiki/File:Rail_Joint_sound_OER_MSE.ogg), public domain | Two pitched strikes per bogie, with impact resonance and Rail’s 102 ms joint cut mixed back in |
| `tire_rail_1` through `_3` | Original synthesis for Freight Fate | Damped cab and rubber impacts |
| `cars_slow_loop`, `cars_mid_loop`, `cars_fast_loop` | stephan, [Complete train ride](https://commons.wikimedia.org/wiki/File:Complete_train_ride_4_minutes.ogg), public domain | Rail’s welded and slow rolling textures, filtered and retimed, with original steel and air layers |
| `passenger_loop`, `overhead_loop` | Same public-domain textures and Locomotive's original OpenAI Sound inverter and bridge takes | Filtered, layered and looped |
| `electric_loop` | stephan, [Droning train motor on halt](https://commons.wikimedia.org/wiki/File:Droning_train_motor_on_halt.ogg), public domain, and Locomotive’s OpenAI Sound inverter and traction layers | Blended motor, inverter and fan loop |
| `loco_idle_loop`, `loco_power_loop`, `loco_four_loop` | Trains21, CC BY 3.0 Unported | See recording details below |

[Rail's Sound source manifest](https://github.com/orinks-games/freight-fate-rail/blob/f7f7ca8307b1221d37a69d116c9bd88efdd6ea35/sound-specs/generated/sources.json)
identifies the generated material. The train wheels and rail joints use
passenger recordings as ingredients in a modeled freight sound. The
diesel recordings use the following additional licence.

The VIA recording stands in for several Canadian services. The horn model
is unknown. Its use on freight trains is an approximation.

### Crossing listening references

Two field recordings informed the review. Neither contributed samples to the game.

- lonemonk, [06-2011 Freight Train Pass 1](https://freesound.org/people/lonemonk/sounds/122066/), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Unedited reference for rolling noise and approach motion.
- GaryEdstrom, [Train Passing Grade Crossing](https://freesound.org/people/GaryEdstrom/sounds/264117/), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Unedited reference for the Glendale crossing bell and gate sequence.

### Trains21 diesel recordings

[GL][T-247] The INCREDIBLE Sounds of EMD Locomotives in Action | Trains 21,
by **Trains21**, 14 May 2021. [Original upload](https://www.youtube.com/watch?v=8ymROEyWl_g)
and [Commons copy](https://commons.wikimedia.org/wiki/File:EMD_diesel_locomotives_of_the_USA_in_operation_with_engine_sounds.webm).
These three loops and their sealed counterparts retain the
[Creative Commons Attribution 3.0 Unported licence](https://creativecommons.org/licenses/by/3.0/).
The game licence does not limit reuse under that licence. No endorsement is implied.

- `loco_idle_loop` uses Rail’s `engine/diesel_two_stroke`, 95.2 s, UP SD70ACe 8892 coupled to an ES44AC.
- `loco_power_loop` uses `engine/emd_power`, 57.6 s, Pan Am SD40-2 3404 passing under power.
- `loco_four_loop` uses `engine/ge_power`, 42.15 s, Norfolk Southern C44-9W 9011 leading a departure.

Rail extracted the locomotive sounds, mixed to mono, filtered, crossfaded,
levelled and encoded them at 44.1 kHz. Trucking resampled those Ogg files
to 48 kHz, high-passed at 35 Hz, crossfaded the loop ends, levelled the
results and produced filtered cab versions. Other units may be audible.
Only the effects from Locomotive are used. No music is included.
