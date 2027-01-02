# Freight Fate Roadmap

> **RELEASE SCOPE (amended 2026-07-27, owner + Josh):** the 1.9 line
> takes FIXES plus exactly the final slate Josh named -- (1) the easy
> multilane slice (wiring the already-baked lane counts into speech),
> (2) curve navigation with steering, (3) rumble strips (one system
> with curve nav), (4) the engine-ring spectra rebuild, and (5) the
> NPR translator radio batch. Nothing else: every other unchecked
> FEATURE bullet below targets the `feat/career-2.0` line, including the
> working-week-and-home work that was briefly planned as a separate 1.10
> release and was folded into 2.0 on 2026-09-21 (2.0 worktree
> `.claude/worktrees/career-2.0`, created 2026-08-18; the `C:/dev/ff-2.0`
> path this note used to name never existed). The driving school stays
> gated off 1.9 (`DRIVING_SCHOOL_ENABLED`) and reopens on 2.0 to be
> finished.
> Track plan: `docs/plan-1.9-final-slate.md`.

> On September 11, the owner approved five corrections to existing 1.9 systems:
> commercial bobtail duty, braking estimates, component service limits, fuel
> weight, and reachable HOS rest stops. The weekly HOS cycle and full personal
> conveyance controls remain in the 2.0 plan; company-driver personal
> conveyance is deferred past 2.0 (owner, 2026-12-07).

> **Career 2.0 release plan, 2026-12-17.** Stable is 1.9.8. Use
> 2.0-tester-YYYYMMDD for beta snapshots from dev. Keep the Cargo version at
> 2.0.0 during beta so the desktop updater builds 2.0.1-dev snapshots.
> The first stable release in this series will be v2.0.1. It can update
> both 2.0.1-alpha and 2.0.1-dev installations.

> Current stable: **1.9.7** (2026-11-21). `feat/career-2.0` merges into
> dev next and becomes the beta channel; a 1.9 fix after that ships as
> 1.9.8 from a tag on main. What stands before the beta is under
> [November 14](#november-14-the-road-to-197-and-the-20-beta-found-along-the-way).

## Reading this roadmap

Start with the [1.9 release gate](#release-gate-190), the fixed list of
what stands between here and 1.9.0, and
[Found along the way](#found-along-the-way-not-blocking-190), open work
that does not block it. The [release gate record](#release-gate-record)
keeps the cutover checklist, the closed blockers and the owner decisions.
The [2.0 progress and plan](#20-in-progress-featcareer-20----the-working-week-and-home) follows it;
its [at a glance](#20-at-a-glance-trimmed-2026-12-07) list holds the 2.0 release gates,
what 2.0 keeps and what was cut.
The [detailed roadmap](docs/roadmap-details.md) preserves the implementation
record and full pending backlog. Section links below keep existing roadmap
bookmarks usable.

## 1.9 in flight (ships from `dev` and `main`)

- [x] (Found along the way) Optional Toggle pedals: gas and brake stay on after a key, trigger, or touch press. Select direction at a stop from Driving commands.
- [x] (Found along the way) iPhone and iPad custom actions for menus and driving. Verify discovery and invocation with Switch Control, Eye Tracking, and Voice Control on a device.

- [x] (Found along the way) A touch gesture for the radio (owner ask, 2026-12-03): a three-finger hold at the wheel switches the radio on or off. It is a Touch gestures slot like the others, so it can be moved. Still needs a phone: that a three-finger hold never sounds the horn first, and that a quick three-finger tap still opens the command list.
- [x] (Found along the way) How to play and the first-day briefing teach the current touch controls for fuel, the posted speed limit, and radio power.
- [x] (Found along the way) `sounds.pak` had grown to 104 MB and sat in
      memory whole. It now opens like `music.pak`, with every sound under
      256 KB (552 of 717) unpacked into memory so a cue never waits on the
      disk; engine loops, weather and ambience are read from the file as
      they start. Title screen on Windows, headless: 153 to 69 MB; the break
      battery's peak: 277 to 181 MB.
- [x] (Found along the way) The random sudden lane closure is retired from the hazard draw (owner, 2026-12-29: "It feels quite weird and out of place."). Roadwork lane closures, road closures, stopped traffic, debris and animals are unchanged. The catalog row stays, marked `retired`, so it can still be staged by name and nothing that names it breaks. Its share of the draw (`hazard_draw_slots`) yields no hazard, so the other hazards come exactly as often as before.
- [x] (Found along the way) Every touch gesture remappable, the fixed ones and the menu gestures included (owner ask, 2026-12-03). Planned in four steps (gestures a player makes up were asked for and dropped the same day):
  - [x] Step 1: every tap, flick and turn at the wheel is a row of one binding table (`bindings/touch/table.rs`), and Touch gestures, Driving gestures lists them in five groups by fingers. Double tap, the lane flicks, the two-finger tap and flicks, the engine turns, the three-finger tap and side flicks joined the 19 that could already move. Seven new commands carry what they did: the road's answer, Stop speech, Driving help, Previous and Next message, Start and Stop the engine. The cruise-on rule, the co-driver rule and the stop-only-when-stopped rule follow the command. A gesture on a radio tuning, volume or category command did nothing; it works now. Not yet tried on a phone.
  - [x] Step 2: the holds at the wheel are rows too: the four swipes and holds, the deep swipe, hold still and the two-finger hold. A hold runs one of seven held controls until the lift, or a one-time command once. One machine in `ff-core` (`touch_holds`) owns what each finger's hold presses, and the drive reads it beside the keys, so a touch hold no longer presses a keyboard key. Gas releasing the parking brake, the emergency brake setting it when stopped and the lane keeping line follow the control. Accelerate and Brake always keep a hold: a change swaps or is refused, and a saved layout without one gets its default back. Not yet tried on a phone.
  - [x] Step 3: every spoken line at the wheel names the gesture that runs the command now. One set of helpers (`bindings/touch/words.rs`) answers by command: the gesture, else the driving command list by the gesture that opens it, else nothing, and the line drops its instruction as it does with hints off. With the default layout every line keeps its words. The driving help, the first-drive walkthrough, the settings help and How to play follow the layout, and a second finger's gestures are named by what the first finger holds. Not yet tried on a phone.
  - [x] (Found along the way) Step 4 should convert the menu screens' own gesture lines: the radio app, driving status, the stop detail, the command list's help, the Practice gestures exit line and the How to play menu page. The station suggestion's "Double tap skips." stays: it is said in a name field, which keeps its gestures.
  - [x] Step 4: every gesture in a menu is a row of its own layer (`bindings/touch/menu.rs`), saved as `touch_menu_bindings`, with 17 menu commands and Nothing. Touch gestures, Menu gestures lists them in three groups. Next option, Previous option and Choose always keep a gesture: a change swaps or is refused, and a saved layout without one gets its default back. Screens answer Read it again and Resume from pause as commands. Menu help, the menu prompts and How to play name the player's gestures (`bindings/touch/menu_lines.rs`), and Practice gestures leaves on the gesture that runs Go back. The scrub, VoiceOver's own actions, swipes and holds, name fields and Practice stay fixed. Not yet tried on a phone.
- [x] (Found along the way) Music or a podcast from another app stopped when the game started on iPhone (player report, 2026-12-03). The iPhone and iPad sound session now always mixes with other apps; there is no switch. Android requests no audio focus and desktop shares the device.
- [x] (Found along the way) iPhone and iPad: the drive and its sound keep running with the screen locked or another app open. Calls, audio interruptions and unplugging headphones still pause the drive. The game checkpoints the background drive for recovery.
- [ ] (Found along the way) Check background driving on an iPhone: lock the screen, switch to another app, listen to other audio alongside the cab, take a call with VoiceOver on, and reopen after swiping the game away.
- [ ] (Found along the way) Alt+5 does not name First Nations reserves in Canada, and the census is checked against current lists only on the roads built so far; see [Canadian regions](#december-22-canadian-regions-on-alt5).
- [x] (Found along the way) A scenario's `market_seed` set the seed but kept the multipliers a fresh career drew from an unseeded one, so one board script paid differently on each run of one build (360 and 392 dollars for the same Haines load). A scenario now builds the market from its seed. Fixed 2026-12-01.
- [x] (Found along the way) Drivers stay on duty through pauses, the pickup dock, the terminal between loads and real-time hauls (2026-11-29); see [November 29](#november-29-duty-status-as-a-state-machine-found-along-the-way).
- [x] (Found along the way) On Android no typed letter reached a text field, so a new career could only be named Driver (Pixel 10 Pro, 2026-11-30). SDL's Android Java sends a typed character's press and release before its `TextInput`, and the pump paired text only with a press immediately before it. Android now takes the iOS soft-keyboard pairing (`translate_events_with`). Fixed 2026-11-30.
- [x] (Found along the way) Typing on Android with TalkBack suspended: the name field raised Gboard, which a blind player cannot use without TalkBack. Text fields now put up a talking keyboard (`ff_core::touch::keyboard`) when TalkBack is suspended and no keyboard is plugged in: the system keyboard's five rows (numbers on top) across the bottom third of the screen with the text field above, each key named as a finger reaches it, the last one typed on lift, Shift, numbers and symbols, Delete and Done. A one-finger flick up or down anywhere moves the cursor and types nothing, and a finger is named only once it is plainly finding a key (`keyboard::Gate`), so flicks and two-finger gestures work over the keys. Open questions for the owner: whether iPhone without VoiceOver should get it, and a setting for sighted players who want the system keyboard.
- [x] (Found along the way) Android 16 sent the game to the home screen on Back (Pixel 10 Pro, 2026-11-30). An app targeting API 36 no longer receives `KEYCODE_BACK` or `onBackPressed`, so `SDL_ANDROID_TRAP_BACK_BUTTON` never saw it. `FreightFateActivity` registers an `OnBackInvokedCallback` that hands SDL the Back key, and the manifest opts in on Android 14 and 15 so every version takes that path. Fixed 2026-11-30.
- [x] (Found along the way) Seamless menu music crossfading and realistic internal radio broadcast transitions (2026-11-27). Measured acoustic cue points (`lead_in_s`, `outro_start_s`, `content_end_s`, `intro_ramp_s`, and per-track loudness normalization) across all 426 `music.pak` tracks and 3 classic tracks in `ff_core::music_cues`, added a pure broadcast transition planner in `ff_core::music_playback`, and added dual-deck crossfade support in `HearkenBackend`. Menu music now crossfades continuously across natural track endings, and internal radio stations use role-aware segues (overlapping song-to-song crossfades, crisp DJ voice and jingle entries without muffled first syllables, tight ad-to-ad transitions, and balanced loudness).
- [x] Manual cloud backup checks the current cloud revision before saying copies match; a stale local copy leaves the newer cloud career untouched and explains how to restore it.
- [x] (Found along the way) Closing the game from Android's recent apps screen read the menu aloud and offered a problem report at the next start (Pixel 10 Pro, 2026-11-24). Android ends a swiped-away app by waking it to quit: SDL queues the quit and `APP_TERMINATING`, then the four foreground events of the wake, which the lifecycle took as a return (the screen read again, the report session tracked again after the quit ended it). `ff_core::app_lifecycle` has an `Ending` place now, entered on `WillTerminate` from anywhere and left by nothing. Android also gives a swiped-away app about a second to finish, so the quit is cut short partway through speech's shutdown; the settings and the background save are written before then. Fixed 2026-11-25.
- [x] (Found along the way) A Bluetooth keyboard on Android was opened as a game controller (Pixel 10 Pro, 2026-11-25: "Controller connected: MX MCHNCL Keyboard", and the arrow keys steered as D-pad buttons). SDL 2.26's `isDeviceSDLJoystick` takes any device reporting `SOURCE_DPAD` or a joystick axis, and Android lists a full keyboard's arrows as a D-pad and the MX Mechanical's volume wheel as a joystick axis (`GENERIC_1`). The game's copy of `SDLControllerManager.java` (`JAVA_OVERRIDES`) leaves out a device with an alphabetic keyboard and no stick, hat or trigger axis. Fixed 2026-11-25; the first fix checked the keyboard after the joystick test and missed this keyboard (2026-11-26).
- [x] (Found along the way) A verified cloud restore could leave the old newer-copy warning in the parent Cloud backup menu; fixed 2026-11-22.
- [x] (Found along the way) The Logbook kept the shipper as current after delivery and omitted driving and the 30-minute off-duty break (native report, 2026-11-23). Driving, receiver unloading and the explicit break now have separate chronological rows and accurate daily totals. Fixed 2026-11-23.
- [x] (Found along the way) Keep the hours-of-service clock aligned with trip time through changes in turn pacing (#817).
- [x] (Found along the way) Chain work follows the wheel (owner report, 2026-11-22: the chains wore out on dry road under the co-driver, who woke the player for the damage; the report's build predated the bare-road cue, and on dev the remaining gap was the co-driver's own descent brake cancelling their chain stop). Whoever holds the wheel does the chain work: the driver, Facility stopping assistance, or a co-driver, who chains up before the control, takes the chains off on bare road, tightens and repairs on their own logbook and leaves one note per job; only the player's own pedal cancels a stop. A chain control and the patrol cite only a truck that rolled into the area under a posted law; one already on the grade when the snow began is not cited there, nor is one that rolled in legally at a lower level when the law is raised on the grade (a Colorado tandem-drive truck at Level 1, say). The chain law calls lost "ahead". `ff_core::sim::chain_work` (`ChainWorker`, `ChainAreaEntry`); the agent server's `status` reports `chain_worker` and `chain_stop`, and `scenario` stages chains, their wear and spare links. Fixed 2026-11-22.
- [x] (Found along the way) Rollover at Oshawa's exit 415 with the speed assists off (agent drive, 2026-11-25): cruise eased to 58 km/h on Highway 401 for a town limit past the exit, let go 800 meters out and built to 87 into a 50 ramp. Cruise's limit lookahead, and any limit it already holds (a hold caught before the exit was set, found at I-90 exit 96, Worcester), now end at the gore of the exit it is set for (`armed_exit_gore_mi`); the climb line needs the truck to be losing speed; the ramp curve warning is priced from the highway, through the gore and the deceleration lane, when nothing brakes the ramp. Regression: `states_driving_oshawa_exit`. Fixed 2026-11-25.
- [x] (Found along the way) The "Speed limit drops to X" pacenote named a limit past the exit the truck was taking (Oshawa: "drops to 50 in 5 kilometers" before exit 415). `Trip::next_limit_drop` now stops at the gore of the exit in `exit_approach_mi`, as cruise's lookahead does. Regression in `states_driving_oshawa_exit`. Fixed 2026-11-25.
- [x] (Found along the way) A full lot at night hid the 30-minute break and Save at this stop (player report, 2026-11-23: a stop planned and announced as a break stop had neither row). The full-lot menu now keeps every short stay (fuel, food and coffee, the break, the save) and turns away only sleep; the co-driver already took breaks there. `ff_core::sim::stop_lot::StopLot` is the one rule both read. Fixed 2026-11-23.
- [x] (Found along the way) The highway limit on town streets at a leg's ends (missing-roads pass, 2026-11-23: out of Marshalltown the driver heard "Speed limit 65", the speed keeper reached 42 mph a quarter mile short of two 20 mph corners, and a one-second brake on the call rolled the truck). The speed profile is a step function, so the miles before a leg's first posting read that posting, and the last highway posting ran on into the next town. On dev, 935 of 1,285 legs start before their first posting (686 with a bend advised 25 or less in town) and 464 carry a highway posting into town over such a bend; on `feat/career-2.0` Canada adds 196 and 30, Alaska 0 and 5. Fixed 2026-11-23 by a load-time screen (`ff_core::sim::town_limits`): the town stretch at each end runs to the last town bend (a connector arc or one advised 25 or less, within 6 miles), takes the state's district limit from `street_limits.json`, marked assumed, never above the posting beyond it; short of the first posting past that, the unposted rule answers, never above the first posting. Calibration and the sweep test are in the module and in `sim_town_limits`.
- [x] (Found along the way) Real town postings dropped at the ends of Interstate legs (2026-11-23). `osm-speed-limits` treated any leg labelled "I-..." as all Interstate and threw away every reading under 45, along with the town streets the route takes to reach the Interstate (Washington to Philadelphia read 65 from mile 0). The floor now applies where a way carrying the leg's Interstate number lies within 90 m, or more than 6 miles from either end; `repair()` leaves Interstate legs alone. 658 Interstate legs were re-read from the 2026-10-19 planet extract, all 1,908 new postings under 45 within 6 miles of a leg end. Seven legs whose old-rule re-read already differs from the committed profile were left for a full refresh: Kenosha, Milwaukee, Gary and South Bend to Chicago, and Harrisburg, Philadelphia and Baltimore to Pittsburgh. Cruise handed over by the speed keeper on town streets now builds to the first highway limit within 15 miles of the start instead of holding the town figure. With Facility streets on, the streets just driven stand in for the town miles the leg starts with, so the on-ramp joins at the highway limit (Carlisle's 25 and 35 before I-76). A leg whose only postings are town figures beside a coverage gap (Midland to Odessa: 40 for 0.3 miles, then nothing) keeps its class design speed for the curve model.
- [x] (Found along the way) Leaving Carlisle Dry Warehouse with Facility streets on, "Up the ramp onto I-76. 1600 feet of acceleration lane." was spoken twice in a row, the second time interrupting (agent drive, 2026-11-23). Traced 2026-12-10 (facility streets playtest, brief A): every doubled line in fourteen drives ("Speed limit N.", "Continue onto", "Merge onto", "Light red.") is the speech pacer's stale-backlog flush. A line still waiting in the queue is purged and handed back ahead, interrupting the line being spoken. The player hears it once; the agent server's ears log both submissions. What the player does lose is the end of the line in front, cut by the hand-back (the "Start on North Birdneck Road" briefing at Virginia Beach).
- [ ] (Found along the way) The Interstate floor still drops real readings under 45 in the middle of Interstate legs (Sioux Falls to Minneapolis at 90.8, 30 mph; Mystic, 35). Some are the town an Interstate leg passes through on a US route; read them against the way's own ref before lifting the floor there.
- [x] (Found along the way) The town limit falls back to 25 mph for the Canadian provinces and Alaska, which have no row in `street_limits.json` (most provinces set 50 km/h in a built-up area). Canadian highway postings of 80 km/h sit under the 55 mph threshold the far-end town screen uses, so a Canadian highway posting carried into town is not screened yet. Added Alaska (20/25 mph, `13 AAC 02.275`) and all 12 Canadian provinces/territories (50 km/h / 31.07 mph statutory urban default) to `street_limits.json` and `world.ffdata`, and lowered the far-end town screen threshold to 49 mph on Canadian legs so 80 km/h postings are screened into town. Fixed 2026-11-26.
- [x] (Found along the way) An Interstate route slowed to 25 to 40 mph at every city it passed (owner, 2026-12-08: "I shouldn't be approaching a town going 25, or leaving etc, not on the interstate"). Each leg runs from city centre to city centre, so its baked route leaves the Interstate on a ramp and runs streets at both ends, and the town limit screen read those miles as town streets at a city the trip only passes. Measured in Standard from Chicago toward St. Louis: 35 mph from mile 42 to 49.5 at Joliet and again at Bloomington, and miles 5 to 138 took 451 real seconds. Fixed 2026-12-08 (`ff_core::sim::through_town`): at a node with an Interstate on both sides, a window derived from the leg's own profile covers the miles off the Interstate (a town bend, or a limit under 50, the Interstate's minimum design speed in AASHTO's Interstate standard, 23 CFR 625.4) out to 10 miles and the middle of the leg, ending once 2 miles pass with none; inside it the limit is the lower Interstate posting just outside, never under 50, and the window's street bends, lanes and traffic postings are the Interstate's. The same holds before the receiver's signed exit, and on the origin's town miles once the facility streets are driven (their street bends now leave the road too, and a resumed save keeps it). US routes, state routes, in-town arrivals and every street the truck drives keep their limits. After: Joliet at 70, Bloomington at 74, miles 5 to 138 in 374 seconds. Gap calibration at the 50 threshold over 54 long routes and 83 passed Interstate nodes: a window at every node at a gap of 1, 2 and 3 miles; going from 1 to 2 changes 13 windows, from 2 to 3 changes 7 (3 raise the held limit, 4 only grow), so 2 stays. At 2, 5 of the 83 hold under 55, all at 50. Springfield, Illinois and Casa Grande now hold 65, Springfield, Missouri 60, Brunswick and Raleigh 55. A street posting of 50 to 54 that runs on past the window's edge for less than the gap is taken in. Each "Continue on" line for a passed city now starts just past its window, so "Passing Joliet, Illinois." is spoken first in Standard too. Regression: `sim_through_town`, `states_driving_through_town`. Extended 2026-12-08 to the whole Interstate leg (`ff_core::sim::stray_posting`; owner: on an Interstate "speed decreases to 25 for seemingly no reason"): a run under 50 anywhere on an Interstate leg, with a posting of 50 or more on both sides, is held at the lower of the two, unless a bend left on the road costs a loaded truck at that speed, so a real ramp keeps its number. Its bends stay on the road; lanes and traffic read the Interstate where the held limit was read. Runs 1 mile apart or less join, from a calibration over the 841 Interstate legs. Over those legs as one-leg trips: 53 runs held (160.7 miles), 44 left for a bend. Split 2026-12-09: a run with a costly bend keeps its own posting only over the bend and the road to slow for it; the rest is held (New Orleans to Houston on I-10 now reads 55 for 13.2 of its 13.3 miles at 45). Regression: `sim_stray_posting`, `states_driving_through_town`.
- [x] (Found along the way) What the through-town windows left (2026-12-08), cleared the same day: Grand Junction's 45 business route now reads the Interstate's 50 (the window scan is unchanged). Leaving Chicago toward Indianapolis, I-65 holds 55 from mile 3.2 to 8.6. I-70 from Silverthorne holds 55 on a trip that passes Denver; a trip that ends in Denver keeps the 30, which is the start of its in-town streets.
- [ ] (Found along the way) What the stray-posting screen leaves (2026-12-09): a held run is now split at each costly bend, which keeps the run's own posting over the bend and the road the truck needs to slow for it; a held piece between two ramps shorter than about 5.5 miles at Standard stays low, because the raise and the next drop warning would overlap. Over the 841 Interstate legs: 53 runs held whole, 41 split, 3 left for a bend, 276.5 miles held, and 56.2 Interstate miles still read under 50 more than 10 miles from a leg end (147.2 before the split). On the 54 long routes, 25.0 such miles (56.6 before). The longest left: Albany to Hartford on I-90, 45 for 15.3 miles from leg mile 81.6, a stretch with nine ramps; Redding to Ukiah on I-5, 6.4 miles; Sacramento to Portland on I-5, 5.9 miles; Charlotte to Knoxville on I-40, 4.9 miles; Johnstown to Carlisle on I-76, 3.2 miles. Quebec autoroutes and Canadian miles are left out, since the 50 rests on the United States' design standard. The screen would misread an older Interstate segment truly posted under 50 as a stray posting.
- [x] (Found along the way) Short one-lane stretches on Interstates that the road does not have (2026-12-08). Chicago toward Cleveland, near Gary, the lane layer reads one lane for half a mile at exit 10, where the Indiana Toll Road has two each way and only a ramp is tagged one lane. A truck in the left lane is moved into the right lane and hears "The road narrows to one lane." The lane layer has 571 one-lane pieces under a mile between two-lane pieces, on 361 Interstate legs. Likely the lanes bake matched a ramp beside the mainline. Screen them at load or re-read the mainline's own ways. Fixed 2026-12-09: `osm-lanes` now reads the road way the archived route follows (direction checked, the higher road class first, ramps beside it and ways closed to trucks skipped, an off-and-on through an interchange read as the road), re-read from the 2026-11-30 planet. The 688 short pieces were 574 matcher faults; the 591 left are ramps and connectors the route really takes, roads off the Interstate, toll-plaza roadways and business routes. HPMS agreement on Interstates went from 88.1% to 91.6%. A slow test holds the count (`map_baselines.json`).
- [x] Every lane the real road has (owner asked 2026-12-09: "Up to 5 I've seen and it even says it on the map page"). The three-lane cap is gone: the truck, traffic and speech use the map's count, up to nine a side. Lanes are named right, left and middle on three, and on four or more the inner lanes count from the right ("the second lane"). Answers about room beside the truck name the side ("Open on your left."). A change of lane count is spoken only when the truck's lane ends or the road goes to or from one lane. Traffic spreads over every lane, faster cars further left, trucks in the two right lanes. A two-way road with a climbing lane gives the truck its own side's count where the lane layer stored the split with the leg. The exit lead stays 2 miles. A slow data test holds the map to nine lanes a side.
- [ ] (Found along the way, 2026-12-09) Carpool and express lanes beside the main lanes: decide whether a truck can see them and whether they count as lanes.
- [ ] (Found along the way, 2026-12-09) States that keep trucks out of the left lane on roads three or more wide (California, Texas, and others). The citation is already in `enforcement_observe` and never fires; decide the rule.
- [ ] (Found along the way, 2026-12-09) Left exits. Every exit is taken from the right lane today.
- [ ] (Found along the way, 2026-12-09) Which lane really ends at a drop. The game always takes it from the left.
- [ ] (Found along the way, 2026-12-10) A gap of a mile or more in the lane data, or at a leg's end, still reads the leg's own count, which can be lower than the road around it. Gaps under a mile read the lower side since 2026-12-10; 1,859 longer gaps, 9,233 miles, remain.
- [ ] (Found along the way, 2026-12-10) At standard pacing in rush hour, the driver's own lane change (the tap) checks the mirror and can find no gap for miles. Lane keeping on full now drops in behind a vehicle; the tap does not.
- [x] (Found along the way) Highway speed past cities on every highway, and on the open road before a town (stage 1, 2026-12-09; owner: "For most of the highway it should be at highway speed"). A leg's first posting no longer caps the whole road before it: it does only when it is a highway number (55, or 80 km/h in Canada), when it stands within 6 miles of the start, or when it is 45 or more and 10 miles or less ahead; otherwise the unposted rule answers (`ff_core::sim::limit_gaps::first_posting_caps`). Miles more than 10 from both leg ends reading under 49 because of a far first posting went from 648.6 on 17 legs to 38.4 on 5; 766.8 miles on 20 legs changed, among them US-54 Liberal to Dodge City, US-2 and the Yellowknife Highway. The through-town window at a passed city now covers US, state and Canadian highways too (`ff_core::sim::through_town`): a side reads streets under 45 mph on a US or state route (owner's rule 2026-12-08: a real 45 to 50 drop stays, never 25 to 30) and under 70 km/h in Canada, the held limit never under that side's figure, and a bend that costs the truck at the held limit keeps the road's posting. Calibration of the 45, US routes mid-leg: 2,114 miles at 45, 474 at 40, 785 at 35, 310 at 30, 206 at 25; state routes 780, 232, 340, 101, 73; Canada 448 miles at 70 km/h, 202 at 60, 426 at 50. Over 90 routes both ways: 300 passed nodes, 6 at a border, a window at each of the 294 others (154 Interstate, 38 mixed, 66 US or state, 36 Canadian); under 55 held only at the road's own posting (Muskogee, Atoka, Charlottesville 45; McAlester, Bakersfield 50; Brandon, Nipigon, Mississauga 70 km/h). Joplin onto US-69 now holds 70, where the truck slowed to 29. A passed city's line is no longer dropped behind the change-of-highway cue. Regression: `sim_passed_city`, `sim_town_limits`, `states_driving_through_town`.
- [ ] (Found along the way) Stage 2: low postings read from the map in open country, about 6,100 miles, of which about 2,300 sit in runs of 5 miles or more (187 such postings on United States legs, 1,594 miles). Each long run is being checked against the agency that owns the road: the state highway department's posted-limit data, and provincial data in Canada (found for Ontario, Quebec, New Brunswick, Prince Edward Island and Saskatchewan; statute defaults only elsewhere). The map is corrected only where that data disagrees, with the source recorded. FHWA's national posted-limit layer (2022 study, 2020 linework) only points at suspects: checked 2026-12-09, it is behind in Arkansas, Oklahoma and North Dakota, differs from Louisiana's own data at about half of 80 sampled points, misses town zones where its values are filled in, carries one value per divided highway and no truck limits.
  - [x] Stage 2 tooling (2026-12-09): a per-span corrections ledger, `data/world_source/corrections/speed_limits.jsonl`, applied by `cargo tools speed-limit-corrections` (dry run, `--write`, `--check`, and `--draft` to build records from a reviewed list of spans). Verdicts are `corrected`, `confirmed` and `rejected`. Each record names the agency, dataset, link and day read; the applied posting's source starts "Agency read: " or "Assumed (statute default): ". `osm-speed-limits` re-reads a ledger leg like any other, applies the ledger again and reports per record whether OpenStreetMap now agrees; a pin covers its span, not the whole leg. The map cause and passed-city probes are now slow tests held to a baseline that only moves down (`sim_limit_baseline`). How to fix a value: `docs/map-corrections.md`.
  - [x] The checked postings are in the ledger (2026-12-09): 547 spans on 125 legs from 45 agencies. 379 spans change a number, over 1,029 miles: 1,005 raised and 24 lowered. 168 spans, 211 miles, are `confirmed`: the agency reads the map's own number, and the span pins it to that source. 4 spans are California's statute default (Vehicle Code 22349) on CA-46 and CA-166, where the Caltrans district layer does not say where its values come from. Each span is one run as the agency posts it, however short; nothing is folded. Of the 187 United States postings checked, the agency disagreed with the map on 133, agreed on 24, and 30 had no agency data or could not be judged. A second checker read 147 records again from the agency, every disagreeing one among them, before any went in: 127 upheld, 17 corrected, 3 withdrawn (CA-46 from Wasco to Lost Hills, a 2021 layer on a road widened in 2024; US-6 over Loveland Pass, where signs surveyed in 2026 read lower than CDOT; A-40 from mile 77 to 83 on the way into Montreal, where Quebec's speed-class layer contradicts its road network file).
  - [x] The game reads short agency zones (2026-12-09). The load-time dwell filter drops a posting that lasts under six real seconds, because an OpenStreetMap posting that short is usually a way boundary. An agency reading is a sign, so three rules were added (`dwell_filter_with_signs`): a posting's run goes on through rows that post the same number; an agency reading is judged against the three-second place bar at any number; and short agency steps on one side of the last kept posting read as one zone at the number held longest, with a source that says it is derived. No constant changed. Without these the game skipped half the ledger and read 75 through Hamilton, Texas. Now it reads 376 of the 547 spans. The 171 it skips, 53 miles, are steps that last under three real seconds; none reads 30 mph or more above the agency. The map holds 21 derived zones among 17,521 kept postings. Four legs with no ledger record changed: on three Alaska legs a 55 starts 0.3 to 1.7 miles earlier, and Minot to Estevan keeps an unposted stretch at mile 94.4. Measure with `ledger_records_the_game_reads` (run by name with `--ignored`).
  - [x] The baseline counts what no agency vouched for (2026-12-09): `sim_limit_baseline` leaves out a mile whose posting is an agency reading or a zone derived from them. Open road under 49 mph that nobody has checked: 2,746 miles on US highways (3,521 before stage 2), 1,236 on state routes (1,502), 808 in Canada (892), 48 on Interstates (71).
  - [x] Bends a raised limit brings the truck to faster (2026-12-09): 16 bends, each driven clean with All assists; the slow test `ledger_bends_are_taken_cleanly_with_all_assists` drives them on every run of the ledger. With Curve assistance off and cruise held at the posted 55, the truck rolls on WV-97 between Beckley and Pikeville at the bends at miles 34.96 and 36.18, where it stayed upright at the old 40. The same road already has a 35 mph bend at mile 31.4 under the map's own 60, and both bends carry an advised 35. West Virginia's 55 is kept.
  - [x] Cruise slows for a lower limit as soon as the limit is announced, up to 5 miles out, and reaches the lower speed miles before the sign (measured 2026-12-09, older than stage 2). Great Bend toward Hays: the truck is at 25 from mile 32.5 for La Crosse's zone at mile 35.25, 2.7 miles of open 65. With more real town zones read, this costs more road than before. Time the ease so the truck reaches the lower speed at the sign. On the same drives two "Cruise easing" lines for two zones close together came 2 seconds apart and the first was cut off, and "Speed limit raised to 65" came about 3 seconds late. Fixed 2026-12-09: the window is priced in real seconds on the clock the truck slows on (`ff_core::sim::limit_ease`), planned on the brake trim cruise really uses, with a 7 second margin calibrated on a 63-case bench (`cruise_ease_bench`, slow). Measured after: on the number 4.5 to 10 real seconds before the sign at pacing 1, 10 and 20, never more than 0.8 mph over, and the spoken drop warning comes before the ease. Two zones whose eases start within 4 real seconds get one easing line, naming the lower number. "Speed limit raised" was not late: the 3 seconds was the earlier drive script's sampling.
  - [x] The limit reader reads straight road too (2026-12-10). It took a limit only at the stored line's points, which lie miles apart on straight road, so a change of limit there played miles early or late. It now reads about every quarter mile between far points as well, and such a reading takes only a way on the road both ends of its segment are on, or the last limit holds. Measured on the 2026-11-30 planet against the old reader: readings 253,969 to 1,015,186; 8,440 postings added, 2,419 removed, 8,796 moved within a mile; 5,008 miles changed up by 10 mph or more and 2,972 down; gaps 1,088 to 978 (1,241 fewer gap miles). Wrong-road reads in the in-between readings: 0. Low open-road miles nobody vouched for: US highways 2,789 to 2,598, state routes 1,245 to 1,054, Canada 808 to 670, Interstates 50.6 to 52.7 (each added stretch listed in `sim_limit_baseline.json`). A first posting too short to be heard no longer caps the road before it (38.4 capped miles to 20.0). Bends the re-read brought the truck to faster: 175 driven with All assists, no damage and no rollover (159 to the end; 16 stopped at a border booth). The ledger re-applied cleanly.
  - [x] (Found along the way) The 73 legs the reroute work moved are re-read on their new lines with the new sampler (PR 1003). Bends under a limit raised by 10 mph or more: 12, all driven clean.
  - [ ] (Found along the way) Before a one-mile town zone, cruise is at the lower speed 1.4 to 2.5 miles early at pacing 20 (agent drives, 2026-12-10). On US-95, "Cruise easing to 30" came 3.9 miles before Luning's 25 and the truck was at 32 with 1.3 miles to go; Mina, and the 30 on Brownwood to Lampasas, went the same way. The 2026-12-09 timing fix was measured in real seconds, so measure these in real seconds and in miles: the re-read added many short zones. On the same drives, "Speed limit raised to 110" came about 1.5 miles after an "80 for 3 kilometers" stretch ended (Calgary to Brooks), "Speed limit raised to 65" was said twice half a mile apart at the start of an unposted stretch (Brownwood to Lampasas), and "Speed limit drops to 35 in 5 miles" was said twice 1.2 miles apart (Lewiston to Coeur d'Alene).
  - [ ] Work zones and heavy traffic still ease from their spoken warning, 2 miles out: 150 real seconds early at pacing 1, 19 at pacing 10, 15 at pacing 20 (measured 2026-12-09). Pricing the zone from its own start broke five tests that pin the cap from the warning, so it needs its own change.
  - [ ] After the lane closure near mile 20 on Great Bend to Hays, cruise came back at 55 in a 65 ("Cruise resuming, 55.") and held 55 (agent drives, 2026-12-09). Not yet looked at.
  - [ ] `cruise_loop.rs` is 1,230 lines after the limit lookahead moved to `cruise_limit_ahead.rs`; split it under the 1,000 line rule.
  - [x] Cruise hit a semi doing 26 on the climb past Silverthorne at pacing 20 with all assists, three real seconds after "Slow semi, 0.5 miles" (agent drive, 2026-12-09). The truck and traffic brake on the real clock while the road is compressed, so a gap closed twenty times faster than cruise had planned for. Fixed 2026-12-09: cruise prices its approach on the paced clock, and `ff_core::sim::traffic_clock` holds the clock down only as far as the road left needs to shed the closing speed, then eases back over 3 real seconds. Lane keeping on full with a lane open is left at pace, since it passes on the hazard call. Bench (`traffic_pacing_bench`): slow leads at 26 and 45, stopped traffic, a cut-in, a braking lead, a merge and a passable lead, level and 3.2 percent, loaded and empty, at pacing 1, 10 and 20. Before, slow leads and stopped traffic drew "Brake!" and automatic braking at 10 and 20 and never at real time; after, no pacing draws a brake call real time does not. Cost: closing on a slow lead at pacing 20 takes 55 to 72 real seconds instead of 8 to 33; the observe readout names the hold ("Clock: x1.0, closing on traffic").
  - [ ] (Found along the way) The traffic-rate sweep (`states_driving_traffic_rate.rs`) counted lead-vehicle "Brake!" calls at pacing 10 as the cost of traffic. With the clock held while closing, its manual driver meets slower vehicles the way it would at real time, and the bounded sweep drew no such call in 698 miles, so the tests that check every call has a real cause now check none. The guard test counts vehicles the truck caught up to instead (2026-12-09). The sweep needs a measure of what traffic costs that does not depend on the pacing.
  - [ ] (Found along the way) A lead braking hard from 55 to 20 draws "Brake!" behind it at every pacing, real time included, with all assists (traffic pacing bench, 2026-12-09). No collision; whether cruise should absorb that without the call is its own question.
  - [ ] Left for later passes: Canada's unposted stretches (14 records; Saskatchewan Highway 39, Quebec village zones); confirmed spans for the 24 postings where the agency agreed with the map throughout; truck postings (US-395 Sherwin Grade, where Caltrans posts 45 for southbound trucks and the map has 35; I-5 Grapevine; I-90 in Montana); postings with no agency data (Nevada, Caltrans District 10, British Columbia, Alberta, Manitoba, Yukon); about 17,300 United States miles with no posting where the FHWA layer has one. Seen outside the checked postings: US-82 west of Gordo, Alabama reads 65 where ALDOT has 45, and the leg still follows the old road past the Gordo Bypass opened 2026-07-28; US-17 at Murrells Inlet reads 55 where SCDOT signs 45 from mile 79.6 to 83.8; the Green Bay to Grand Rapids and Hanover to Lancaster leg lines leave their highway for a short loop.
  - [ ] (Found along the way) The stored lines of 309 legs cut corners of their road by more than the 90 m the speed limit reading matches within, by up to 290 m (measured 2026-12-09 on the 2026-11-30 planet), about 2,000 quarter-mile readings. A reading between two stored points there reads only the road its segment is on, so a change of limit on such a corner lands at the next reading that finds the road. Storing those lines more densely fixes it. Worst: Lake Havasu City to Yuma and Blythe to Lake Havasu City (AZ-95, about 90 readings each), Atlanta to Dallas (I-20), Brownsville to Laredo (US-83), Spokane to Seattle (I-90), Dallas to Albuquerque (US-287), Provo to Las Vegas (I-15), Hobbs to Lubbock (US-62), Springfield to St. Louis (I-44), Cleveland to Chicago (I-80).
  - [ ] (Found along the way) At a leg's start the limit reader skips the road between a town street and a numbered highway, so the town's limit can run on along a freeway: Denver to Silverthorne plays Denver's 30 on the 6th Avenue Freeway to mile 11.7. Stage 3's agency records cover the known cases; the other held stretches are listed in the brief 11 notes.
  - [ ] (Found along the way) The Mackinac Bridge's 20 mph truck limit applies only to vehicles over 30 tons (60,000 lb), by the Mackinac Bridge Authority's Rules and Regulations page (mackinacbridge.org). The map reads OpenStreetMap's `maxspeed:hgv` there and applies 20 to every truck.
  - [ ] (Found along the way) Truck limits are read only where OpenStreetMap tags them (`maxspeed:hgv`), so Michigan's 65 mph freeway limit for trucks and California's 55 mph for trucks appear on some stretches and not on others.
- [ ] (Found along the way) Stage 3: trip starts and ends on US, state and Canadian highways, with the Bismarck and Great Falls bridges.
  - [x] Stage 3 tooling (2026-12-10): a third kind of record, `derived`, for a number a stated rule picks from two sources (the lower of a state's layer and a recently edited OpenStreetMap); it names both inputs and the rule, needs a note, cannot be confirmed, and its posting's source starts "Derived (lower of two sources): ". The load-time dwell filter treats such a posting as a sign, like an agency reading, without counting it as the agency's own number. A span may now start on town miles before a leg's first posting (`replaced` is an empty list); it must end at a posting or where another span starts. `--draft` adds to the ledger as it stands.
  - [x] The first and last 10 miles of legs, read from each state's own layer by a script and re-read by a second checker (2026-12-10): 312 spans on 96 legs from 25 agencies, added to the stage 2 ledger. 154 raise a number (287.7 miles), 50 lower one (50.6), 12 do both (19.4), 91 are confirmed (122.2), and 5 sit on town miles the map had no posting for (the Liberty Memorial Bridge out of Bismarck is 40; Great Falls to Havre). 309 are agency readings, 2 derived (Denver's 6th Avenue Freeway, which no longer plays Denver's 30 to mile 11.7), 1 assumed (Minnesota's 70 on I-90 from the state line at mile 17.7). The re-read had already fixed 43 candidates; the 39 the second checker re-read are confirmed records, and 4 derived ones were left out. Spans on the 2026-12-10 re-routed legs were placed on the new lines; Kalamazoo to Detroit (4 spans) and one Longview to Texarkana span no longer sit on the road and were dropped.
  - [x] US-2 from Everett to Wenatchee (player report, 2026-12-10): WSDOT's legal speed limits, read twice from the State Highway Log layer with both directions agreeing, placed by the coordinates of each milepost end. The 50 stretches between Sultan, Startup and Gold Bar now play at pacing 20 and 10 (driven 2026-12-10). Three WSDOT postings are still too short to play: 0.64 mile of 55 west of Monroe (the 45 after it starts there), and 50s of 0.72 mile at milepost 48.49 and 0.67 mile at milepost 84.25.
  - [ ] (Found along the way) With all assists on, the truck held about 40 through each 50 between Sultan and Gold Bar: each is 1.1 to 1.2 miles long, and "Speed limit drops to 35 in 1 mile" came at or just after "Speed limit raised to 50" (at mile 25.15 the raise was not said at pacing 20). Whether cruise should take a 50 that short is a design question.
  - [ ] Held back from stage 3 (director's ruling 2026-12-10: accepted): Great Falls to Shelby's six town spans (with them in, Great Falls' 30 became the leg's first posting and played on I-15 to mile 12.1, because every short posting after it, the map's car and truck rows included, folds at load), and the Yellowknife Highway's assumed 90 km/h, written against an older map (with it in, 70 km/h played from mile 98 to Fort Providence), and CDOT's 0.93 mile of 55 on the Grand Junction business route of I-70 (with it in, the 45 before it folded into it and the 45 after it was held at 55 as a stray run, where the map held 50). And five records whose new number was carried past them by a fold, a hold or the unposted-miles rule, over miles where the state reads lower: Carlsbad to Fort Stockton 6.79-10.4 and Carlsbad to Odessa 6.79-11.3 (their 65 ran on over unposted miles where NMDOT reads 65 down to Loving's 30), Amarillo to Albuquerque 2.35-3.33 and 3.33-4.3 (they made the 45 after them a stray run held at 50; TxDOT reads 45), and McKinney to Tyler 100.5-103.89 (its 60 ran on over 0.7 mile where TxDOT reads 45).
  - [x] Silverthorne to Denver: with Denver's 30 gone from the 6th Avenue Freeway, the ramp between I-70 and US 6 reads the map's own 65 for it (CDOT reads 65 on both roads it joins) instead of the 55 the stray-posting hold gave it. Director's ruling 2026-12-10: a limit is not lowered for a bend; its advisory and curve assistance do that. `sim_stray_posting` now pins that nothing is held there, and the slow bend test drives the bends under every limit raised outside the ledger's spans, this ramp among them.
  - [ ] Where the game's limit differs from a new span by 10 mph or more, or moved outside the spans, at 0.1-mile samples: 61 runs inside spans and 15 outside, nearly all short agency steps the load-time dwell filter folds into the posting beside them (Midland to Lubbock plays 75 to mile 116.0 over TxDOT's 0.5 mile of 45; McKinney to Tyler plays 60 over 1.4 miles of 50 and 45). Listed in the brief 10 notes; how short a posting plays is the loader's rule.
  - [ ] Left for later: 82 leg-end postings in states with no speed layer read so far (Georgia 20, Illinois 13, California 8, Nevada 7, Wisconsin 6, Kentucky 4, Missouri 4, and others), and two in New York whose service did not answer.
  - [ ] Left for later: 312 leg-end postings where the federal layer disagrees on only 1 to 2 miles.
  - [ ] Left for later: Canada's leg ends, and leg-end miles with no posting on legs other than Bismarck to Dickinson, Great Falls to Shelby and Great Falls to Havre.
  - [ ] Left for later: eight records withdrawn at the second reading, where the state layer and a recently edited OpenStreetMap disagree and the state's number is the doubtful one (Indiana US-41 and SR-46, Houma, Muscle Shoals, the Pennsylvania Turnpike at Cranberry, which reads 65 in PennDOT's layer and went to 70 in 2016).
  - [ ] Left for later: Yellowknife Highway miles 100.3 to 100.45 keep 30 km/h until a sign check.
  - [ ] Left for later: a screen for postings above the state's highest legal limit, with a cited table of those limits and a count that may not rise. The refresh gate's slot "postings above the legal maximum" waits for this test. Two short ones are in the map now: San Francisco to Portland miles 13.0 to 13.3 (85 for trucks in California) and Winchester to Hagerstown miles 35.5 to 36.0 (75 at the Maryland line).
  - [ ] Left for later: on a fresh OpenStreetMap cut, `osm-speed-limits` writes a fold count its own output does not match (`data_limit_artifacts::the_loader_folds_as_many_postings_as_the_screen_counted`: the screen counts 142, the loader folds 133). Found by the refresh command's dry run on the 2026-11-30 cut; the base data passes.
  - [x] Second reading of two candidates (2026-12-10): both withdrawn, no record. Washington to Richmond, the Rochambeau Bridge (I-395, about miles 2.2 to 2.8): DDOT reads 45 southbound and 40 northbound; one profile serves both directions, so the map's 40 stands. New Orleans to Houston west of Beaumont: TxDOT's layer reads 65 from about mile 269.3 to 319, but TxDOT re-signed that stretch from 65 to 75 in March 2026 (ABC13, 2026-03-20), so the layer is older than the signs and the map's 75 stands. The 55 through Beaumont runs to mile 269.3 westbound and only to 264.3 eastbound; the map's 55 to 264.4 stands.
- [x] (Found along the way) Passed towns (2026-12-10, the owner's choice, with no setting): in Relaxed and Standard, a town run inside a leg (45 mph or less, under 70 km/h in Canada, with highway limits on both sides) is held at the lower of its two neighbours when the truck would be inside it for under 60 real seconds (`sim::town_pass`, `ThroughTownKind::PassedTown`). Bends split it as they split a stray posting. Truck postings, booth approaches, leg ends and the trip's own towns are never held. Real time plays every posting. Of 1,874 town runs, 1,626 are held at Relaxed (2,965 miles) and 1,747 at Standard (3,659 miles). On the eight measured roads the share of real time at highway speed rose on every road with a held town: Fallon to Tonopah from 44 to 65 percent at Relaxed and from 20 to 37 at Standard.
  - [ ] Left for later: `town_pass_bends` drove 705 of the 706 held towns that have a bend. Washington DC to Charlottesville was not staged, because the harness route for that pair does not run that leg.
  - [ ] For the owner's ear: a held town whose two neighbours differ still says the step between them ("Speed limit reduced to 50." where Sultan starts), and a hazard seeded inside a held town is met at highway speed (the loose lumber in Hawthorne, stopped by automatic braking with no damage).
- [ ] (Found along the way) The agent server's `start_at` with feature `departure` finds nothing from a city whose shippers have no street route (Fallon and Brownwood on 2026-12-10, after the street routes were rebuilt): the finder lists only facilities with a departure route (`playtest::road::departure_hits`). A loaded departure by the plain access road should stage too.
- [x] (Found along the way; owner, 2026-12-09: no, cruise lets go and the driver brakes) Whether cruise and the speed keeper should brake for an advised bend with Curve assistance off, or only stop pushing as now, is the owner's call; written up with a recommendation in the project files, `missing-roads/false-limit/cruise-braking-question.md`.
- [ ] (Found along the way) A co-driver with no chains aboard still drives into a staffed chain control and is cited before waking the player.
- [x] (Found along the way) Chains used right cost the base rate (owner report, 2026-11-23: chains put on for a posted law still wore out and damaged the truck). Measured on Donner: one clean use (8 miles of snow at the cruise cap, then the assist taking them off 0.9 mile into bare road) cost 15 to 17 percent of a set. Cruise holding 30 sat a hair over and paid the overspeed rate, and bare road paid 40 times the base rate from the first foot. Now the overspeed rate starts over 32, the same number as "Too fast for chains.", and each bare stretch has a 2 mile grace at the base rate, counted on the truck (`TruckState::chain_bare_mi`); `ChainSet` reads it and reports `on_bare_wearing` past the grace. The same use now costs under 2 percent; chains left on bare road at chain speed still slap at about 12.6 miles and snap at about 14.5. Fixed 2026-11-23.
- [ ] (Found along the way) The 2 mile bare-road grace for chains is a first figure, for the owner's feel.
- [x] (Found along the way) Cruise keeps a chained truck at chain speed downhill (2026-11-23). On Donner, cruise "held to 30 for chains" ran 33 to 35 mph down the descent: the speed it banks for a climb in the preview went past chain speed, and the drums waited for 2.5 over. Now the bank stops at chain speed and the drums snub a mile over. Before: top 35.2 mph, 19 percent of the descent over 32, 7 snubs, air low 104.5 psi, 0.41 percent wear a mile on snow. After: top 31.0, never over 32, 13 snubs, air low 99.7 psi, 0.20 a mile. "Too fast for chains." now speaks at each new onset (past 32 after being back at 30), where every onset after the first was dropped as already said.
- [x] (Release gate) No sharp bend where the road is straight (missing-roads pass, 2026-11-23: "Sharp left, too fast. Slow to 34 miles per hour." on Freeman Mill Road in Greensboro, a straight road where its two carriageways become one; a driver who brakes on the call slows for nothing, one who trusts the road rolls over at 35). The curve sweep read the sideways step in the map's centreline as a 214 ft bend. A fifth curve screen, `ff_core::data::curve_road`, reads each leg's archived road at load and drops a sharp or hairpin bend whose road turns less than a quarter of what the record claims, once carriageway steps (two opposite turns under 45 degrees, 30 m apart, cancelling to under 8) are taken out. It takes 27 of the 287 sharp mainline bends on dev's 1,570 legs (share in `curves.jsonl`'s meta); six sampled against OpenStreetMap were all a one-way carriageway meeting its two-way road. Every bend on US 421 over Iron Mountain and both 20 mph corners out of Marshalltown on the Ottumwa road stay. Fixed 2026-11-23.
- [x] (Found along the way) A sharp bend is called on the speed the truck will bring to it under cruise or the keeper, not the speed it has now (2026-11-23). Out of the Greensboro yard cruise was taking a truck at 32 up to 45 and the 30 mph bend 0.15 mile ahead was never called; the call now comes at about 26 mph, a quarter mile out. Whether cruise should brake for a called bend, and not only stop pushing, is a question for the owner.
- [ ] (Found along the way) Some baked bends turn the wrong way: the road under them turns against the record by more than a quarter of its claim, often a lead-in fragment beside a real corner of the other direction (6 sharp and 21 moderate on dev, among them a 15 degree right on the Allentown to Trenton leg where the road turns 78 left). The road turn screen keeps them; the fix is a re-sweep of those corners, not a drop.
- [ ] (Found along the way) Moderate bends (advisory 40 to 50) are not judged by the road turn screen; 77 of 1,029 on dev turn under a quarter of their claim. Judge them once the call and cruise effect of a moderate bend is checked on a drive.
- [x] Newspaper driver app (2026-11-22): Driver apps and the Online menu read the weekly driver paper from orinks.net (`GET /api/freight-fate/news`), a section at a time. Hidden until the site publishes an issue: no row, line or setting mentions it while the game holds none. The fetch, the saved copy and the held issue are `crate::newspaper` and `ff_core::newspaper::PaperState`; the agent server's `status` reports it and `scenario` stages one from a file.
- [ ] (Found along the way) When the paper launches with the 2.0 alpha, add its changelog bullet, manual section and ontology row in one commit (written in the project files, `newspaper/n5-launch.md`).
- [ ] (Found along the way) A game that is offline, or has Online services off, keeps the newspaper issue it saved until it next fetches, so it can keep naming a driver who has since turned Profile sharing off. Online, opening the app fetches again once the saved issue is five minutes old, the length of the site's cached read.
- [x] No more low bridge and weight limit calls (owner, 2026-11-22: they spammed the player about bridges a truck never meets). Routing already avoids anything a legal truck cannot pass, so every call ended "Your route clears it"; Joplin to Tulsa spoke up to 122 of them. The `corridor.restrictions` layer, its parser and the bake stay for a route that weighs the truck's own height and weight. The dispatch board help no longer promises restrictions in Route planning, which never listed them.
- [x] Opt-in cloud resume (owner request): main-menu checks pick up clean, tracked careers from another device; changed local copies use the existing Cloud backup conflict choice. Off by default.
- [x] Account deletion: the Online menu can start deletion of an orinks.net account without a connected driver. Finishing deletion requires the orinks.net deletion page to be live.
- [x] Guest drivers (built 2026-11-07, merged to dev 2026-11-17): Drive online as a guest on the Online menu gets a word-list name from orinks.net and turns Profile sharing on; Guest name asks for a new one; guests are on the board only, so a profile, road journal, achievements and cloud backup stay account-only. An account with no driver yet takes the guest over when it connects. Needs the orinks.net guest routes live on the production site.
- [x] Main voice (built 2026-11-17, owner request): Settings, Speech has a Main voice row above Driving event voice. Automatic stays the default; the player can pick any voice that can speak right now (a running screen reader, SAPI, Windows OneCore, Narrator while it runs, the built-in voice). The choice is saved as is and never rewritten: while the chosen voice cannot speak, the automatic pick speaks and the row says the voice is unavailable, and the health check binds it when it returns. When Driving event voice names the main voice, events go through the main voice and the event row reads "main voice"; the saved event voice is kept, so moving the main voice away brings the separate voice back. Hearken PR 74 (`main_backend_options`, the Narrator gate, the shared event voice).
- [x] Outside ambience (built 2026-11-19, player request relayed by Orinks 2026-11-19): insects at dusk and night on warm nights (one recording; a second night's recording, alternating night by night, was dropped by Orinks's ear on 2026-11-20), birds at dawn and by day from freezing up, and a river under the truck at each OSM river crossing, held 6 real seconds past it. Heavy rain, storms, snow and ice are quiet. Each bed plays a clear copy on the driver's side and a muffled copy centred, crossfaded by the driver window's glass; the window, the scene and the water are state machines in `ff_core::sim::cab` and `sim::outside`. Replaces the old `ambient/night` bed. Sounds from OpenGameArt (CC0 and CC BY), prepared by `sound-test/outside_ambience.sh`.
- [ ] (Found along the way) Outside ambience levels are first guesses for Orinks's ear: the beds' levels, the insects' window-up level at highway speed (about 4 dB over the road and engine at 65 mph in the 2 to 4 kHz band; Orinks heard it through the glass in a recording), and the river's level.
- [x] Road seams (built 2026-11-19, Orinks asked the same evening; on the pavement layer 2026-11-20): a two-part thump at each seam, the steer axle and then the drive tandem a wheelbase (5.2 m, assumed) behind, so the gap widens as the truck slows. The layer decides where: full seams on jointed concrete, louder on fair and poor faulting, softer ones on asphalt over jointed concrete, none on asphalt or continuous concrete. Bridges and causeways from the layer have a heavier joint under all three axles, thinned for pacing. Where the layer reads nothing the stretches are still invented (`ff_core::sim::road_texture::RoadSurface::Invented`, drawn from the drive's road texture seed). Sounds are pitched cuts of the in-repo seam thump (`sound-test/road_seams.sh`). Detail: [November 20](#november-20-seams-and-joints-from-the-pavement-layer-found-along-the-way).
- [x] At highway speeds the steer and drive axle thumps share the available level as they come closer together. The roughly 4.6 m slab spacing, controller pulses, pavement condition and heavier bridge joints stay intact. Checked on I-80 at 70 mph in all three views.
- [x] On a steep bend, automatic downshifts account for the speed gained with the clutch open. Cruise compares the gear with the current bend speed and lets the Jake ease off when it holds the truck below target. On the Mammoth Lakes descent the truck held sixth through a bend where it changed gear 18 times before.
- [x] The fleet trucks keep the original rig horn. Aero and touring trucks use a dual horn, classic, mountain and heavy trucks get a long horn, and city and vocational trucks get a brighter horn. The horn follows the truck across engine choices. Older packs fall back to the rig.
- [x] The recorded Jake holds a steady 1,600 RPM over 144 revolutions. Cab glass and window position filter the exhaust in the driver's seat. The hood and chase mixes keep the exterior sound.
- [x] The 21 moving traffic loops include recorded tires and engines. Hearken follows each vehicle. Traffic in the next lane fades with distance as it passes at highway speeds. The patrol post on the left and the overtake on the right use separate headphone and speaker recordings. Mono keeps one centered pass. Police warnings and sirens retain their own triggers.
- [ ] Audition a licensed recording of an actual highway seam when one is available. The bridge joint level, surface condition factors and joint spacing on short spans are still listening estimates.
- [x] Volume rows of their own (Orinks, 2026-11-22): Settings, Audio has Outside sounds volume (the birds, insects and rivers, which rode Weather sounds volume and still duck with it under speech) and Road surface volume (seams and bridge joints, which rode Gameplay cues volume and, like the cues, never duck). A settings file from before them starts each at the volume it split from.
- [x] Grate deck hum (Orinks, 2026-11-22): on an open steel grate bridge deck the tires hum, pitched by speed (rate = speed over the loop's reference speed) on Road surface volume, never ducked, nothing spoken. Grate decks are read from the National Bridge Inventory; no reading means quiet. Route miles pass faster than the wheels turn, so the hum holds at least 3 real seconds. `ff_core::sim::road_texture::song::TireSong` is the state machine; the agent server's `status` reports it, `scenario` holds it with `tire_song`, and `start_at` finds `grating`. Sounds are synthesized in-repo (`sound-test/synth_road_song.py`).
- [x] Bridge crossing, highway groove/bump, and turbocharger audio pass (2026-11-23): replaced pure-sine `tined_whine.ogg` with a broadband grooved-concrete tire hum (unused since the grooved whine was removed on dev, PR 819), replaced `grate_hum.ogg`, `bridge_joint_01..03.ogg`, and `seam_steer/drive_01..04.ogg` with CC0 real recordings, added a concrete `vehicle/bridge_deck.ogg` bed on `CH_BRIDGE_DECK`, lifted `ambient/river_sealed.ogg`, and added a `ff_core::sim::turbo::TurboState` spool + release layer (`CH_TURBO`, `vehicle/turbo_spool.ogg`, `vehicle/turbo_blowoff.ogg`) scaled by per-truck `TruckSpecs::turbo_level` and `engine_tune` upgrades.
- [x] Main engine recording cleanup (2026-11-23, Orinks listening pass): the default engine now uses five approved stereo cab loops with bounded RPM tracking, narrow adjacent-band handoffs, and phase-matched loop boundaries. A cleaner same-truck mid loop removes a repeating air-release-like burst. The synchronized Mack E7-460 startup and matching shutdown hand off naturally to and from the running engine. The old mono 1.9 ring, pitched-loop fallback, random wobble, broad band crossfades, cab filtering and default-pack samples are removed. Licensed staging strips those samples from its base pack and requires all five private loops plus the startup and shutdown.
- [x] Pre-alpha audio realism pass (2026-11-24): removed a baked-in repeating 3 kHz beep burst from `traffic/highway_bed.ogg`, suppressed highway slab seams while crossing bridge spans (`road_texture.rs`) while lowering `BRIDGE_DECK_LEVEL` and `BRIDGE_JOINT_LEVEL`, added the recut `engine_stereo/high` boundary in `hearken_clips.rs`, softened automatic shift ducking/clunk levels in `driving_updates.rs`, and stopped `ramp_crossing.rs` from playing `events/ramp_light_green` on yellow passes.
- [x] (Found along the way) Pre-alpha automatic upshift timing: under power, the engine note drops during the shift and a single clunk marks the next gear taking load.
- [x] (Found along the way) Blend separate high-RPM Mack pull and coast recordings by engine load when supplied by the licensed pack.
- [x] Matched Mack cab engine set, real turbo and axle whine (2026-11-30): every band of the stereo cab engine has a pull loop and, where the recordings allow, a coast loop, blended by throttle; cut from the Mack 427 coast and pull recordings with seam, narrow-tone and channel-balance checks (`/mnt/project-files/mack-engine/report.md`). The turbo spool and release are cut from Mack turbo recordings. A rear axle whine on `CH_DIFF` follows driveshaft speed, its level set by load (`ff_core::sim::driveline_whine::DrivelinePhase`, reported on the agent server's STATE line; it is derived from the drive every frame, so a scenario cannot hold it).
- [ ] (Found along the way) Mack engine, turbo and axle whine levels are first guesses for Orinks's ear, from the audition clips in `/mnt/project-files/mack-engine/audition/`; the real in-cab turbo whistle sits near 10.7 kHz, far higher than the old synthesized one.
- [x] Launch through the low gears (2026-11-30, Orinks: the first five gears sounded like the engine revving with the truck not moving): an upshift the revs have earned under power is taken in any gear, not only from fifth, so no gear waits on the 2,200 limiter; full throttle shifts gears 1 to 5 at 1,775 RPM (plus the grade's raise), and a skip out of the low box is taken when the landing gear still accelerates the rig at 1.35 m/s^2 (Orinks picked skips at full weight, 2026-11-30: the heavy hauler at gross keeps about 1.6 in the landing gear on the flat, 1.49 at the 1 percent grade where skips already stop, less 0.14 for room). An empty heavy hauler goes 3-5-7-9-10, half load 2-4-6-8-9-10 and gross 1-3-5-6-7-8-9-10; above a 1 percent grade every truck takes every gear, and at gross 60 percent engine wear or 30 percent damage on the flat (40 and 20 on a 1 percent grade) turns the skip off. Of the catalog's 35 trucks at gross the weaker twelve go 1-3-4-5; six sit within 0.1 of the threshold in fifth and change between 3-5 and 3-4 with a slight rise. The July ruling that each low gear revs out then waits is retired. A loaded launch to 30 mph takes 12.5 s against 15.1 on the old build.
- [x] Stepped cab engine (2026-11-30, second and third passes on the same change): 12 pull and 10 coast loops plus idle, cut about every 6 percent of RPM from the Mack 427 sweeps and its two steady highway cruises, listed in the pack's band table (`engine_stereo/ladder/bands.json`); neighbours hand over at equal power inside a 6 percent pitch window, and only loops near the engine's speed run. Where the truck dwells (cruise at 55 to 70 mph, the top of a gear) loops run 3 to 8 seconds, several chained from more than one sweep. Pull and coast hand over between 4 and 16 percent engine load, so a lift changes the sound within a fraction of a second and a part-throttle cruise plays the pull side alone. The cutter rejects a window far quieter than the rest (the idle tail of 858 once shipped as the 1,970 RPM pull) and one whose lines fit a half or a third of its RPM. A fourth pass evened each loop along its length and held the turbo whistle recorded in some takes at the loop's quiet level, so nothing in a loop swells and comes back with it (Orinks heard one every few seconds in the 65 mph cruise). A pack without the table plays the five bands.
- [ ] (Found along the way) No Mack recording has in-gear sound between idle and about 1,050 RPM, or coasting between 720 and 1,110 RPM, so the engine still stretches there: on the throttle from 689 to 987 RPM and above 2,089, off it from 764 to 1,043 and above 1,813. A recording in those ranges would replace the stretch.
- [ ] (Found along the way) Three loops the truck can dwell on are under 3 seconds because only fast sweeps cover them: the 1,236 RPM pull (2.5 s, cruise near 55 mph), the 1,389 RPM pull (2.7 s, near 60 mph) and the 1,970 RPM pull (1.5 s, the top of a gear). A steady recording at those speeds would lengthen them.
- [x] (Found along the way) A tick at low speed (Orinks, 2026-12-01, cruising on facility streets): eight engine loops that play while driving slowly (the 720 RPM coast, and the pulls from 1,050 to 1,630 RPM) carried a burst between 1.5 and 7 kHz once per engine cycle, up to 8 dB over the cycle's median. Each band from 1.3 to 7 kHz is now cut by engine phase on its own, with its slow level kept as it was, so every band measures 3.5 dB or less and the whole upper band 3.0 or less, near the highway loops Orinks approved. The sound under 1.3 kHz and the other 15 loops are unchanged; the idle loop measures the same burst and stays as recorded, on Orinks's word that it needed no recut. Checked by measurement and by Orinks's ear on the pull-away clip.
- [x] (Found along the way) The engine's repeat while coasting on streets (Orinks, 2026-12-01: "you can hear where the game loops it"): six short coast loops are recut longer from the same recordings, each chained from every coast-down within 6 percent of its speed, with every join and the loop's end on a whole number of engine cycles. The 720 RPM coast went from 0.86 to 0.83 s (one short rev is all there is), 1,110 RPM from 1.12 to 2.16 s, 1,166 from 1.44 to 2.78 s, 1,236 from 1.41 to 4.47 s, 1,654 from 1.67 to 8.49 s and 1,710 from 1.56 to 7.16 s. Level and tone match the loops they replace; the 720 RPM coast has the tick cut again. Orinks, 2026-12-01: "good enough for alpha."
- [x] (Found along the way) The on-throttle engine sounded like an outside recording (Orinks, 2026-12-01: "the engine sound used when throttling is actually an external sound"): the Mack 427 cab recordings carry 500 Hz to 2 kHz 10 to 13 dB stronger on the throttle than coasting, the balance of an under-hood recording. The twelve pull loops are turned down between 350 Hz and 8 kHz toward the coast loop nearest in RPM, by 85 percent of the difference: 9 to 13 dB near 1 kHz below 1,500 RPM, 2 to 5 dB above 1,600 RPM, where the coast recording is bright too. Loop level, loop seams and the sound under 350 Hz are kept. Orinks chose this strength by ear from three clips of one street drive. The licensed pack holds no other in-cab driving recording, so a different cab sound would need a new recording.
- [ ] (Found along the way) The turbo is 6 dB louder with the driver window all the way down: a first guess for Orinks's ear.
- [ ] (Found along the way) The axle whine changes only in level between drive and coast, from one loop; a separate coast-side recording would give coast its own character.
- [ ] (Found along the way) Pre-alpha audio follow-up: replace the temporary Mack shutdown source with a cleaner single-perspective spin-down recording.
- [ ] (Found along the way) Grate hum level (`HUM.level`), hold (`HUM_MIN_S`) and pitch pick (grate a, 5 inch bars, raised 4 dB) are first guesses for Orinks's ear.
- [ ] (Found along the way) `start_at grating` stages at highway speed, so the Main Street Bridge, 0.9 mile from Jacksonville, cannot be reached at 30 or 45 mph; drives at those speeds use Cape Fear Memorial.
- [ ] (Found along the way) The 0 and 10 degree lines for birds and insects are assumptions, not sourced; regional and seasonal bird variety, lakes and the passenger window are not covered.
- [ ] (Found along the way) The Speech voice row sets one installed voice for whichever bound voice lists voices first (the main voice, then the event voice), so the event voice's own installed voice cannot be chosen when both have lists, and a voice does not remember its own installed voice when the main voice changes.
- [ ] (Found along the way) Hearken's own settings screen still offers only a built-in voice toggle, not the full main voice choice.
- [ ] (Found along the way) The agent server's `status` tool presses the readout keys, and inside a settings menu those keys change rows: one drive of 2026-11-18 changed the event voice and the language that way.
- [x] Road journal deliveries name their catalog keys (built 2026-11-22, for the orinks.net driver newspaper): payload version 2 adds the cargo, origin and destination keys and the trip's road conditions (weather kinds driven through, a chain law in force, work zones, open scales, clean inspections), tallied in `ff_core::sim::road_tally` and kept in the active-trip snapshot. The catalog export lists `cargoLabels`, `weatherKeys` and `weatherLabels`. Version 2 waits for the site's version 2 check to be live on orinks.net main, because the live site refuses fields it does not know.
- [ ] (Found along the way) The agent server's `start_at` finder found no open scale on the six corridors tried on 2026-11-22 and no construction zone on Indianapolis to Columbus, so neither can be staged for a drive; the road tally's scale and work-zone counts are covered by an integration test only.
- [ ] (Found along the way) Where the saved event voice is not on the machine, the voice standing in for it can be the built-in voice (Linux with Speech Dispatcher, a Mac without VoiceOver), so road events default to the built-in voice there.
- [x] (Found along the way) Cruise in a low-speed zone pumped the brakes behind a slower car and ran the air down to the spring brakes (issue 520, a 1.9.5 log: twice in two minutes in a Waco work zone, behind a car doing 21 with the zone held at 30). The low-speed half matched the car only while the gap was inside a window priced from the truck's speed now, so its own brake shrank the window back past the car, it let go, throttled up and braked again: 34 applications and 125 psi to 40 in fifteen seconds on a bench. Highway work zones moved to adaptive cruise in 1.9.6, which follows the same car on one application, so that zone no longer does it; streets, facility approaches and merge lanes still did. Fixed 2026-11-15: once it starts following a slower vehicle it keeps following it until that vehicle speeds up past the zone's number or stops being the lead (`ff_core::sim::keeper_follow`; the agent server's `observe` reports it as "following traffic"). Bench: one application, 124 psi held.
- [x] (Found along the way) The line a resumed drive opens with stayed partly English in every translation but Vietnamese (found in the 1.9.7 release review, 2026-11-21; in 1.9.6 too): "Press E to start the engine.", the parking brake pointer and, on the short line, "parking brake set". The truck's state was two or three holes side by side at the end of the line, and a translated line split them mid-sentence. Fixed 2026-11-21: the state is one hole in both lines, every catalog carries the new lines, and a test says the whole line in all eleven languages. The sentence "Simulated weather: ..." also said fallback weather in ten languages; it now says simulated weather.
- [x] (Found along the way) Every catalog had entries filled with their own English, which `l10n-check --stats` counted as translated (2026-11-21): French said "fog", "rain" and "snow" in a weather report, Spanish left most weather alert names. Fixed 2026-11-21: about 1,030 of the 1,290 entries on the lists (where one language kept the English and at least six others translated it) are translated now, from weather and alert names to rank titles, fatigue states, controller buttons and the startup log. The rest are words that really are the same in that language (French "Garage", German "Status", Italian "Radio") and carry a `# same as English` comment. `l10n-check` now fails on an entry that equals its English while six or more other languages translate it, unless that comment is there.
- [ ] (Found along the way) Lines built from English pieces stay partly English in every translation. A German drive on 2026-11-21 heard "Diese delivery geht vom letzten Haltepunkt aus weiter", "parcel loose" in the market watch and "Start auf a service road", and one line out of order ("Trotzdem beenden und 1183 Meilen. verlieren"). The drivers on duty and cloud save counts add "s are" or " is" to an English noun, which Chinese and Vietnamese cannot translate. Each needs the whole line as one template.
- [ ] (Found along the way) The low-speed half of cruise still re-presses about six times in two minutes following a car at 21 down a 3 percent grade (air stays near 100 psi); adaptive cruise on the same bench re-presses twice.

- [x] (Found along the way) Sound or the built-in voice stays off after a Bluetooth headset connects, disconnects or drops out (a player said on 2026-11-13 that issue 483 was back in 1.9.6; the report had no log). The device code was the same in 1.9.5 and 1.9.6, so the October fix had gaps, and 1.9.6 added one more. Game sound: the device was only reopened when it said it was gone, so a stream that ended on any other error, or stopped asking for sound with no error, stayed silent until restart. Built-in voice (new in 1.9.6): it has its own stream and only came back on a device at the same sample rate, so a headset at 44,100 Hz beside speakers at 48,000 muted it. Fixed 2026-11-13 in Hearken (orinks-games/hearken PR 69, pinned here): both streams count their own callbacks and reopen the default device after a lost-device error, after another error followed by half a second of silence, or after 2 seconds of silence, waiting 4, 8, then 16 seconds between tries on a device that stays silent; the voice follows the new device's rate. Staged on Linux by killing and restarting the sound service: silent before, back within half a second after. Not yet run on Windows with a headset.
- [ ] (Found along the way) A Bluetooth check by ear on Windows, owed since the October fix for issue 483: with a headset connecting, disconnecting and walking out of range during a drive, game sound and the built-in voice both come back, and `game.log` shows the `audio:` and `Built-in voice:` lines for each change.
- [ ] (Found along the way) A game started with no sound device stays silent for the session, and the built-in voice with it, even after a device appears: the first open is the only one that is not retried.
- [x] Report a problem sends the game log ahead to orinks.net and opens the report form in the browser (owner, 2026-11-12: the in-game text box was "not great for entering text", and players asked to attach the log by hand rarely did). The row on the main menu posts `game.log` and `game.prev.log` to the site, which answers with a one-time page where the player writes what happened, adds an email address for a reply and unticks a log they would rather keep; the site emails the report. A run that never quit (a crash, a kill, a power cut) leaves a marker, and the next main menu asks once: Report it, Not now, or Stop asking after crashes (Settings, Problem reports has the switch). When orinks.net cannot be reached, or the browser will not open, the GitHub bug-report page opens as before with the line saying where the log is. Built on Hearken's problem-report crate; Wicket's gets the same through Hearken's own screens.
- [x] Debris is taken, not stopped for (owner, 2026-11-09, after automatic braking took the truck from 65 to a near stop on I-43 for a strip of tire tread with the left lane held: "should I or the assists even brake for them?"). The catalog now says how each thing in the lane is taken. Small debris (tire debris, loose debris) is a heads-up with the road cue tone, "Tire debris. Left lane open.", about 8 seconds out: full lane keeping moves over, nothing brakes, cruise stays on, and with no lane open the truck drives over it with a thump and, at 55 or more, a 1 in 4 seeded roll for 1 to 2 percent damage. Big debris (ladder, lumber, mattress, boxes, tarp, tumbleweeds) keeps the hazard call; with no lane open automatic braking eases to 30 and the thing is taken for free at 30 or under, or struck above it for damage growing to the catalog's figure at 65 (8 for the ladder and lumber, 4 for the soft things), with the truck still rolling and cruise still armed. Rockfall, a spun-out car, the stopped vehicle, closures, traffic and crash scenes are unchanged. "It is still in your lane. Nearly stop." is gone in every case. Every debris strike speaks its damage (issue 533 reported damage with no line saying why). The agent server's new `hazard` tool fires any catalog hazard by name on the live drive, so each class can be driven instead of waited for.
- [x] (Found along the way) A truck stopped at a facility gate could not dock with Facility stopping assistance off unless the parking brake was set (first player problem report, 2026-11-13, Fort Worth Cross-Dock: "I arrived at my destination, pressed enter but could not dock"). Enter did nothing there, though the manual says it accepts the arrival; the one line that names the parking brake was cut 4.5 seconds later by the "Still at" reminder; and a stopped truck heard nothing more. Fixed 2026-11-14: Enter or controller A accepts the arrival from a full stop at a delivery or pickup gate, a truck at rest with the brake off hears "Set the parking brake to dock" once per stop after 3 seconds of quiet (counted from the end of the stop line since the recorded drive of 2026-11-14, where a truck that stopped under that line heard the brake named twice back to back), the reminder waits its 10 seconds after the line that names the brake, and the speed limit key, the route key, the status screen and the pause menu's Trip status say what the gate is waiting for. The gate's stop is one state enum (`ff_core::sim::arrival_gate`), and the agent server's `status` reports it.
- [x] (Found along the way) Three things left from issue 520 (2026-11-14). The brake fade badge went to the player 26 ms after they took the wheel back on drums the co-driver had heated; it is now earned only when the drums cross into fade with the player driving. A driver who switched the engine brake off for a town could not tell when the zone ended; a zone the driver was told about now says "End of no engine brake zone." on the way out, and what the driver has heard about a zone is one state enum (`ff_core::sim::jake_zone`) that the agent server's `status` reports. Taking the wheel back before a 10-hour rest is in starts the rest over, as the rule says it must be unbroken; the Take the wheel back help now says so.
- [ ] (Found along the way) The dock at the end of an exit ramp, with Facility streets off, still opens on a full stop without going through the gate's state enum. Move it onto the enum so both arrivals share one rule.
- [x] (Found along the way) Doubled and late lines the iPhone walk heard (2026-11-21), none phone only. Fixed 2026-11-22: "Air ready." is no longer followed at once by its own reminder, the engine start no longer says the air-ready step the first-run line says next, a line about reaching a rest area or scale is dropped once its menu opens, leaving Settings says "Settings saved." before the menu row, Not now on the online offer adds no line, Report a problem says "orinks.net could not be reached" in place of the raw error, and the agent sandbox's report goes nowhere instead of out through a proxy. The first-run walkthrough is one state enum (`ff_core::first_run`). The facility gate heads-up heard twice was an engine start cutting it mid-sentence and the cut line handed back, as the event voice is meant to do; left to finish, it is said once. Exit, planned stop, scale-first, gate, fuel range and live road report calls, the Navigation destination line and the stop details no longer end in "ahead".
- [x] (Found along the way) An open scale was called three times in its first seconds: the stop callout ("I-84 Weigh Station in 4 miles. Open."), the scale notice with its earcon ("Open weigh station in 4.3 miles, ... All trucks must pull in.") and the exit signal ("Signal set for the I-84 Weigh Station exit, 4.3 miles."). Now the notice is the one call for an open scale (a planned scale keeps its callout, and a closed one keeps "Closed."), and a signal set within 15 seconds of a spoken notice says "Signal set for the scale exit." alone. On quiet and urgent only, where the notice is its earcon, the signal line stays whole.
- [x] (Found along the way) Speed limits flip-flopped where the map has no posting (owner's Kenosha to Traverse City drive, 2026-11-04: 60, 70, 55 on the Tri-State in Lake County inside two minutes). An untagged stretch longer than four miles fell back to the open-road number, and 263 of them sat between two lower postings. Fixed 2026-11-05: a gap takes at most the higher posting around it when both are 55 or more, or both are 45 or more and the gap is at most 10 miles. Calibrated on the October profile itself: on tagged road between two postings of 55 or more, the stretch between was posted higher than both for most of its length 0.1% of the time over 5 miles and 1.9% over 40; with a 45 or 50 at one end, 5.1% over 10 miles and 13.4% over 40. A gap leaving a town limit under 45 still reads the open-road number. The state truck caps (California 55, Oregon 55, Arizona 65 and the rest) now bind in gaps and on legs with no profile; they used to apply to postings only.
- [x] (Found along the way) Kenosha and Milwaukee to Chicago leave I-94 just past the state line and run about 25 miles down US-41 (Skokie Highway, with signals) to Lake Cook Road, while the game still calls the road I-94; checked against OpenStreetMap 2026-11-05. The 55, 45, 55 and 50 heard there are US-41's real limits. Re-route both legs onto the Tri-State and re-read their limits, then check which other legs leave their named interstate the same way (the limit-artifact screen's off-route verdicts are a start). Fixed 2026-11-05: both legs re-routed with `cargo tools reroute-leg` and rebuilt with `reroute-enrich` and the layer builders, from the OpenStreetMap planet of 2026-10-26; they now ride I-94 (the Tri-State, then the Edens and the Kennedy) into Chicago. The other legs that leave their named road are listed in the route audit of 2026-11-05.
- [ ] (Found along the way) Toll events on the Tri-State: Kenosha and Milwaukee to Chicago now ride the Illinois Tollway and carry no toll events. Curate the plazas and truck rates.
- [ ] (Found along the way) Dispatch detours around work zones, as a dispatcher would (owner, 2026-11-05). The router has no work-zone data and the game's zones are made during the drive, so this belongs at dispatch, against the game's own zone list. A player asked for the same thing on 2026-11-16, after a closed right lane cost them the only truck stop before their break ([November 16](#november-16-exits-inside-a-work-zone-release-gate)).
- [ ] (Found along the way) Road Ranger Chicago dropped off Kenosha and Milwaukee to Chicago: it is 3.9 miles off the new route into downtown, past the 3-mile rule. Those legs end with no fuel stop near Chicago; find one on the Edens or the Kennedy.
- [x] More traffic variety (owner, 2026-11-04: "we only have like three or four traffic items"): the freeway drew only car, box truck, semi and service vehicle, each with one loop. It now draws thirteen kinds (`FREEWAY_CLASSES`), adding SUV, pickup, minivan, sports car, motorcycle, RV, bus, tanker and car hauler, with the light, box truck and tractor-trailer shares unchanged, and the car, semi, pickup, SUV and motorcycle have two or three takes each, kept per vehicle. Thirteen new loops rendered with genny 0.2.0 (`sound-test/traffic_variety.json`). A tanker and a car hauler share the semi's governor and climb; the rest are ungoverned, as before. Waiting on the owner's listening pass.
- [ ] (Found along the way) An RV and a coach bus run at car speed and climb like one: neither has a governor band or climb numbers yet. Give them one with the realistic-traffic speed work.
- [ ] (Found along the way) Resuming cruise to a remembered 85 on a 12 percent downgrade with the automatic and a 21-ton load peaks 7 rpm past the over-rev line (2,317 against 2,310), and charges the over-rev wear. The resume test was written against a 15.6-ton load, and the new Chicago career's first load grew when the Chicago legs were re-routed (2026-11-09); the test now pins the old load. Check whether the automatic should upshift or the cruise should brake sooner with a heavy trailer.
- [x] (Found along the way) Gary and South Bend to Chicago left I-90 for Cline Avenue around the Chicago Skyway, and Philadelphia, Harrisburg and Baltimore to Pittsburgh left the Pennsylvania Turnpike for US-30 near Breezewood and Bedford: the old truck router avoided tolls (route audit of 2026-11-05). Re-routed 2026-11-05 onto the toll roads, every layer rebuilt from the planet file of 2026-11-03, and the toll booths re-placed: the Skyway's 5-axle toll is read from its operator's table, and Harrisburg's and Baltimore's Turnpike tolls are pro-rated by miles from Philadelphia's estimate.
- [ ] (Found along the way) Four legs store a straight line across a stretch of their road: Newark to Trenton (38 miles between miles 8 and 46, where the New Jersey Turnpike is; re-routed onto the Turnpike on `feat/career-2.0` 2026-11-22, the South Jersey roads), Portland to Salt Lake City (28 miles near mile 166), Knoxville to Atlanta (17 miles near mile 44) and Springfield to St. Louis (12 miles near mile 49; re-routed onto I-55 on `feat/career-2.0` 2026-11-22, the Great Lakes roads). Curves, limits and exits there are read off a line that is not the road. The truck router puts each back on its interstate (69 to 96% of the miles); re-route them the same way.
- [ ] (Found along the way) Five legs ride other roads for 5 to 16 miles beside their interstate: Charlotte to Knoxville (US-321 and US-221 Business near Hickory and Marion), Erie to Meadville (PA-98), Rapid City to Sioux Falls (SD-50), Paducah to Clarksville (US-60 and US-62) and Sacramento to Portland (OR-99). The truck router keeps 77 to 97% of each on the interstate. Erie to Meadville reads 0% on I-79 in the router's own report, which needs a look before re-routing it.
- [ ] (Found along the way) Six Florida legs named I-95 ride Florida's Turnpike for about 13 miles (West Palm Beach, Port St. Lucie, Coral Springs and Jacksonville to Miami and Palm Bay). The route is a reasonable truck choice; the label is what is wrong. Name the road the legs drive, or split the highway name where they change roads. On `feat/career-2.0` (2026-11-22, Florida and Georgia roads) Port Saint Lucie to Coral Springs and to Miami are renamed Florida's Turnpike, and West Palm Beach to Palm Bay is split at Port Saint Lucie with its southern piece on the Turnpike.
- [ ] (Found along the way) Florida and Georgia roads (2026-11-22): billboards for the new legs, four tolls still unpriced, and seventeen long legs with no stop a tractor-trailer can use. Detail under "Florida and Georgia roads".
- [ ] (Found along the way) Alabama, Mississippi and South Carolina roads (2026-11-23): billboards for the new legs, Grenada to Oxford off MS 7 for two posted bridges, and long legs with no stop a tractor-trailer can use. Detail under "Alabama, Mississippi and South Carolina roads".
- [x] (Found along the way, 2026-11-25) 60 US cities had no street chains in `data/facility_approaches.json`. Since 2026-12-09 `cargo tools facility-approaches` routes the United States too: it reads the Census 2023 urban areas, or each state's incorporated places where `street_limits.json` keys the town limit to city limits, and it ports the kept-chain matcher (`chain_match.py`), so a turn-level row from before the street detail keeps its streets. A `--city` list picks the cities a run owns, and the run stops if any other city's row changes. Alaska is done: 60 rows, 21 with a street chain, Juneau and Ketchikan among them (rows of every other city: 0 changed). The agent server's `start_at departure` needs a shipper whose chain has two or more pieces: on 2026-12-09 that held in Anchorage and Seward, and never in Juneau or Ketchikan, which have no road out.
- [x] (Found along the way, 2026-12-09; landed 2026-12-12, brief 13) The other 38 US cities of that list (Madawaska has no facilities), and the new Canadian and border towns had no street chains. `facility-endpoints --curated-by-name` ran for those towns alone and changed no other row. 120 sites were written on their own named object (seven by hand); the other 109 are stand-ins or trade matches and stay without a chain. 75 of the 120 now drive streets (Canada 10 of 22): 75 arrivals, 71 departures, 86 exit chains. The rest: 32 malls and travel centres outside the road-snap set, 8 under the approach floor, 4 disconnected, 1 past the local route distance.
- [ ] (Found along the way, 2026-12-09) `facility-endpoints` moves a hand-placed site onto the nearest object of its trade, which can be another business (Costco Anchorage onto Greatlands Food, Sourdough Express onto Sourdough Fuel). The `--curated-by-name` flag holds a curated site to an object with its own name or operator within a mile, else a labelled stand-in at its pin; Alaska used it. Re-run the 259 hand-placed Canadian sites with the flag in their own change and review what moves.
- [x] (Found along the way, 2026-12-09) Hearst and Kapuskasing each keep an older stand-in site ("Hearst Industrial Area", "Kapuskasing Mill Area") on the same pin as a real mill added that day. Kept on purpose, after a check on 2026-12-09: each stand-in is the town's only level 1 shipper of bulk, machinery and construction, and the mills (from level 2) ship only lumber and building materials. Remove a stand-in only once real sites cover those trades from level 1.
- [x] (Found along the way, 2026-12-09) Lumber and paper loads reach a board. A pick whose spread town has no receiver for the freight now goes to the next spread town that has one, for every carrier and every cargo. Before, the pick was dropped. At level 8, over 40 boards of 8 with every certificate, a driver on their own authority now gets these lumber and paper loads (before, then after): Kap Paper 3 then 9, GreenFirst Kapuskasing 2 then 6, Quesnel River Pulp 7 then 14, West Fraser Quesnel 9 then 19, Sierra Pacific Aberdeen 29 then 85, and Roseburg's Dillard sawmill 5 then 15. Once one town holds half a board, a pick bound there draws its cargo again from the same site, choosing freight another spread town takes. When no such freight exists, the pick stands. Fixed 2026-12-09.
- [x] (Found along the way, 2026-12-09) A Canadian driver on their own authority opened an empty board at Surrey on board seed 2. The docks' only freight that needs no certificate is containers, and none of the spread towns took containers. A board that draws nothing now draws once more. That second draw may go to the nearest town in reach that takes the freight. Every rule of the first draw still holds: certificates, authority, the border, the lane and the reach. A sweep of 200 seeds at each of the 141 Canadian home cities had 574 empty boards before the fix and none after. Fixed 2026-12-09.
- [ ] (Found along the way, 2026-12-09) At level 1, 84 pairs of city and carrier still send more than half of a board's loads to one town (59 before the fix above). Examples are Dickinson to Watertown and Stockton to Riverside. A rookie's reach holds about four towns, and often only one of them takes most freight. More receivers on the map would fix this; a change to the draw would not.
- [ ] (Found along the way, 2026-12-09) The eight sites added on 2026-12-09 in Kenora, Hearst, Kapuskasing and Thompson have no street chain. The population centre file for `--statcan` is no longer the blocker: the 2021 polygons were read from Agriculture and Agri-Food Canada's republication of the StatCan layer (`/mnt/project-files/map-roadmap/brief-9/statcan-population-centres-2021/`). A run with it routed none, because each site's endpoint is a representative fallback: the mapped buildings they cite carry no name, so the endpoint match does not take them. That is the curated-pin bullet below (the pin kept as its own endpoint).
- [x] (Found along the way, 2026-11-30) Canadian street chains landed (2.0): of the 1,240 Canadian facilities, 437 stand at a real mapped site, and 320 of those now have a turn-by-turn street chain from the city (103 of the 150 cities have at least one), plus 620 chains from the ramp terminals a delivery can arrive at. Each street's limit is labelled: 633 miles read from a posted sign, 341 from the province's unposted default (in town or out, judged by Statistics Canada's 2021 population centres), 34 assumed past the driveway. The other 803 facilities sit on the city's representative spot and keep the made-up approach by design. Since 2026-12-01 (the matcher words and the re-sweep below): 445 at a real mapped site and 4 more whose mapped site is refused, 327 with a chain, 105 cities with at least one, 791 on the representative spot.
- [ ] (Found along the way, 2026-11-30) 122 Canadian sites at a real mapped location have no chain (counts as of 2026-12-01): 72 because the roads at the site do not join the city's streets (a motorway, water or a closed road between, or the site was matched across town), 32 because the path is shorter than the playable floor, 7 over the search budget, 4 refused (the Abbotsford ramp and three Gatineau sites, in the re-sweep bullet below), 3 with a private yard road over a mile, 2 beyond 18 miles, 1 gated, 1 with no road near it. 45 cities have no chain at all. The disconnected ones are worth a look city by city.
- [x] (Found along the way, 2026-11-30; landed 2026-12-10, brief B) Street chains take the shortest path by miles, so a chain from a ramp can thread a run of residential streets where a truck would stay on the arterial (the Highway 410 exit 13 chain to the CN Brampton terminal named 24 streets; the Regina Loblaws chain left Garnet Street for a service road). The router never read `oneway`: 249 of 286 chains in a ten-city pilot drove a one-way street the wrong way. Chains now take the fastest path by travel time, with each corner costed from the truck's own corner model. They keep to one-way streets and refuse low and light-limit ways. They leave a street for a service way only at their ends, and they no longer double back. A median piece or a roundabout left on the same street folds into that street. Each site's departure is routed out of the site rather than reversed (54 of 61 reversed pilot chains drove a one-way street the wrong way). Chicago's river bridge gates no longer close Clark Street and Grand Avenue. Pilot: turns per mile 2.11 to 1.20, residential miles 113 to 60, drive minutes about even. Report: `facility-approaches/brief-b/` in the project files. Follow-up re-bake (2026-12-10): the router had priced some corners at nothing. These were a right taken on a slip lane, a turn onto the same street under a compass word, the turn into the yard road, and corners read along the OSM way instead of the path. It also timed untagged stretches at 25 mph where the game drives the street's own limit. Each chain is now routed twice: once pricing a corner at the turn, once after the cue's lookout. The bake keeps whichever the wheel-seconds estimate prices lower; a chain from the second search carries `corner_reading`. Against the first re-bake, the estimate falls 4.1 percent (1,528k to 1,466k wheel seconds over 9,575 chains). Turnarounds fall from 564 to 454. Returns with a called turn go from 434 to 438. All returns go from 777 to 853, mostly renames and frontage roads.
- [ ] (Found along the way, 2026-12-10) 71 of 281 pilot chains still go from a residential street back to a bigger road. OpenStreetMap's `highway=residential` is a road class, not a truck ban, and industrial streets often carry it, so the router does not weigh it (director ruling 2026-12-10); `hgv=no` is the reading it honours. The share of chain miles on residential ways is in the layer's coverage meta.
- [ ] (Found along the way, 2026-12-10) `hgv=designated` truck routes are not preferred: no source gives them a weight, and coverage differs from city to city (96 of 281 pilot chains use one). The share of chain miles on designated ways is in the layer's coverage meta.
- [ ] (Found along the way, 2026-12-10) A Canadian yard's 15 mph assumed limit is spoken "Yard limit 24." in km/h. No data change for now (director ruling 2026-12-10).
- [ ] (Found along the way, 2026-12-11) Newburgh's Amazon site is named a fulfillment center in the world file, but its endpoint sits on the building the map names "Amazon Delivery Station DYO1". The pin and the object agree; check which building the record means.
- [ ] (Found along the way, 2026-12-11) On a streets-on drive into St. Louis Dry Warehouse, the Coming up key says "Nothing notable in the next 15 miles" through the last 0.2 miles of streets, all the way to "Holding at the entrance". The facility entrance is never named. It happened on the tree before brief 14's change too. Transcript: `roadmap-2-0-finish/brief-14/drives/gate-merged-stl-streets.txt` in the project files.
- [ ] (Found along the way, 2026-12-10) Roundabouts on street chains have no call: the truck drives through one as a plain street, with no "At the roundabout, take the second exit." A roundabout left on the street it was entered from is folded into that street.
- [ ] (Found along the way, 2026-12-10) 88 facility street chains (85 US, 3 Canadian) still come from the older router, which ignored one-way streets: the 2026-12-10 re-bakes could not route them again. In the first re-bake, 31 of the 228 chains then kept could be reproduced on today's map, and 16 of those drove against a one-way street arriving, 18 leaving. Re-source their endpoints. The layer's meta counts them (`turn_level_kept_from_older_router_us` and `_ca`); a fresh row carries `street_choice`. Traces: /mnt/project-files/facility-approaches/brief-b/kept-rows/.
- [ ] (Found along the way, 2026-12-10) The wheel-seconds estimate prices a short jog off a street and back within a few seconds of staying on it, so the bake keeps some: Dothan, Baltimore and McAllen, and about 76 more returns without a called turn than the first re-bake. A candidate fix keeps the street when the jog's gain is inside the estimate's 9 percent error. No fix now.
- [ ] (Found along the way, 2026-12-11) 59 departure chains end in a turnaround, because a departure must end at the arrival's first node. Where that node is on one side of a divided street, the truck drives past and crosses the median to come back (Capital Region Intermodal in Harrisburg goes round by Herr Street). The game merges onto the highway there and drives no ramp, so the departure could end at the twin node on the other carriageway. No fix now.
- [ ] (Found along the way, 2026-12-11) One red light at the foot of an exit ramp is called twice: "Light red." with the ramp light's sound, then "Red light." two seconds later as the truck stops (Abbotsford to Chilliwack at pacing 20, facility streets playtest). No fix now.
- [ ] (Found along the way, 2026-12-11) Carlisle's exit 49 line says "exit 49 for Pennsylvania 641 toward High Street and High St": the exit's destination text names one street twice, once abbreviated. No fix now.
- [x] (Found along the way, 2026-12-10; landed 2026-12-11, brief C) The router times a whole street at one limit: the reading on half its miles or more, else the statutory or assumed fill. The stored segments keep each stretch's own limit. In the bake's price check, 2,035 of 9,207 whole chains differ from the estimate by 10 s or more only on that guess. Another 390 differ on corners or lengths. 779 of the 870 chains cut to 8 streets differ too, since the router priced the streets past the cut. The guess also sets which path the router picks. Six chains were traced on 2026-12-11 where the estimate calls the new path 10 s or more slower than the #1009 path, and five of them differ only here. At the Sioux Falls cross-dock, exit 4, the segment stores 15 mph for 3.05 miles of Phillips Avenue. The 15 is tagged on under a mile of it; the router times the street at 25. Since brief C a stored segment keeps a limit per signed stretch (`limit_changes`): a gap between two equal readings takes that reading, a gap between two different readings the lower, a gap at a street's end the reading beside it when it is no longer than that reading's own run and no longer than the calibrated carry for its class (1 mile for 20 mph and under, 2 miles above, measured on 3,240 streets tagged end to end), else the statutory or assumed fill, a stretch under 420 feet the lower limit beside it, and a reading on a junction piece that belongs to another street is left out. Phillips Avenue now reads 25, then 15, 20 and 25 as signed. The router times each way at its own reading, or at the fill where it has none; it does not fill a gap from the readings beside it, so its price stays an estimate there. The stored chains were re-annotated on their recorded paths, not routed again.
- [ ] (Found along the way, 2026-12-11) About 650 stored chains keep one limit per street, because today's router no longer reaches them on their recorded path (the street names or miles moved). They gain limit spans at the next full bake.
- [ ] (Found along the way, 2026-12-11) Some facility exit chains are never driven, because a trip's exit choice always takes a nearer exit. Allentown Grocery Distribution Center's I-78 exit 75 chain and Denver Grocery Distribution Center's I-70 exit 263 chain are two of them (each with 22 to 24 limit changes). Count them, then drop them or route a trip that uses them.
- [ ] (Found along the way, 2026-12-10) 467 US facilities lost their street chain in the 2026-12-10 re-bake: the map object their endpoint stands on is not a freight site, so they get the plain access-road leg until a real site is found. By reason: railway track 189, power grid 82, shops 54, no site tag 37, roads 36, public amenities 22, another trade 21, transit 11, other 15. List and examples: /mnt/project-files/facility-approaches/brief-b/dropped-by-screen.md.
- [ ] (Found along the way, 2026-12-10) A facility's street route can start at an exit farther from it than another exit of the same road. Carlisle Cross-Dock is 8.2 street miles from I-81 exit 49 (4.9 miles in a straight line), while exit 57 is 2.4 miles away. 410 sites (553 chains) have a chain over 5 miles where another exit of the same leg stands nearer in a straight line; at 334 of them it is a mile or more nearer. Counted from the 2026-12-10 bake by `facility-approaches/tools/exitchoice.py` in the project files.
- [ ] (Found along the way, 2026-12-12) The game takes the destination exit nearest the city end of the last leg, whatever its street chain costs. So brief 13 left 336 baked exit chains out of the file (332 unnumbered, 4 numbered), because a trip would take them and be slower than today: 331 by the estimate and 5 at Trenton by the wheel. They wait for the nearer-exit rule above. List: `roadmap-2-0-finish/brief-13/left-out-slower.tsv` in the project files.
- [x] (Found along the way, 2026-12-10; landed 2026-12-10) A pickup in another town drove a two-mile synthetic "service road" on the end of its route, with Facility streets off and at every shipper without a street chain. Its 30 and 15 sat at the end of the interstate, so cruise braked for them miles out (owner's drive, Buffalo to the Sheridan Company Yard on I-90). Such a pickup now takes the town's exit like a delivery, and the ramp ends at the gate. How a drive arrives is one value fixed at its start (`ff_core::sim::facility_arrival::ArrivalWay`). A pickup in the town the truck is already in still drives the access road.
- [x] (Found along the way, 2026-12-10; landed 2026-12-10) Coming off the Coquihalla's 7.3 percent pitch onto 5 percent with 30 tonnes and cruise set, descent control raised its number from 32 to 72 km/h but kept the engine brake at full stage in the low gear it had held. Each downshift made the engine brake bite harder, and the truck stopped in first gear with cruise still set and no line. The engine brake now steps down while the held gear tops out short of the number, the gear hold lets the box take a taller gear, and full stage is set only near or over the number.
- [x] (Found along the way, 2026-12-10; landed 2026-12-10) Strong descent control capped every grade of 2.5 percent or more at 55 mph, whatever the truck weighed. On the same drive an empty pickup braked from 62 to 55 on each 4 to 5 percent dip of I-90, and the cruise readout named no reason. Strong now holds the hill's safe descent speed for the truck's weight and brakes (the same number Standard holds) and brakes sooner to keep it.
- [x] (Found along the way, 2026-12-01, driven by Daniel) "Through the intersection. Stop at the entrance." is spoken at the end of the exit ramp on some deliveries with a street chain still ahead: 6 kilometres of streets to the Gatineau Manufacturing Plant, 4 miles to the Niagara Frontier Food Terminal in Buffalo. The entrance is not next, so the line is untrue there. Regina's ramp said "Slowing for the ramp." in the same place and the Gatineau Company Yard run said neither, so what picks the line has not been found. Game code, not data; owner may promote. Fixed 2026-12-10 (brief A): the line is chosen by whether the delivery's streets follow the ramp, and with streets ahead the light, sign and yield lines end at what happened ("Through the intersection."). Lines with no streets ahead are unchanged.
- [ ] (Found along the way, 2026-12-01, driven by Daniel) The chain to the Gatineau Company Yard (Kruger Products) names Boulevard Fournier and Boulevard Maisonneuve twice each, so the driver hears three "Continue onto" lines in about a kilometre. The chain has Fournier 1.29 miles, Maisonneuve 0.05, Fournier 0.19, Maisonneuve 0.51; whether the road really changes name back and forth or the path hops between two carriageways has not been checked against the map.
- [x] (Found along the way, 2026-11-30) On a long street chain the truck spends most of the chain at corner speed. Found when the exit assist matrix's pick moved to Abbotsford (6 km, eleven turns from the ramp): 15 of its 72 cases crawled under 5 mph for 10 to 17 minutes, 7 presets on the plain chain and all 8 with street lights and signs on, where the truck also stops about 400 metres short of a stop sign and inches up 20 metres at a time. A United States chain of the same shape (Bentonville Food Processing Plant from Fayetteville) fails the same 15 the same way, so it is the long chain, not the Canadian data. A person's drive of the Abbotsford chain on All assists at the relaxed pace (2026-11-30) held about 10 km/h through every short block, with cruise set to 60 on a 48 street, and built to the limit only on the one 1.6 km block. Unconfirmed reading: the speed keeper's corner window is sized in real seconds, so at the relaxed pace it covers a whole short block. The matrix is pinned to the Albert Lea chain it always drove until this is fixed; owner may promote. Mostly fixed 2026-12-10 (facility streets playtest, brief A): the keeper held each corner's number 0.15 mile past it (now until the trailer clears, 73.5 feet), and stepped down to the number as the corner's window opened, then crawled the rest at 9 mph for 10 to 16 real seconds (now it sheds along a profile that meets the number two seconds before the corner; 3 to 7 real seconds at the number in the Albert Lea bench at pacing 1, 10 and 20). What is left is below.
- [x] (Found along the way, 2026-12-10) A short block between two corners is still driven at corner speed. Where the block is too short to build to the street's limit and shed again, the keeper holds the corner's number from one corner to the next: Albert Lea's 0.24 mile block takes 103 real seconds at pacing 1 and 25 at pacing 20. Building part way would cut it, but that hold is what stopped the build-and-brake see-saw (Abilene, 2026-09-23), so it waited for a decision. Ruled 2026-12-10 (playtest director): leave it flat, since at relaxed and standard pacing a build and shed costs more real seconds than the flat hold. The street lights and signs case (stopping 400 metres short of a stop sign) was not looked at.
- [ ] (Found along the way, 2026-12-10) The agent server's ears log a line the speech pacer handed back twice, so a transcript shows doubled lines the player hears once. Mark the hand-back in the ears so a drive transcript reads the way the player heard it.
- [ ] (Found along the way, 2026-11-30) A posted Canadian limit is stored rounded to 5 mph (50 km/h reads 30) while the unposted default keeps the exact figure (50 km/h is 31.07), so the same sign value is two numbers in one chain. Check what the driver hears in km/h on each.
- [ ] (Found along the way, 2026-11-29) The 259 hand-placed Canadian sites (the curated facilities in `cities.json`, against 258 facilities the road snap reached) should be their own endpoint: a curated pin that is already a checked location should be kept as the endpoint instead of being re-matched to the map. Owner decision pending.
- [x] (Found along the way, 2026-11-29; landed 2026-12-01) French and Canadian words are in the site matcher: transport, entrepôt, usine, fonderie, aluminerie, aciers, aliments, béton, asphalte, meunerie, produits forestiers, papiers, parc industriel, Canada Post, Canpar, Canadian Tire, Sobeys and Loblaw, each taken from a real object the run had left unmatched (`--unmatched-report`) and each with a test naming one. The province's road depots, city bus garages and water works called "usine" are vetoed. 252 more objects now state a trade, and 12 facilities moved to a real site, 10 of them with a street chain (the Horne smelter in Rouyn-Noranda, Alcoa Baie-Comeau, Resolute Gatineau, Loblaws Regina among them): Quebec has 48 of 110 at a real site (44 percent, after the three Gatineau refusals below), Ontario 156 of 386. Before this, Quebec had 43 of 110 (39 percent) and Ontario 155 of 386 (40 percent). "Metro" is not vetoed in general: Metro Distribution Centre and Metro Frozen Distribution Centre match as Toronto and Mississauga company yards and cross-docks. The passenger-rail veto blocks it only for the intermodal and rail-yard types. The veto did not know VIA Rail, so "Toronto Intermodal Ramp" matched "VIA Toronto Maintenance Centre", a passenger train shop. Fixed on 2026-11-29: VIA Rail is now vetoed, and that ramp matches CPKC Lambton Yard (3.9 miles out, so it keeps the made-up approach). No other Canadian row changed.
- [x] (Found along the way, 2026-11-29; landed 2026-12-01) The facility endpoint re-sweep is ported: `cargo tools facility-endpoints` re-judges the rows already kept (a passing row stays and its object is reserved, a failing one is replaced or labelled refused, a fallback takes a candidate, an estimated row is never touched), and `--rebuild` assigns afresh. Its first Canadian run kept 434 rows, filled 12, and caught wrong ones: the Ottawa intermodal ramp stood on Belfast Yard, the OC Transpo light-rail shop, and now stands on CN Walkley Yard; the Abbotsford ramp stood on the West Coast Express commuter layover yard, has no freight yard within reach, and is labelled refused, so it keeps the made-up approach.
- [x] (Found along the way, 2026-12-01, driven by Daniel) A facility no longer stands on another city's site across a provincial or state line. A load for the Gatineau intermodal ramp crossed into Quebec, left the highway in Gatineau, was sent over nine kilometres of downtown Ottawa streets and was told it had arrived in Gatineau, at CN Walkley Yard in Ottawa. The endpoint run now refuses a site that is across the line from its city AND nearer a map city on the far side (both, because the line runs through Lloydminster and Sarnia's plants are nearer Port Huron's centre), and the approach merge drops a chain whose endpoint is refused instead of keeping it. Five Gatineau rows stood on Ottawa sites and one Ottawa row on a Gatineau site: the Gatineau company yard and plant moved to Gatineau sites (Kruger Products, La Soyarie), the Ottawa warehouse to Canada Post's Ottawa centre (its roads do not join the city's streets, so it has no chain and its old chain over Gatineau streets is dropped), and the Gatineau ramp, cross-dock and steel works are refused and keep the made-up approach. Measured over the US rows with the nearer-city half alone, three would be candidates (two piers at Sault Ste. Marie, Michigan, and Wilmington's Amazon PHL1 in New Jersey); the rule applies to them when the US endpoint run is ported.
- [ ] (Found along the way, 2026-12-01) The site matcher is no longer what keeps the other 791 Canadian facilities off a real site: of the warehouse-named objects still unmatched in a city with a warehouse fallback, about 25 fail on their map tags (`building=commercial`, `office=company`, `building=yes`), and the rest of the cities have no named freight site of the right type within 6.4 miles. Closing that gap means the hand-placed sites (the bullet above) or mapping, not more words.
- [x] (Found along the way, 2026-11-29; landed 2026-12-09) A Canadian street says its route number the way the province signs it, by the exit lines' table: "Boulevard Pierre-Ouellet (Route 138)" in Quebec, "1st Avenue Southeast (Highway 2)" in Saskatchewan, and Route in Newfoundland and Labrador. A number the table cannot name is dropped from a named street ("Stevenson Road South"), since most are county and regional roads; a number the street's name already says is said once ("Highway 2"). The labels are named at load and the stored data stays as read. Of 1,028 bare numbers, 12 Ontario labels that are only a number (37, 2, 58, 101) stay as read.
- [x] (Found along the way, 2026-12-09; landed 2026-12-09) Route numbers with letters are said as words on streets, exits and highway names, in both countries: "Roy Avenue (Route 144)", "Main Street (Oregon 99)", "State Route 17", "County Road 12", "M-85", "Highway 401". A state's code is named only in that state or next door; US, I, FM, RM and Quebec's A stay as signed, and Bus, Alt, Byp, Trk and Conn are spelled out. Halifax refs such as "Bell Road (102 IN)" are still left as read.
- [ ] (Found along the way, 2026-12-09) 350 route refs with codes the word table does not cover are still read as letters: HR (99, mostly Texas), S (54, South Carolina), CH (63, mostly Minnesota), L, N, E, BW, C, MC, CC, FR, R and a few one-offs, plus two "PA" refs on Texas roads. Each needs its state's own word before it is named.
- [ ] (Found along the way, 2026-11-25) Elmira to Ithaca on NY 13 goes through the real roundabout at Newfield (OpenStreetMap way 909624721), about mile 23 of 31, and the GPS calls it as a bend: "Sharp left, too fast. Slow to 28 miles per hour." It has no roundabout call of its own.
- [ ] (Found along the way) A whole-map run of the new layer builders (2026-11-05, dry run) would change most legs: lane counts and landmarks mostly by their source notes, and villages by about 160 places. Decide whether to apply those. Low clearances and weight limits were written on 2026-12-09 from the planet of 2026-11-30, after a check of each reading against the National Bridge Inventory and the National Tunnel Inventory: 1,022 confirmed, 318 rejected and pinned in `data/world_source/corrections/restrictions.jsonl`, and 350 kept as unconfirmed readings (210 railroad bridges, 30 road weight classes, 110 in Canada). Still open: no clearance list was read for Canada (Alberta, Saskatchewan and Manitoba publish one; Quebec's structure data may hold one), nor any state's railroad underpass or road weight class list. The game does not speak these records.
- [ ] (Found along the way, 2026-12-09) Routes that pass under a bridge lower than a truck: 23 legs drove under a structure lower than 13 ft 6 in, most of them a railroad underpass on a city street in the first or last mile. Seven are re-routed (2026-12-09): the four Indianapolis legs through the South Meridian Street tunnel (National Tunnel Inventory), Spokane to Coeur d'Alene under the Stevens Street viaduct (the city's clearance list) and both Texarkana legs under US 67 on West 7th Street (TxDMV's Atlanta District list). Two were on a road the truck crosses over and are rejected in the ledger. The other 14 lines found no state or city clearance list: Albany (Georgia), Davenport, Indianapolis East Washington Street, Wichita, Springfield (Massachusetts), Miles City, Zanesville, Oklahoma City and Huntington. Confirm each, then re-route it; `data_low_clearance_reroutes.txt` lists them and the whole-map test keeps the list from growing.
- [ ] (Found along the way, 2026-12-09) `osm-restrictions` can give a leg the clearance of the road beneath a bridge the leg rides over: Portland to Montpelier on I-93 over US 302 at Littleton, and Bridgeport to Hartford on CT 8 over Derby Street in Seymour, both now rejected by hand. The reader should skip a tagged way when the route follows a different way at that point (another layer, or a bridge).
- [x] (Found along the way, 2026-12-09) Legs that left the road they are named for are re-routed: 27 legs with a detour of 5 miles or more (the three Pittsburgh Turnpike legs are pinned off US 30 at Breezewood; Cleveland to Chicago is named "I-80 / I-90" and pays the Skyway; New York to Boston keeps its road through Hartford and is named "I-95 / I-84 / I-90", because a shore line was 10 miles longer than the New York, Bridgeport, Hartford, Boston legs and no load would drive it; Coral Springs to Palm Bay keeps Florida's Turnpike for the same reason and is named "Florida's Turnpike / I-95"; Erie to Meadville, Charlotte to Knoxville, Sacramento to Portland, Jacksonville to Miami and the others in the brief 3 report), and 42 legs that rode an optional tolled or carpool roadway for a mile or more now take the general lanes (Washington to Richmond off the I-95 Express Lanes, the Dallas and Fort Worth TEXpress legs, the Colorado I-25 Express Lanes, the Katy Managed Lanes and the others). Every layer on those legs was rebuilt from the planet file of 2026-11-30. `cargo tools audit-routes --check` holds the line: a new detour or a new stretch on a managed roadway fails it.
- [ ] (Found along the way, 2026-12-09) Stretches under a mile on an express or carpool roadway, mostly where a leg enters or leaves one beside the general lanes, are held in the audit baseline (`crates/ff-tools/data/audit_routes_baseline.txt`) and may only shrink. The stored route line is thinned to 30 m on straights, so the audit can also see express lanes 10 to 25 m from the general lanes where the truck is on the general lanes; check a flagged stretch against the router's full line before re-routing it.
- [ ] (Found along the way, 2026-12-09) Route names that do not match the road: 41 legs named for a US or state route ride a parallel Interstate or toll road for 5 miles or more (Casper to Lusk on I-25, Wilmington to Salisbury on DE 1), and 590 runs at a leg's end leave its named Interstate for the city. Decide whether the name should follow the road; speaking the road under the truck from the audit's per-leg runs would settle all of them.
- [ ] (Found along the way, 2026-12-09) Toll roads with no toll on the leg: the router says these legs use a toll road, and the leg charges nothing. Austin to Houston (290 Toll, Manor Expressway), Kansas City to Denver (the Kansas Turnpike), Manchester to Hartford, Worcester to Hartford, Washington to Philadelphia, Orlando to Tampa and Coral Springs to Palm Bay (the Sawgrass Expressway and Florida's Turnpike). Read each operator's 5-axle rate and place the booths.
- [ ] (Found along the way, 2026-12-09) Springfield to Hartford rides US 5 for 3.8 miles near Springfield (miles 4.1 to 8.0) after its re-route off the Hartford carpool lanes; every pin on I-91 there leaves the router with no path. Grenada to Oxford (MS 32 for 15 miles) and Mount Sterling to Hazard (KY 11 and 15 beside the Mountain Parkway) were tried and put back: the router would not hold MS 7 or the Parkway.
- [x] (Found along the way, 2026-12-09) Run `cargo tools audit-routes --check` in the monthly map refresh: a re-tagged road can move a leg's road off its name without any layer changing. `osm-refresh` runs it after the layers since 2026-12-23.
- [ ] (Found along the way, 2026-11-23) Cape Charles to Norfolk lacks bridge water sound across most of the Chesapeake crossing: the reverse leg has only a short Chesapeake Bay Bridge-Tunnel span, while the remaining catalogued spans are forward-only. Verify reverse spans from a current source before adding positions; do not copy forward offsets.
- [ ] (Found along the way) The terrain class reads at most 800 HPMS sections per leg, so a long leg is judged on whichever 800 the server returns first: Harrisburg to Pittsburgh across the Alleghenies reads level. Count every section in the leg's own corridor instead.
- [x] (Found along the way) What the road is made of, and where it leaves the ground, is on the map (2026-11-20; the owner asked whether pavement data could make the planned road seams accurate). `cargo tools hpms-pavement` reads FHWA HPMS surface type and bridges, tunnels and causeways along every leg's archived road, each way; the road seams and bridge joints use it. Coverage and method: [November 20](#november-20-pavement-and-structures-from-hpms-found-along-the-way).
- [x] (Found along the way) The road seams follow the pavement layer (2026-11-20): seams on jointed concrete by faulting class, softer ones on asphalt over jointed concrete, bridge joints at the ends of bridges and causeways of 0.05 mile and more, and the made-up stretches only where a leg has no reading. Detail: [November 20](#november-20-seams-and-joints-from-the-pavement-layer-found-along-the-way).
- [x] (Found along the way) Chains broke on dry road under a chain law (player report, 2026-11-21: told to chain up under a cloudy sky, then the chains snapped and damaged the truck). A live Weather Service alert alone posted the law, a Winter Storm Watch included; putting chains on billed its 30 to 48 minutes to the simulated sky's change timer, which ended the snow during 18 to 38 percent of chain-ups (500 seeds each); and nothing said the law had lifted or the road was bare. Fixed 2026-11-21: a chain law follows the road. Detail: [November 21](#november-21-a-chain-law-follows-the-road-found-along-the-way).
- [ ] (Found along the way) Tunnels do not quiet the birds and insects. At standard pacing a one-mile tunnel passes in under three seconds, shorter than the outside bed's three-second fade, so the bed would only dip. It needs a faster fade for tunnels, or a muffle like the closed window's.
- [ ] (Found along the way) The Allegheny Mountain Tunnel on the Pennsylvania Turnpike has no structure row in HPMS 2020 (Blue Mountain, Kittatinny and Tuscarora do), so the pavement layer has no tunnel there.
- [ ] (Found along the way) HPMS reports bridge-sized culverts as bridges, so the pavement layer's bridges include some culverts. The National Bridge Inventory could tell them apart.
- [x] (Found along the way) Bridge decks and concrete build years are on the map (2026-11-22, for the tire whine on grooved concrete and the hum of steel grate decks the owner asked for). `cargo tools nbi-decks` reads each bridge's deck from the National Bridge Inventory; `hpms-pavement` reads build and improvement years onto concrete runs; ff-core answers whether a mile is open grating or grooved across the lane. Coverage and method: [November 22](#november-22-bridge-decks-and-concrete-build-years-found-along-the-way).
- [ ] (Found along the way) Texas bridges on Austin to San Antonio sit 0.1 to 0.35 mi early in the pavement layer against the National Bridge Inventory, so their joints play early. See [November 22](#november-22-bridge-decks-and-concrete-build-years-found-along-the-way).
- [ ] (Found along the way) A long structure that the National Bridge Inventory splits into several records (the Atchafalaya Basin Bridge, the Hood Canal Bridge) gets no deck, since no single record fits its length. Reading it piece by piece was looked at and left (2026-11-22): the Hood Canal Bridge's four records (1.486 mi together against the structure's 1.455) do fit as a sum, but their points do not mark a consistent end (the west half and a draw span section share the west end), so where each piece sits would be a guess; and on I-10 over Bayou Grosse Tete each piece has a twin for the other carriageway that no field tells apart. Reopen it if a source gives each record's extent.
- [ ] (Found along the way) A state survey of groove practice (NCHRP Report 634) would replace the national tining years; it was unreachable from the cloud on 2026-11-22. Canada has no National Bridge Inventory, so Canadian bridges have no deck.
- [x] (Found along the way) Harrisburg to Pittsburgh still leaves the Turnpike for US-30 between about miles 87 and 100, near Bedford, after the re-route of 2026-11-05. Fixed 2026-12-09: the 2026-11-05 re-route stored no pins, so the router took US 30 again; all three Pittsburgh Turnpike legs now carry a pin on the Turnpike. HPMS has no surface for that stretch of US-30.
- [ ] (Found along the way) California 99 near Bakersfield (miles 25 to 28 of Bakersfield to Los Angeles) has HPMS sections with no surface type, so the pavement layer is silent there.
- [x] (Found along the way) Towns that no longer exist (owner, 2026-11-09: "Knife River, Montana"). The town checkpoints were named from the USGS place list, which keeps retired census names at the spot of the town that replaced them: Knife River was the 2010 census name for Savage, and the drive said both at mile 65.6 of Williston to Glendive. Fixed 2026-11-09: all 3,002 town checkpoints were checked against the 2024 Census place list and the USGS list, and the 12,017 village nodes against current OpenStreetMap. Knife River and Ore'q (a former Yurok village at Orick) are gone, West Side Highway (a road) is Lexington, Washington, Picnic Point-North Lynnwood (split for 2020) is North Lynnwood, Lysander New Community (deleted from OpenStreetMap) is gone, and three doubled Lacy Lakeview calls and four doubled Tri City calls are one each. `osm-villages` now refuses nodes tagged abandoned, disused, a ghost town or population 0, and treats a hyphen as a space when it checks a name is already spoken.
- [ ] (Found along the way) Village landmarks still name places that are not towns: about 150 civil townships ("Brownstown Charter Township", "Pennsauken Township"), golf and retirement communities ("Herons Glen Golf and Country Club", "Shell Point Retirement Community") and planned-community neighbourhoods in The Woodlands. Decide whether a township is spoken, and drop the clubs.
- [ ] (Found along the way) Landmarks name some protected areas a driver would not recognise as a place ("Grand Calumet River Area of Concern", "Business and Government Historic District"). OpenStreetMap's protect_class separates nature areas (1 to 6) from cultural and resource ones; filter on it.
- [x] The event voice reports when it stops (owner, 2026-11-03): NVDA 2026.3 added `nvdaController_isSpeaking`, which Prism 0.18.3 already wraps; SAPI and OneCore answer too. Hearken's speech worker asks it, at most every 100 ms and only while a line could still be playing, and the pacer ends its length-based estimate when the voice reports silence, or holds it open while the voice is still talking. Game sounds stepping back for speech, the controller Back button's "anything speaking" check and the staleness budget all follow. Road lines also wait for it (owner, same day): while the voice reports it is talking, a queued road line is held by the game instead of stacked in the screen reader's queue; when it reports quiet, the most urgent held line still true is spoken, and chatter held past its 3-second budget, or a route line past 8 seconds, is dropped to message review (the owner's PC drive heard a work-zone easing line spoken 12 seconds late after a hazard brake, right before the game said it again). Interrupting lines and receipt-tracked lines never wait, and a queued critical line is never dropped: it goes after 6 seconds even if the voice never falls quiet. The exit countdown is kept the same way (owner's drive into Traverse City, 2026-11-04: the 2-mile and 1-mile calls, exit speed included, were dropped after 8 seconds), and a newer countdown call replaces one still waiting, carrying the exit speed forward. With both voices on the screen reader, the game asks the main voice, keeps asking once it has answered, and counts an info readout (Clock, Route) as speech: a road line raised during a readout waits for it, and the readout's time does not count against the line's budget. Older NVDA and JAWS keep the estimate and get every line at once. Waiting on a listening pass with a fast and a slow NVDA rate.
- [x] Shorter record windows (owner, 2026-11-04): a citation counts for 30 game days, a serious violation or crash for 90, in reputation, the carrier's review, the insurance surcharge and the scale's screening; the CDL suspension ladder looks back 180. A game day is about one delivery, so the old year was several hundred loads for one ticket.
- [x] Barrel strikes from before full lane keeping left closed lanes are forgiven once (owner, 2026-11-04): a player was cited when the assist held the truck in a coned-off lane. On the first load of a save written before the repair, each barrel strike the record still explains comes off (its citation, serious violation and entry), its fine is refunded, and a suspension it started is lifted. Saves carry no build stamp, so a strike the driver steered into is forgiven too. A strike older than the 60 kept entries cannot be found and stays.
- [x] Alt+5 names the county (owner, 2026-11-05): a fifth one-fact location key after state, road, town and direction. The counties come from the Census Bureau's TIGER/Line 2021 county lines (the last vintage with Connecticut's counties rather than its planning regions) sampled every tenth of a mile along each leg's archived road, by `cargo tools census-counties`; every leg has them. On city streets the key names the county most of the city's legs start in.
- [x] Live road reports are local (owner, 2026-11-05): a drive past Gary heard thirteen reports in ninety seconds, nearly all for ramps on other roads, because the game read every incident within 50 miles. A report is now spoken only when it is on the truck's road (the feed's road name must match the leg's highway, or a report with no road name must sit within a quarter mile of the road line), not signed for the other direction (Indiana's titles now give theirs), and within 10 miles ahead, nearest first, with its distance. A CARS title drops its road and mile-point range on the truck's own road. Replayed against Indiana's live feed for Chicago to Cleveland on 2026-11-05: three of the dozen reports along I-80 and I-94 near Gary were spoken.
- [x] Tester snapshots build on each push to dev (owner, 2026-11-09, after the scheduled start kept landing seven hours late and the way msfs-blind-assist rebuilds its preview on every merge). A merge with a changelog entry publishes the day's snapshot about an hour and a quarter later; a second merge the same day replaces it, and the schedule stays as a once-a-night fallback that skips when the newest snapshot is already dev's head. The failed-run retry now rebuilds from dev's copy of the workflow.
- [x] Snapshot notes are the change list alone (owner, 2026-11-09): the Summary of each entry's lead sentence, added 2026-10-25, read every change twice once a busy day put twelve entries in one snapshot. Stable releases keep their hand-written Highlights.
- [x] The snapshot retry is a job inside the build run (owner, 2026-11-12: "why is the retry nightly run skipping every hour?"). As its own workflow it started after every completed build, so each push build left a skipped Retry row, and a burst of nine merges on the night of 2026-11-11 left nine retries sleeping 45 minutes for builds a newer push had already cancelled. Now it exists only when a job in the run failed or timed out; the separate workflow is deleted. Removed 2026-11-27 with the six-job builds: a failed build is rebuilt by the nightly fallback or by hand.
- [x] The builds workflow is six jobs (owner, 2026-11-27: "why does the Freight Fate builds workflow have so many jobs?"): Prepare, one Build per platform, Release, down from 26. The tests left the release path for a nightly and on-request Tests workflow that nothing waits on; the seven-distribution boot checks run inside each Linux build; each build compiles ff-core once; the alpha branch keeps build caches.
- [ ] (Found along the way) `main` needs the six-job `build-career-1.9.yml` and the new `tests.yml`: until it has them, the scheduled fallback fails its stale-copy check, and the Tests workflow can be neither scheduled nor run by hand (GitHub lists a workflow only once the default branch has it).
- [x] (Found along the way) The scheduled snapshot of 2026-11-09 failed on a dispatch test ("one of the small towns relays a load off an empty board"); the retry an hour later passed on the same commit. Pinned 2026-11-14: a new career's freight market is seeded at random, and about one seed in two thousand (3 of 6,000 scanned) leaves none of the five towns a relay that fits a rookie's deadhead rule. The tests now run on a fixed market from Sherman.
- [ ] (Found along the way) Live road reports for the whole route in route planning, so a closure 80 miles out can be weighed before the load is taken.
- [ ] (Found along the way) Live road reports place a report on the leg's route points, about 25 miles apart, so a named report can be matched up to 2 miles off the line and its distance is off by about as much. Loading the fine road line (`world_data/us/geometry`, about 200 points a leg, today read only by the map tools) would tighten both, and let a report that names no road be matched.
- [x] (Found along the way) After a hazard stop in a work-zone approach, cruise coming back said "Construction zone ahead, cruise easing to 55" and "to 45" a second time for the same zone (owner's NVDA drives, 2026-11-03, I-84 and WI-29), about 9 to 12 seconds after "Cruise resuming", once cruise's target climbed back past the zone's numbers. Fixed 2026-11-04: the zone cruise is slowing for, and what it said about it, outlast a stopped cruise session, and the resume line counts as saying the cap. The agent drive on WI-29 found the same repeat after braking cruise off and setting it again at a crawl; that is fixed too. A zone is news again once the truck is past it.
- [x] (Found along the way) A road line cut by an info key is requeued, but a Brake line arriving next dropped it as "mostly heard" though only its first 1.3 seconds were spoken ("Construction, 6 miles. Merge right", owner's NVDA drives, 2026-11-03). Fixed 2026-11-04 for voices that report when they stop: the cut line is held until the readout ends instead of queued behind it, so a Brake line no longer purges it, and it plays once the voice is quiet. Waiting on a listening pass with NVDA 2026.3.
- [x] (Found along the way) Rest areas listed once per carriageway were offered to drivers on both sides (owner's drive, 2026-11-04, I-43 north from Sheboygan: "Rest Area #52 in 5 miles", then "Rest Area #51 in 4 miles", the southbound one). The truck-parking inventory names each one's bound; the import stored them as serving both directions. Fixed 2026-11-04 at load: a rest area whose record names its bound serves the direction the leg runs on that bound, read from the route line near the stop and over the whole leg. 88 of the 92 such records now serve one side.
- [ ] (Found along the way) Four rest areas named for one bound still serve both directions because the route line near them and the leg disagree: Big Cypress on I-75, Thompson Hill and Culkin on I-35 out of Duluth, and Nash County on I-95. A denser route line, or the inventory's own coordinates, would settle them.
- [ ] (Found along the way) With a voice that cannot report (NVDA before 2026.3, JAWS), a road line cut by a readout still queues behind it, and the pacer counts the readout's time as the line playing, so a Brake line soon after can still drop it as mostly heard. The fix needs the readout's length in Hearken's pacer.
- [x] (Found along the way) The cruise dial speaks every step while held ("cruise target 57, 58, 59, 60") several times a second (owner's NVDA drive, 2026-11-03). Won't do (owner, 2026-11-14): each press answering as it lands, cutting the last, is how the dial should sound.

- [x] YouTube links in personal playlists (owner, 2026-10-30): a playlist entry that is a YouTube page, livestream or video, plays through a yt-dlp the player installs (Playlists folder first, then the PATH; Homebrew's folders on a Mac). Not shipped with the game: size, upkeep and YouTube's terms. The shared station list and the site's suggestion form still take only real streams. Each fresh tune asks yt-dlp for the address, kept until ten minutes before its own expiry. A playlist that will not play because yt-dlp is missing says so.

- [x] Optional menu accelerator keys (owner, 2026-10-24): Gameplay, Controls offers immediate activation for unique initials; duplicate initials retain selection-only cycling. Off by default.

- [x] Translations (owner, 2026-10-11): every spoken line is translated
      where it leaves for the speech channels, from gettext PO files in
      `lang/` matched as templates, so the code stays English. Settings,
      Speech, Language picks the language (Automatic follows the system on
      a fresh install; an existing settings file keeps English). Turkish
      joined the nine on 2026-10-22 (issue 397). Vietnamese localization is
      in progress as a draft PR (163 of 9,242 entries translated as of
      2026-10-24). Radio and recordings stay English. `lang/README.md` is the translator's guide;
      corrections come as pull requests or the Translation correction issue
      form. Languages land one pull request each. A language added as a
      `.po` file alone, built in or dropped into `saves/lang/`, is offered
      by its `X-Language-Autonym` header with no code change; it gets two
      plural forms and English number separators until a maintainer adds
      its rules to `l10n::plural`. The translator's kit (`lang/`: template,
      language files, glossaries, guide) is its own release asset,
      `FreightFate-<tag>-translation-kit.zip` (2026-10-17; it had been a
      `translations` folder in every archive). Only a catalog that translates
      something is compiled into the game, so the empty language files cost
      the executable nothing until a translator fills one.
- [x] Team driving (owner design, 2026-10-17): on a delivery whose rest
      would need a ten-hour break, the pause menu hands the wheel to a
      co-driver from the Great Lakes training class, to ride along or sleep
      through their shift. The co-driver drives through the player's own
      controls with every assist on, fuels, crosses open scales, pulls over
      for troopers, and hands back at the end of their hours, at the
      receiver's gate, or on anything only the driver should decide. Their
      miles pay half (an owner-operator pays 30 percent) and earn half the
      experience, and count as sleeper-berth time for the player. The
      logbooks swap, so every hours rule reads the clock of whoever drives.
      The pickup menu offers the same handover from the dock, with the
      pairing and the terms in the rows' help. About three in ten loads that
      need a ten-hour break alone are drawn as team loads: 35 percent more
      pay, and a deadline that allows a half-hour driver change where a solo
      driver sleeps. The co-driver hands back at the next stop with parking
      once the player's ten-hour rest is in, or at the end of their own
      hours if those run out first (2026-10-19), and plans their 30-minute
      break at a rest area. C, the Driver screen and the Take the wheel back
      row say how much of the rest is in and when they hand back. The first
      offer of a co-driver in a career explains it once, and job details
      say when a load can be shared. Co-driver miles earn no
      driving-skill badges, the road journal names who drove, and the
      Meridian classmate and Ray each carry a hidden badge. Sleeping
      through the shift passes it as time (owner, 2026-10-18): the road,
      fuel and the break are worked out at once, the radio is left alone,
      and the player wakes parked at a stop, in under a second of real time
      on an agent drive. Snow and ice are passed too, at the speed the
      weather holds the co-driver to, and so are chain law areas with
      nothing to judge and the run to the receiver's gate when nothing on
      the way is driven (2026-12-08). The merge still runs live, sped up,
      and so do a scale that wants the truck in, a customs booth, a line
      where the hours rules change, a chain law area in force or on a
      Colorado carry corridor without chains, and chains. The game log
      notes each slept shift's real seconds and the ticks driven live. At any stop the co-driver fuels and takes the
      break without the stop's menu: the pump sound and a line in the
      message log. The owner's listening pass on ride along and the wake-up
      summary is his to do. Career stats gains a Co-drivers list once a
      career has teamed (2026-10-19): each classmate's loads together, the
      owner-operator's hire, and their bio, read only when opened.
      A team load's job details and route plan no longer name the solo
      driver's ten-hour sleeps, and the stop planning hint and the last
      sleep stop warning give way to the co-driver while one is rested
      (player report, 2026-10-20: a 2,300-mile team load planned around
      sleeps ran late). Measured the same day on Portland to Memphis, 2,353
      miles with the shortest deadline the board gives it (53.8 hours): the
      co-driver taking every shift, traffic, hazards and inspections on,
      delivered in 45.0 hours.
      A co-driver whose hours run out before the player's rest is in ends
      the shift at the last lot those hours reach and hands back parked,
      instead of at highway speed (player report, 2026-10-20: Lou handed
      back on I-29 with the nearest lot 76 miles on, and a log check put the
      player out of service). The truck then stays parked while the player
      sleeps out the rest of their 10 hours, so the co-driver never wakes
      the player short of their rest for want of hours (owner rule,
      2026-10-21, after Melissa woke with hours of her own, drove three
      more and was over the 14-hour window at the yard). The handover rows'
      help gives the co-driver's driving time when it falls short of the
      player's 10-hour rest and says they will park for it.
      With no lot in reach at all, the co-driver stops on the shoulder and
      the rest is slept out there on the terms of an emergency shoulder
      sleep (2026-10-22, after an agent drive on I-5 found no
      truck lot between Corning and Ripon and was woken with 8.7 hours of
      the rest owed); the handover help says so first. A co-driver's
      30-minute break that comes due with no stop in reach is taken on the
      shoulder too, and they drive on (the same drive was woken for Dan's
      break in the Shasta mountains with 2.2 hours of the rest owed).
      The truck stops in its lane for both: there is still no pull-over
      onto the shoulder itself (see the hand-back item below).
      Still waking the player before the rest is in: what only the driver
      can decide (damage, an empty tank, a trooper, a full lot at the end
      of the shift, chains, the money for fuel) and the receiver's gate.
- [x] Co-driver and assist realism (owner, 2026-10-19): lane keeping on
      full goes around anything sitting in the lane (debris, a car on the
      shoulder, a closure) when a lane is open, and holds
      the passing lane until the truck is by it. Automatic braking slows
      firmly in the lane for an animal, to 35, never swerving and never
      with the emergency brake: the call names it and asks for nothing. A
      truck still above 35 at the deadline takes a seeded roll, better the
      slower it is going, for whether the animal got across or was struck
      (damage by the animal's size and the truck's speed). In
      weather that takes grip or sight, things that cover the road brake to
      the weather's safe speed less five (floor 25, ceiling 45), and a
      mattress, a tarp or standing water brake to
      their own speed, not to 25. The co-driver skips every stop menu: a
      green transponder verdict passes the scale, a red one or none is a
      check-in worked without a screen, a trooper's stop is settled and
      noted, a full lot is driven on from, and chains go on at a
      checkpoint. Their menu sounds are muted. What they do goes to a
      Co-driver category in the message review; riding along, the player
      hears it and the hazard calls, and asleep, the fines, inspections
      and strikes ride the wake-up summary. Their pedals stay off while a
      hazard or a chain stop is live, they bring the truck up to the
      weather's safe speed rather than the posted limit, and damage is
      measured from the handover, not the trip's start.
- [x] Music streamed from disk (Pranav435, PR 441, 2026-10-18):
      `music.pak` opens like `channel3000.pak`, reading only its directory
      at launch and each track from its offset when it starts; `sounds.pak`
      stays in memory. About 480 MB less memory at the title screen on an
      M4 Mac. Cherry-picked ahead of the rest of PR 441's visual display.
- [x] Places visited (player request, 2026-10-14): Career stats counts the
      states and cities delivered to and lists each state's cities; the
      public profile on orinks.net and the in-game driver profile list them
      too, from the snapshot's `visitedPlaces`, which a career gains at its
      next backup. Only delivery destinations count, as the counts always
      did (`cities_delivered`).
- [ ] (Found along the way) Lines the game assembles from pieces the
      extractor cannot see (turn-by-turn street instructions, some stop
      announcements) stay partly English until each shape is added to
      `lang/extra.pot`. `FREIGHT_FATE_L10N_MISSES` lists them from a drive.
- [ ] (Found along the way) A fluent player's review of each machine-made
      translation, starting with whichever language players ask for first.
- [x] (Found along the way) Most 2.0 lines have no translations yet: the
      border crossings, the no-carrier screens, the seasonal weight limits
      and the rest of the reefer and auxiliary-power lines read in English
      in every language (Spanish is at 92 percent). The career start, the
      first-day briefing, the dispatch board row, the first drive and the
      keyboard help's reefer and power-unit lines were translated into
      Spanish with the 2.0 sync; the rest wait for the next translation
      pass, and the other ten languages wait for all of it. Filled in all
      11 languages on 2026-12-11; see the release gate below.
- [ ] (Found along the way) The separate event voice keeps the system's
      default voice; a player hearing a translation through it may need to
      pick a voice in that language under Settings, Speech.

- [x] Plainer driving speech (player report, bscross32, 2026-10-14): Space
      is three short sentences (gauges, speed control, air) and leaves out
      normal air and brake states and the default open-road target. The
      cruise and keeper "losing the grade" lines, descent control's and the
      keeper's brake calls, and the missed exit and gate loop-backs say
      the same facts in fewer words. The downhill grade call's engine brake
      advice retires once J has been used three times (`spoken_advice`); the
      uphill call lost "Expect to lose speed." Exit calls no longer narrate
      how cruise takes the ramp, and spoken weather leaves out the live
      observation's age, which stays on the Weather app (owner, same day).
      Exit, destination and rest stop calls name the stop and the driver's
      own job only; what lane keeping and stopping assistance do is the
      manual's. Space gives RPM only with a manual transmission and air or
      brakes only when they need attention; Tab keeps the full reading.
      Then a whole-game pass (owner, same day): driving, the terminal,
      dispatch board, pickup and career lines drop key reminders, assist
      explanations, restated facts and coaching prose; explanations a
      player may still need moved to the screen's F1 help. Cruise eases and
      builds for hills in silence. Spanish carries the new lines.
- [x] Live weather unavailable while another NWS app worked (owner,
      2026-10-19): the feeds tier's total deadline rose from 8 to 20
      seconds, NWS fetches run at most three at a time across the game
      (route planning used to ask for every city at once), `/points` asks
      for the address NWS serves without a redirect, and a failure logs the
      step, the request and the server's reason once per stretch instead of
      a bare sentence every minute.
      A tester's log the same day showed an NWS observation outage: every
      station on the route stuck on one reading for 40 minutes, ages
      climbing 123 to 162 minutes, then all fresh at once. The game had
      swapped clear skies for simulated storms; observations past the
      two-hour cutoff but under six hours now serve as last-known live
      weather (`OUTAGE_HOLD_MAX_AGE_S`).
- [ ] (Found along the way) Each drive and each live-weather setting
      change builds a new weather provider with an empty station cache,
      so every drive repeats the NWS discovery calls; the drive could share
      the session provider. Same report.
- [ ] (Found along the way) The advise-only follow-up to a turn the route
      already named ("Advise 11 miles per hour.") is queued on the droppable
      default, so busy street speech can drop it; a player heard the advise
      speed only sometimes. Same report.
- [ ] (Found along the way) The turn chime sounds at the corner, panned to
      the side just taken, and the next corner's call can follow within a
      second, so the chime reads as a cue for the next turn on the other
      side. Same report.
- [ ] (Found along the way) The same player asks for turn calls with enough
      lead to brake by ear at street speeds, a speed-dependent countdown into
      steep grades instead of a distance, and automatic gear choice that
      skips gears when lightly loaded. Design calls for the owner.
- [ ] (Found along the way) Context-sensitive help on F1: what the assist,
      control or call in front of the driver does, now that the spoken
      calls no longer explain it (owner, 2026-10-14, "should implement that
      one later").

- [x] Main menu ambience (owner, 2026-10-12): an ElevenLabs bed under the
      main menu and the screens opened from it, picked like the music by
      the career it would load. After dark it is a truck stop lot. By day an
      owner-operator hears a rig idling in the yard, and a company driver or
      a new driver hears the dispatch office. It is on the Gameplay cues
      volume. The owner picked the takes; the terminal, docks and rest stops
      already had their own beds. At launch the bed used to wait for the
      next screen change, because the menu asks for it before the sound
      device has opened; the device now starts every bed still asked for
      when it arrives (owner report, 2026-10-12).

- [x] Facility streets setting (owner, 2026-10-11, for players who want the
      1.8 arrival): Settings, Gameplay, World and traffic. Off skips the
      facility street chains both ways (the destination ramp ends at the
      gate; no exit ramp ends at a light or stop sign, owner 2026-10-24;
      a loaded run leaves
      straight onto the highway) and gives a pickup in town the single
      synthetic access-road leg. On by default; a drive and its save keep
      the value it started with.
- [x] Controller radio controls: the right stick tunes stations and changes volume; right-bumper combinations manage playback, categories, and radio information.

- [x] Favorites play from anywhere (Orinks, 2026-10-12): a saved ranged
      station keeps its real signal while it is clean, and past that it plays
      its stream at full strength, spoken "streaming", so it never fades,
      crackles or hands the dial over (`RadioState::reception`). A streamed
      favorite is not counted as the strongest signal here when another
      station fades out. The Tab Radio screen's favorites count opens the
      same favorites list as the Radio app (Orinks, 2026-10-13).
      Saving a station no longer changes the order of an active dial sweep (#825).
      Radio status announces favorite membership; O saves and Shift+O removes (#897).
- [x] Call dispatch, a 2.0 teaser for 1.9.4 (owner, 2026-10-10): the pause
      menu offers Call dispatch while the truck is stopped, with local answers
      about the delivery window, hours, the road ahead, truck trouble (which
      can authorize the roadside mechanic) and load trouble. Ported unchanged
      from `feat/career-2.0` (`7da21287`); routing calls to a remote
      dispatcher stays 2.0 work. The call menu has a Back row (#823).
- [x] Traffic sounds (owner, 2026-10-08: "the sounds aren't synced with the
      NPC traffic"): the three nearest NPC vehicles each run a steady class
      loop whose level, pan and pitch are set every frame from where the
      vehicle is, mainline and ramp-end cross traffic alike, replacing the
      bumper-crossing whooshes and the timed crossing one-shots (whose
      recordings peaked anywhere from 0.1 s to 1.7 s in, and whose cooldown
      dropped most passes). On an exit ramp the mainline sits to the left and
      fades down the ramp instead of passing through the cab. Interstates and
      divided multi-lane highways carry a distant-traffic bed at the road's
      real presence, and the road bed is 6 dB louder. Loops rendered with
      genny (`sound-test/traffic_sounds.json`); levels in `docs/audio-levels.md`.
- [x] Owner listening pass on the traffic sounds (2026-10-09, four drives on
      I-65): no single vehicle could be heard, the bed "sounds like an
      ocean", and the slow-vehicle callout still played a pass whoosh. Loops
      now carry 1,500 feet at 3 dB a doubling, lifted out of the engine's
      band; the bed is steady shaped noise (`sound-test/highway_bed.py`); the
      callout plays the slowing-traffic earcon. Owner: "way better, still not
      perfect" (see the next two items).
- [x] Busy freeways carry company in the lanes beside the truck: each new
      freeway cell gives every lane left of the right lane a chance (30
      percent of the road's density) at a passer placed 0.6 to 0.9 miles
      behind the truck, past the no-spawn clear air (`traffic_manager/beside.rs`).
      Cells are drawn three miles ahead, so a truck at road speed only ever
      met slower traffic: two vehicles heard through the I-65 rush zone.
      The vehicle ahead in the truck's lane, the one callouts name, is heard
      to half a mile and always takes a sound first.
- [x] (Found along the way) Callouts name a slow vehicle up to 2.2 miles
      ahead, beyond any hearing. Called at half a mile since 2026-10-09, and
      since 2026-11-04 only while the truck is gaining on it (see
      [November 4](#november-4-traffic-at-the-roads-own-pace-found-along-the-way)).
- [ ] (Found along the way) A second owner listening pass on traffic after
      the denser freeways: per-class loudness, `TRAFFIC_BED_PEAK`, and
      whether the right lane needs company too (it is left empty because a
      vehicle there is a slowdown the driver must answer).
- [x] (Found along the way) Bubble vehicles in one lane passed through each
      other: since 2026-11-05 a faster vehicle passes where there is a lane
      and drops in two seconds behind where there is not (see
      [November 4](#november-4-traffic-at-the-roads-own-pace-found-along-the-way)).
- [x] Lane keeping no longer passes into an oncoming passing lane (player
      report relayed by the owner, 2026-10-13: "the cruise control swerves
      you right into oncoming cars", three damaged loads). The lane bake
      stores OSM `lanes:forward`/`lanes:backward` relative to the way's
      drawing direction and never compared it with the leg's, so on a
      two-lane road with a passing lane one way the truck was given the
      other direction's lane about half the time, and full lane keeping
      pulled out into it. An uneven undivided split now gives the smaller
      side both ways (`LaneSegment::your_side`); it costs the real passing
      lane where it is ours.
- [x] Lane keeping watches the lane it is moving into for the whole move
      (same player, 2026-10-13: after a pass it moved back right into a box
      truck that had just come off a ramp, and a pass begun where two lanes
      became one was billed as a sideswipe of the car being passed). A move
      lane keeping chose re-reads the lane-gap clearance every frame and is
      called off, with a spoken line, if the lane fills, closes or ends
      (`hold_keeping_lane_change`); a move whose lane ends on the way no
      longer runs the arrival check; the right lane's clearance counts a
      vehicle on the ramp beside it; and a ramp vehicle relabelled cruising
      at road speed now joins the lane instead of riding the ramp for good.
- [x] Traffic in the open lane of a lane closure lets the truck in (player
      report relayed by the owner, 2026-10-16: with the right lane coned off,
      cars in the left lane kept the truck stopped dead in the closed one, and
      "Left lane open" read from the stop led to a sideswipe once the truck
      got rolling). While the truck is in the coned-off lane, vehicles behind
      the sideswipe window in the lane beside it ease in and wait outside the
      window the L key reads, at the truck's pace; past the merge, the one open lane
      queues behind the truck the way a one-lane road does
      (`traffic_manager/work_zone.rs`).
- [ ] (Found along the way) Bubble vehicles in a coned-off lane drive on
      through the closure instead of merging out of it.
- [ ] (Found along the way) Use the lane segments' direction in the game,
      so a passing lane our side comes back. Since 2026-12-09 `osm-lanes`
      stores `lanes_forward` and `lanes_backward` in the leg's direction
      (`"lanes_sides": "leg"`), with the OSM way id; `LaneSegment::your_side`
      still takes the smaller side. A leg driven against its direction also
      reads the other carriageway's count on divided roads; reading those
      needs the opposite carriageway matched too.
- [ ] (Found along the way) Lane gaps the re-read opened (2026-12-09): 126
      legs have 591 miles where the main road has no lanes tag and the old
      layer took the other carriageway's or a nearby road's count (KY 11
      near Mount Sterling, the Trans-Canada west of Brandon, US 287 near
      Amarillo). The game falls back to the leg's own count there. Fill
      them from HPMS or a provincial source, labelled as such.
- [ ] (Found along the way) Routes on express and connector roadways
      (2026-12-09): about 30 short one-lane pieces sit on roadways the
      route takes where HPMS counts two or more each way (TEXpress, I 25
      Express, Katy Tollway, business routes, and the Chicago Skyway, Ohio
      Turnpike and Berkshire connectors and New Jersey Turnpike roadways,
      which pass no toll booth or gantry). The lanes are read right; the
      route choice is the question (brief 3). Toll plazas read as the road
      since 2026-12-09, except the Reagan Tollway plaza near Aurora, whose
      roadway passes 26 m from its gantry rather than through it.
- [ ] (Found along the way) 49 non-interstate legs with no divided flag
      fall back to the leg's two lanes a side over about 390 miles with no
      lane segment. That count comes from the traffic-volume bake, which
      assumes two when the survey has none; where the road is really two
      lanes total, the second lane is the oncoming one. Check those legs.
- [x] The radio status screen names the Playlists folder's full location
      while no personal playlist is on the dial and streamer-safe mode is
      off (issue #289: a player saw the shuffle setting and could not find
      how to add music at all).

- [x] Channel 3000 on 87.7 (owner, 2026-10-06): the owner's TV programming on
      a daypart schedule by the truck's local hour, from its own
      `channel3000.pak`, opened on first tune-in; off the dial without the
      pack, and in no changelog or manual (`ff_core::channel3000`).
- [x] Channel 3000 moved to the end of the Freight Fate stations (owner,
      2026-10-13): with no call sign it sorted ahead of FFN and FFR, so the
      category jump landed on it. Stations without a call sign now follow
      the lettered ones in their dial group.
- [x] Channel 3000 levelled to the other stations (owner, 2026-10-09, a
      player found it hard to hear): its shows had one static gain to -18
      LUFS integrated, which the loud themes and stings set, so the talk
      sat 2 to 4 dB under every other station (median 3 s short-term -19 to
      -25 LUFS against about -18 for music.pak's songs, hosts and ads). Every
      clip but the Grimatonics songs now goes through a slow leveller and a
      true-peak limiter (`tools/level_channel3000.py`); the talk's median
      is -18 like the rest of the radio.

- [x] Billboards that notice the drive (owner, 2026-09-30): when an
      everyday pool sign comes up, Big Jim answers a collision, a citation
      or an out-of-service order since the last one, once; church signs and
      all-night diners take every other sign for a drowsy driver or between
      one and five in the morning; a holiday's week (New Year's, the Fourth
      of July, Halloween, Thanksgiving, Christmas, on the date the player
      hears) takes every fourth. Placed attraction signs never change, and no
      line names an exit or a service (`data/billboards_dynamic.rs`).
- [x] Holiday billboards vary and stay regional (owner, 2026-10-28: the
      weigh station and scarecrow lines were all Halloween week had, and
      every trip opened on the same one). Halloween has fifteen lines, seven
      of them anchored to the states they are true in (Salem, Sleepy
      Hollow, New Orleans, Illinois pumpkins, New England, the corn belt
      harvest, the Day of the Dead in the border states). Each pool is walked
      from a starting point set by the career hour at departure, so no line
      repeats before the rest are read, and a three-line pool no longer
      reads only its first line. The other holidays still have two or three
      lines each.
- [ ] (Found along the way) More New Year's, Fourth of July, Thanksgiving
      and Christmas billboard lines, including regional ones, before
      Thanksgiving week.

- [x] Placed billboards face one way (owner, 2026-09-30): every placed
      attraction sign was heard from both sides of the road, and 128 of the
      230 say "ahead" or "next exit", so "Meridian is ahead" played just
      after leaving Meridian and the Wall Drug countdown played after the
      exit eastbound. A landmark now carries `directions`, and a billboard
      defaults to the direction its sheet was written for; the other side
      hears the random roadside pool. The sign-sheet bake mirrors a
      milepost onto a leg stored the other way round, which it used to skip:
      Cadillac Ranch, Tucumcari Tonite and Bates House of Turkey stood at
      the wrong end of their legs. Wall Drug and South of the Border now
      count down in both directions (`data/spider/signsheets/countdowns-2026-09-30.md`),
      and their "ahead" lines left the corridor pools, whose state anchor
      cannot tell which side of the attraction the truck is on. The South
      Carolina welcome no longer says every driver has been reading about
      the sombrero tower for three hundred miles. Seven more pool lines
      that said "next exit" or "ahead" about one place, and were read
      anywhere in their state either way, are placed at that place
      (`signsheets/pool-moves-2026-09-30.md`); the Rockies line rides the
      Denver approach, and The Thing's duplicate of its own countdown is cut.
      A sweep now fails any placed billboard the landmark spacing drops.
      An audit of all 245 placed signs against each attraction's real
      location moved or flipped 130 and removed 29
      (`signsheets/audit-fixes-2026-09-30.md`): signs on the wrong leg,
      after their place, too far out, silenced by spacing, or describing
      the city just left; Goats on the Roof, Prairie Dog Town and the
      Buellton Pea Soup Andersen's are closed. The Thing is a pull-in
      stop at I-10 Exit 322 (its pumps bobtail-only, its truck parking
      assumed) with countdowns from both sides. The copy was checked
      against what each place is today and the owner approved the
      corrections (`signsheets/copy-updates-2026-09-30.md`, the pools and
      the state welcomes): song credits, prices, closures, and Pea Soup
      Andersen's moved from closed Buellton to Santa Nella on I-5. Seven
      Tennessee attractions are signed both ways
      (`signsheets/tennessee-2026-09-30.md`); the leg's own "Norris Museum
      ahead" now faces southbound only. The states with almost no placed
      signs were then signed in one pass (owner, 2026-09-30): 615 signs for
      137 new attractions in Arkansas, Louisiana, Kansas, Colorado,
      Washington, North Dakota, Minnesota, Wisconsin, New Jersey,
      Delaware, Maryland (Ocean City from US 50 and US 13), Rhode Island,
      Connecticut, Massachusetts and New Hampshire, each checked open
      today and following the state's billboard law (none in DC; none on
      Washington's scenic highways, Colorado's scenic byways or
      Maryland's interstates). Texas and Florida followed: 596 signs, with
      the Orlando theme parks plainly on I-4, none on Texas's scenic byways
      or inside the cities that ban them. Florida's billboard bans moved the
      older signs too: the ten in the Keys and on the 18-Mile Stretch are
      roadside landmark callouts now, same copy, and two of the four on
      Alligator Alley stand west of its toll plaza while the others are gone
      (`signsheets/keys-alligator-alley-2026-09-30.md`). Sheet landmarks
      face the way the sheet reads unless marked `facing: both`. The last
      27 thin states followed on 2026-10-01 (owner: agents' recommendations
      taken without a review file): about 1,700 more signs for 336
      attractions, every state's billboard and scenic-byway law applied
      (Oregon's permit cap, California's designated scenic highways, US 191's
      Dinosaur Diamond, Kentucky's Country Music Highway, the Great River
      Road), older one-way signs given their other side, and older signs on
      newly found byways turned into landmark callouts
      (`signsheets/*-2026-10-01.md`, `owner-decisions-2026-10-01.md`). The
      map carries 3,237 placed signs.

- [x] Audio levels (owner, 2026-10-03): all 426 music.pak tracks
      normalized to -18 LUFS with static gain under a -1 dBTP ceiling
      (spread 16.1 dB down to 4.2 dB; 23 peaky speech segments stop short at
      the ceiling), and four sound-effect outliers raised to their peers
      (`docs/audio-levels.md`). Slider defaults unchanged.
- [x] (Found along the way) Shift-sound bank variants 09, 11 and 15 (manual
      and automatic) sit 5 to 11 dB under their siblings by momentary
      loudness, with peaks too close to full scale for static gain. Needs a
      peak limiter or replacement takes. Fixed 2026-12-03 in the Career 2.0
      `sounds.pak` mastering pass (`sound-test/audio_polish_2_0.py`): soft-knee
      limited and LUFS-matched all 15 `shift_auto` cuts and `gear_shift`
      (-24.5 LUFS) and `shift_manual_01..13` (-25.0 LUFS), and replaced the
      rev-contaminated `shift_manual_14` and `15` cuts from clean siblings.
- [x] Street corners, from a player report (bscross32, 2026-10-13): every
      corner is now called at its window with its advise speed, also when
      the truck is already under it, and terse keeps the number. The turn
      chime plays with the first words that name the corner, not as the
      truck takes it, so a chime can no longer sit beside the next turn's
      call. A miss goes around the block (8 game minutes) and carries on
      forward; the loop-back onto the approach and its escalation are gone.
- [ ] (Found along the way) Street corner calls still come only from the
      cab's own call and the route's call at the corner; a short countdown
      to the corner itself, as the player asked for, is not built.

- [x] New installs start on All assists (owner, 2026-09-30): first drives kept
      going wrong at the wheel, city street corners above all, so the truck
      steers until the driver steps down to Balanced. Saved settings keep
      their preset. The Lane keeping help now reads the Steering guide and
      Lane guide sound rows and says which way the lean points and what
      carries it; it used to teach steering by the road sound.

- [x] Letting go straightens (owner, 2026-09-30): with no steer key held
      the truck squares itself with the road in every manual mode, the
      straighten-up key's law built in. The heading a driver cannot see had
      outlived every key -- a tap left a drift, a hold kept turning, an
      unwind after a corner crossed into the next lane. Lane position stays
      the driver's on lane keeping off.
- [x] (Found along the way) The first corner out of Aberdeen Company Yard,
      right at the gate, was failed as too fast (owner's drive, 2026-09-30).
      Reproduced over the agent MCP: not a keeper fault. Setting the parking
      brake at the yard cancels speed control, so nothing eased the truck,
      and reaching the 10 mph corner at 18 on the throttle is a miss by the
      rule; with the keeper left running it eases and takes the corner at 9.
      The reproduction found a real fault instead: the lockout's queued
      "Parking brake set. Press P to release it." was handed back after the
      brake was released and spoke, interrupting, with the truck rolling.
      The three lockout lines now speak only while their own reason holds.

- [x] A hold toward a signed turn follows the road (owner, 2026-09-30): a
      held key was about twice the wheel a city corner wants, on top of
      curve assistance's own, so holding into a turn left the road. A hold
      that starts toward the turn in play now hands over the road's own
      wheel until it is released; steering away stays literal. The cost,
      accepted: no cutting to the inside lane mid-turn.

- [x] The engine lean asks for the wheel only where the wheel is the
      driver's (owner ruling, 2026-09-30, narrowing 2026-09-18): with curve
      assistance or partial lane keeping steering a bend, ramp curve or
      corner, it carries drift alone; full lane keeping keeps the road's
      shape. Street corners bend the lane model's road over their WB-67 arc,
      so steering into one tracks it instead of crossing the lane (forum
      report 448).
- [ ] (Found along the way) Interchange connector arcs still have no
      curvature in the lane model, so with lane keeping off and curve
      assistance off their lean asks for steering the lane cannot answer.

- [x] The driver's steer asks for a heading, not a turning rate (owner,
      2026-09-30): players could not hold the lane centered because every
      press was a full 0.2 g turn whose heading outlived the key, so a tap
      left a drift and a two-second hold built eleven degrees and ran
      through the next lane into the median. A key now asks for the heading
      that crosses a lane in `LANE_CHANGE_S` (the full-mode tap change's
      2.5 s), a stick for its share of it, and letting go asks for none. A
      first try that ramped the key's lateral g over a measured tap time was
      replaced the same day; the heading limit makes a tap a nudge by itself.

- [x] One-time Driving assistance picker before the main menu (owner,
      2026-09-30): every player, fresh install or existing, answers it once;
      the cursor starts on their current preset, Escape keeps it, and a
      Custom player gets a keep row first.

- [x] Ramp-end traffic lights keep one seeded 62 to 80 second plan per
      intersection, with a 6 second yellow (the MUTCD ceiling; the spoken
      call eats the first second and a half) and a 7 second all-red so cross
      traffic clears before green.

- [x] Quiet speech keeps concise lane openings, confirmations, and status transitions; Urgent only omits routine costs and status, and suppressed categories skip review.

- [x] Keep traffic light approaches and changes brief: Light red, Light yellow,
      Light green; retain the distance countdown without "to the bar."

- [x] Start the route readout directly with the location or arrival information
      on facility approaches, city streets, and at the gate.

- [x] Keep the exit blinker repeating on the right until ramp entry, cancellation,
      or a missed exit; stop canceled-exit guidance until the driver signals again.

- [x] Validate the Windows portable snapshot on a clean Windows installation
      without a separately installed Visual C++ redistributable. CLOSED
      2026-09-20 by proof rather than by a boot: the packaging audit now reads
      EVERY normal import of the executable and of every DLL beside it and
      requires each one to be either a library the payload ships or a DLL
      Windows itself has (`WINDOWS_SYSTEM_DLLS`, plus the API sets the loader
      answers from its own schema). A build runner cannot establish this by
      running the game, because the runner HAS the C++ redistributable and
      the Windows SDK; the static rule holds on a machine that has neither.
      Read back from the real payload: the only redistributable import in the
      whole tree is `vcruntime140.dll` from the executable, and the build has
      staged the official CRT family beside it since the audit was written.
      Prism's bridges to the PC-Talker, ZDSR and BoYing screen readers are
      DELAY imports and stay exempt: without that reader installed the bridge
      does not resolve, which costs the bridge and never the launch.

- [x] Synthesized music source (no AI): a seeded composer with 14 styles on
      a career-path ladder, the restored 1.5 tracks, a Synthesized Roadhouse
      with no voiced breaks, the Synthesized dial rules and the
      streamer-safe lock, and tracker modules playable in radio playlists
      (a module that jumps back to its start ends after one pass, so the
      playlist moves on). The Tab radio screen says Freight Fate's own
      stations are off the dial in Synthesized mode.
      - [x] Typed-in music seeds: Enter on Music seed opens the text field
            and takes a whole number; Left and Right still roll one.
      - (Release gate) More synth voices per style: built and shipping; the
            owner replaced the listening pass with an agent-server check
            2026-10-03. A strummed guitar,
            drawbar organ, bell and reed, two or three per style (the higher
            rungs get three); the reed takes the B sections' tune.

- [x] Career balance integrity: a `MoneyGuard` shadow (balance bits XORed
      with a per-instance key) resyncs on every legitimate earn, spend, or
      load; a balance changed outside a transaction marks the career
      `integrity_modified` at the next audit and folds into the signed
      save, so a memory-edited total arrives as evidence instead of clean.

- [x] Reviewed cloud backups (game side): a marked career keeps backing up
      while it waits for review; declined, it stops backing up and the driver
      hears so once instead of retrying; accepted, its mark is cleared so
      later backups go up unmarked.
- [x] Moved careers (game side): a career marked only because it was copied
      from another computer tells the backup which earlier backup it arrived
      as, so the site can accept the move without a manual review.
- [x] Moved careers (site side): a marked career whose arrival matches a
      backup the site already holds unmarked is accepted without a manual
      review and listed once in the owner's digest.

### Release gate: 1.9.0

What stands between here and a public 1.9.0, and nothing else. It holds the
work that was open on the morning of 2026-09-24, plus later findings that
cost the drive: the truck ignores an instruction, progress or cargo is lost,
or a spoken line is untrue in a way that causes the mistake. Anything else
found goes under [Found along the way](#found-along-the-way-not-blocking-190);
the owner can promote any of it. Landing an item ticks it here. The details
stay in the dated sections linked from each line, marked "(Release gate)".

Costs the drive (found 2026-09-24):

- [x] A half-full tank's swing from one bend into the next: the plan now
      counts the swing the liquid carries; Lookout Pass's closest call went
      from 0.98 unwarned to 0.74 with two warnings
      ([September 24](#september-24-realistic-interstate-exit)).
- [x] An empty truck under partial lane keeping left the pavement in US-62's
      tight esses: calls no longer hide the bends behind them or cut a
      warning, and stale warnings are dropped
      ([September 24](#september-24-realistic-interstate-exit)).
- [x] Adaptive cruise sloshed a half-full tank on a climb: the slug now stops
      against the tank head instead of rebounding
      ([September 24](#september-24-realistic-interstate-exit)).
- [x] Rural roads no longer take the in-town statutory limit: outside the
      boundary a state's code keys on, an untagged road gets its rural
      default (IA 175 by the Love's is 55) (PR #232).
- [x] The exit lane is the deceleration lane: the approach asks for the
      right lane only when the truck is out of it, and the cab calls the
      exit lane once where it opens at the taper. The miles-long offset hold
      that walked the owner onto the shoulder, across into the left lane and
      back into a semi is gone
      ([September 24](#september-24-realistic-interstate-exit)).
- [x] Street lights and signs, and road stops' streets, are off for 1.9 and
      the streets drive as before 2026-09-24. A street is never called a
      zone, G never says "the next 0 miles", lines raised in one moment are
      said once in order, and a corner taken under its speed sounds at the
      corner ([September 24](#september-24-realistic-interstate-exit)).
- [x] Exit labels named the driver's own Interstate: the interchange bake
      merged a mainline entrance ramp's signage into the exit's record, so
      southbound at Ardmore exit 31B was "for I-35 North toward Oklahoma
      City". At run time a via on the leg's own route with a cardinal is
      dropped with the mainline's destinations (route cities, and cities the
      leg's other exits also sign); 3,151 of 18,165 interchange records
      (17 percent) carried one, an opposite-direction label for one of the
      two travel directions. Also: facility-street turn calls wait until the
      truck is round the last corner so tone and words agree; a ramp-end
      yield names the same car the crossing sounds are panned for; staged
      drives no longer speak bend calls or award Bumper-to-Bumper Blues on
      frame one; the crest hold is silent and the descent line names its
      grade; "At the yield" while creeping; capitalised progress line;
      weather period (PR #242).
- [x] Descent control held 77 and 85 on a 7 percent grade and let a
      loaded truck run: it now holds a safe descent speed derived for the
      truck and load, the retarder no longer hunts, and the G key gives a
      pitch one length (PR #243;
      [September 24](#september-24-descent-control-into-denver)).
- [x] 81 legs' exits sat at the wrong mile: the legs were rerouted after
      their exits were found (Charlotte to Knoxville by a median 8 miles).
      Their interchanges are re-derived on the polyline each leg drives,
      from the June OSM extracts every other layer was read from, and the
      layers under them rebuilt. The position screen flagged all 81 and
      withheld 1,113 exits; it now flags none and withholds none. Exits
      more than 0.75 mi from their own junction, or with none on the road:
      2,016 of 2,776 labelled exits before, 19 of 3,073 after; at the leg
      ends, where the game hands over to the destination exit, 85 of 162
      before and 2 after
      ([September 24](#september-24-realistic-interstate-exit)).

Costs the drive (found 2026-09-25, gate drive on I-70):

- [x] J refused the engine brake whenever cruise was pulling, with
      "Release the accelerator" though no pedal was down, right after the
      downgrade call asked for J. Only the driver's own accelerator refuses
      it now.

Costs the drive (found 2026-10-01, owner's drive into Chicago):

- [x] Lane keeping on full held the middle lane through the destination
      exit's gore, twice; it now moves to the right lane itself
      ([October 1](#october-1-lane-keeping-moves-right-for-its-exit)).
- [x] Chain law anywhere with a steep mile, chain controls and their CB
      calls all year, and chain citations off the posted grade
      ([October 1](#october-1-seasons)).

World data (the rest of the 1.9 world-data list moved to
[2.0](docs/roadmap-details.md#minor-us-map-data-deferred-past-20) on 2026-09-25):

- [x] The Flying J listed at exit 286A is off the Abilene to Wichita Falls
      leg and on Lubbock to Abilene, which passes it on I-20 at exit 277
      ([September 23](#september-23-agent-drive-into-abilene)).

Driving and platform:

- [x] The speed keeper holds the next turn's speed when it is too close to
      build back up and brake again
      ([September 23](#september-23-agent-drive-into-abilene); PR #232).
- [x] Drop the whole-archive Prism link once a `prismer` release vendors
      ethindp/prism#135: done with `prismer` 0.1.4
      ([September 21](#september-21-prism-from-the-prismer-crate)).

The owner's:

- [x] Listening pass on the new synth voices per style: closed by owner
      ruling 2026-10-03, replaced by the agent-server check below
      ([above](#19-in-flight-ships-from-dev-and-main)).
- [x] Listening pass and a longer drive over wear thresholds and
      interrupted warnings: closed by owner ruling 2026-10-03, replaced by
      the agent-server check below
      ([September 11](#september-11-trucking-corrections)).
- [ ] Agent-server check of the synth voices (owner, 2026-10-03): with
      Music source on Synthesized, step through the styles and confirm each
      piece starts and the session log shows no audio error.
- [x] Agent-server drive over wear thresholds and interrupted warnings
      (owner, 2026-10-03). Done 2026-10-03 on a headless Linux build, Chicago
      to Gary: tires and brakes staged just under 80 percent each warned
      once as they crossed and never again on the drive; a tire warning cut
      off by the pause menu was said again right after "Resumed" and not
      repeated in the next minute. Engine wear has no `scenario` field, so
      it was not staged; it runs the same per-component code. The
      hours-of-service last-stop warning was not staged; its pause handling
      is the same settle call as the wear warnings.
- [x] The OneCore leak: closed by owner ruling 2026-09-24. The game-side
      workaround (enumerate voices only on a voice change) is the fix; any
      upstream report stays the owner's call
      ([September 12](#september-12-long-sessions-and-speech)).
- [x] The eight remaining jazz songs, in the pack and on Nashville After
      Hours since 2026-09-25 ([September 13](#september-13-driver-directory)).
- [x] The radio stream sweep, 2026-10-03: every stream on the dial heard
      twice from a GitHub runner (`tools/audit_radio_streams.py`, the
      Radio stream sweep workflow), as the game's player asks for it.
      Imported tier: 173 dead streams dropped, 28 moved to live addresses,
      20 doubles and 9 streams of a different station removed. Curated:
      about 40 stations moved, renamed to what they now are or pointed at
      their network's one address (ABC on HLS, MPB Think Radio, Ocean State
      Media, WPR News and WPR Music, WMMT, KNAU, KIOS, WESU), 5 retired,
      7 wordy names shortened. Station names that already say the call
      sign no longer have it spoken twice.
- [ ] Push the `v1.9.0` tag on the commit to ship, last, after every other
      item here is closed.

### Found along the way (not blocking 1.9.0)

Open work found since the morning of 2026-09-24 that does not cost the
drive. New findings land here by default; the owner can promote any of them
into the release gate. Details stay in the linked dated sections, marked
"(Found along the way)".

Everything found before 2026-09-25 moved to
[2.0](#found-along-the-way-in-19-moved-to-20) that day.

- [ ] (Found along the way) Flagstaff to Kingman played 65 for the whole drive though the stored profile has 75 from mile 7.1, and "Speed limit raised to 75" was never said (brief 12 drives, 2026-12-10). Traced: the 65 is Arizona's truck limit in the game's statute table (A.R.S. 28-709, `STATE_TRUCK_MAX_MPH`, audited in `docs/truck-speed-limit-audit.md`), which holds a loaded truck to 65 over ADOT's posted 75. Working as recorded; whether the statute reads as the table says is the audit's to confirm.
- [ ] (Found along the way) Six speed limit lines were said twice with nothing new between them on the brief 12 drives (2026-12-10; each one is listed in that report).
- [ ] (Found along the way) At pacing 20 a 40 took force near Leavenworth on US-2 with no line about it (brief 12 drives, 2026-12-10).
- [ ] (Found along the way) A town's name is said at the town's pin, and only when a limit change falls within 1.5 miles of the pin (`village_explains_drop`), so Monroe, Sultan and Luning got no name with their limit (brief 12 drives, 2026-12-10).
- [ ] (Found along the way) After a hazard says "Cruise paused.", cruise stays off when the hazard clears, and the truck coasts to a stop unless the driver acts (brief 12 drives, 2026-12-10).

- [ ] (Found along the way) Interstate runs under 50 kept for their ramps, the longest 15.3 miles on I-90 with nine ramps (2026-12-09; detail under "What the stray-posting screen leaves").
- [ ] (Found along the way) The Vietnamese full `Date: June 29, summer` line keeps `June` in English; standalone `June` is translated.
- [x] (Found along the way) Confirmed Windows shutdown, restart and sign-out clear the crash marker with a 500 ms cleanup wait. Queries and cancelled session ends keep it. The window callback does not save careers or wait for cloud services; saves remain at normal checkpoints.
- [x] (Found along the way) Fatigue bands and the nod-off are state
      machines saved with the trip: a quiet first yawn at 40, the band in
      the readouts, no repeated drowsy line after a small lift
      ([fatigue redesign](#november-13-fatigue-bands-and-the-nod-off-found-along-the-way),
      PR 1 of `docs/fatigue-design.md`).
- [x] (Found along the way) On-duty time builds fatigue, sleep clears it
      by the hour, coffee and energy drinks lend a lift they take back, and
      the job details and departure line say how much of a run falls at
      night (PR 2 of `docs/fatigue-design.md`, parts 2, 3 and 5).
- [x] (Found along the way) Tired work is slow work, an officer orders a
      severely fatigued driver out of service, and a drowsy driver can call
      dispatch to move the appointment (PR 3 of `docs/fatigue-design.md`,
      parts 4, 6 and 7).
- [x] (Found along the way) Traffic runs at a share of the posted limit,
      towns included; a slow call means the truck is gaining on the vehicle;
      freeway traffic turns off at interchanges (owner, 2026-11-04), and
      vehicles pass each other where there is a lane or queue two seconds
      behind where there is not (2026-11-05).
- [x] (Found along the way) Full lane keeping leaves a lane a work zone
      closes and takes open weigh stations (owner, 2026-10-27).
- [ ] (Found along the way) The closure merge cannot drop back behind
      traffic with the cruise off.
- [x] (Found along the way) Adaptive cruise reached two limit drops into
      Wausau still over them (agent drive, 2026-10-27).
- [ ] (Found along the way) 1.9.5 closes with no error on one Windows
      player's machine, twice, both on facility streets heading for
      Lynchburg, Virginia (issue #513, 2026-10-25). The log just stops, so
      it was a native crash, not a Rust panic. The game now writes a native
      crash's code and module into the log; the next log names the cause.
- [x] (Found along the way) The chain control cited a truck that facility
      stopping assistance was braking into the chain-up area to chain up
      (issue #502, 2026-10-25). It now leaves that truck alone.
- [x] (Found along the way) A Driving hints setting, on by default, that
      drops every "Press X to ..." sentence from driving lines (owner,
      2026-10-25; after 1.9.5). The key hints retire after three presses by
      the player, so with All assists signaling for them they never retire.
      Shipped in Settings, Speech (2026-11-08): off retires every hint at
      once, and the pull-over, stall, repair, missed-exit and air lines
      drop their key. Driving school and the first run still teach keys.
- [x] (Found along the way) A continue-onto street cue is named twice in
      a few seconds: "In a quarter mile, continue onto Columbus Road" and
      then "Continue onto Columbus Road, then 1 mile on it" (Cleveland
      agent drive, 2026-10-25). A street that only changes name now gets
      the one call at the join (2026-11-08).
- [ ] (Found along the way) Quitting from the title menu on Windows takes
      about 2.2 seconds after the last shutdown line, where an agent
      server quit_game takes 0.14 (owner, 2026-10-25). Ending the process
      with TerminateProcess right after App::shutdown left it hung, Not
      Responding, so it was reverted. Needs a timestamp after each
      library's teardown to find the step.
- [ ] (Found along the way) Refresh the map's OpenStreetMap layers on
      current dev, one layer per session (owner, 2026-10-25; after 1.9.5).
      The shipped layers come from the 2026-06-23 extract. Order: speed
      limits first (they feed enforcement, cruise and the limit callouts;
      done 2026-10-25 from the 2026-10-19 planet file, see below), then
      ramp lengths, then interchanges, curves and approaches only if
      a tester hits a wrong one. Each layer ports its builder into
      `ff-tools`, runs on fresh Geofabrik extracts taken that day, then
      re-indexes, re-bakes `world.ffdata` and passes the `data_*` and
      `sim_*` tests. The September attempt (commit c2b4797d, forked
      2026-09-24, re-bake never finished; extracts dated 2026-09-23) is
      kept on the owner's PC under `refs/backup/2026-10-25/` as a
      reference for the Python builders only. Its data must not be applied:
      dev has changed 49 of the same leg files since, Manassas and the
      Mall of America among them. Superseded on 2026-10-26 by the monthly
      re-read under the [map audit](#map-audit-seven-layers-one-planet-cut-rust-tools).
- [x] (Found along the way) Speed limits re-read from OpenStreetMap
      (2026-10-25) with `cargo tools osm-speed-limits`, run in a cloud
      session. Geofabrik reset every connection from the cloud, so the
      input was the 2026-10-19 planet file from the AWS Open Data mirror
      (`osm-pds`), cut to the lower 48 with `osmium extract -s simple`
      while it streamed (`--snapshot` names it in the source notes). 1,278
      legs re-read, 2 with no posted way and the 5 hand-set legs kept; 90%
      of road miles post the same limit. The largest change is Idaho's
      repeal of its 70 mph truck limit (in force 2026-07-01): about 2,200
      truck miles of I-84, I-86 and I-15 go from 70 to 80. The ramp-dip
      screen checked 227 postings (310 before) and folds 57 (31 before).
- [ ] (Found along the way) California's statewide 55 mph truck limit
      (Vehicle Code 22406) is applied only where OpenStreetMap tags
      `maxspeed:hgv`, so about 3,000 miles of legs starting in California
      give trucks the car limit, before and after the October refresh. Needs
      a statutory truck-limit layer per state, labelled as statutory, not a
      per-way read.
- [ ] (Found along the way) Hand-check OR-99W through Sherwood on
      Portland to Newberg (miles 15 to 18). The October 2026 read posts 35
      with a 25 inside it, where the 2026-10-17 sample called the 35 at
      mile 16.0 a side street; the run is longer than the ramp-dip screen
      reaches, so nothing folds it.
- [x] Sign release archives so the updater can check them against a key
      built into the game (owner go-ahead 2026-10-30). The game now uses
      Hearken's engine updater (`hearken-update`): each release carries a
      signed manifest per platform and a signed file index, and an update
      downloads only the files over 64 KiB that changed, Linux tarballs
      and AppImages included. `cargo tools update-manifests` signs them in
      the release job; a build with no key baked in never updates.
- [ ] (Found along the way) Make the update key once (`cargo tools
      update-key --new`), commit its public half in the root `Cargo.toml`,
      and set the `HEARKEN_UPDATE_SECRET` repository secret. Until then a
      release has no manifests and its builds do not update themselves.
- [x] Stable versions are three-part for the engine updater (owner rule
      2026-10-30): a hotfix of 1.9.5 is 1.9.6, not 1.9.5.1.
- [x] (Found along the way) Windows updates survive a briefly locked file
      (issue 575): the install script waits for the old program to be
      free and retries locked files, the next start no longer fails to
      put a stopped install back, and the script's steps land in game.log
      (Hearken PR 54).
- [ ] (Found along the way) Port a deleted Python data tool into `ff-tools`
      when a data refresh needs it (October 22 section).
      [October 22 audit](#october-22-repository-size-and-security-audit)
- [ ] (Found along the way) Decide whether to rewrite history to drop the
      retired music files, which take about 440 MB of the repository.
      [October 22 audit](#october-22-repository-size-and-security-audit)
- [x] (Found along the way) Dispatch stops sending the truck straight back
      where it came from; the city it came from and the cities behind it
      draw less, and lane memory counts both directions
      ([October 27](#october-27-dispatch-stops-bouncing-found-along-the-way)).
- [ ] (Found along the way) Send trucks to the Mall of America by Interstate
      494, 24th Avenue and Killebrew Drive, not the downtown Minneapolis exit.
      [October 24 Mall of America](#october-24-mall-of-america-found-along-the-way)
- [x] Driving speech audit (owner, 2026-10-03, from a player report): quiet
      and urgent only no longer call out traffic, a line either rung leaves
      out makes no sound, and quiet says cruise, keeper and work zone
      updates short. Urgent only now says when a work zone turns cruise off.
- [x] The exit countdown's one-mile call names the ramp's exit speed
      (player report, 2026-10-20): it had been said only past the gore, too
      late to plan for, and a ramp posted 20 rolled a truck. Same number as
      the ramp line; the approach still never asks the truck to slow.
- [x] Issue sweep, 2026-10-21: with lane keeping on full a tap change waits
      while the lane is taken (issue 356); the Record line counts safety
      incidents and crashes (issue 347); UTF-16 playlists load (issue 355).
- [x] Sound stops for the session after a Bluetooth headset connects or
      disconnects (issue 483). Kira's cpal stream manager unwrapped the new
      stream on a device change and gave up when no default device was
      there at the moment of a disconnect. Hearken now opens the device
      itself and retries every half second (orinks-games/hearken PR 9,
      pinned 2026-10-22). Still wants a Bluetooth check by ear on Windows.
- [ ] A listening pass by the owner at quiet and urgent only, at the wheel.
- [ ] A listening pass by the owner on a ride-along shift: the co-driver's
      notes, the hazard calls, and how often they speak.
- [x] Co-driver hazard audit (owner, 2026-10-24), from about 2,000 miles
      driven headless with the co-driver at the wheel, traffic, hazards and
      weather on. Boxed in by traffic beside a closing lane, the co-driver
      waited for a gap that never came and rode the closed lane into the
      barrels; they now merge out from a mile before the taper and brake to
      drop in behind the traffic. A ramp's red light that the assist
      stopped the truck short of held it there through every green, since
      the assist never presses the accelerator; the co-driver now drives up
      to the line. Descent control's "can't hold this grade. Brake." went
      unanswered; the co-driver now snub-brakes once the truck is five over
      what descent control holds and still gaining, which on a downgrade
      sets the hold rather than cancelling the cruise. Drums already faded
      still gain on the steepest grades: there is no runaway ramp to take.
- [x] Ramp advisories screened for a bare number read as km/h (found
      along the way, 2026-10-24). OSM reads an advisory with no unit as
      km/h and the bake did too, so Cleveland's exit 170A, signed 15 mph,
      held trucks to 9 mph for a quarter mile. 64 advisories in 15 states
      are a whole 5 km/h step converted and not a whole mph; the load
      screen reads them as the mph on the sign and leaves the record as
      read. A re-bake that keeps the bare number would let the record say
      so itself.
- [x] A ramp's advisory capped the whole ramp, gore to terminal, though
      the sign is for its bend; at 15 mph the 1,500-foot 170A ramp took a
      minute and a half (owner, 2026-10-24). The exit speed now holds
      through the deceleration lane and the laid-out curve, and the run
      past it is held to the ramp's design speed (DERIVED, the AASHTO share
      of the corridor that `ramp_speed_mph` already gives), which the assist
      lift, the safe-speed readout, the arrival's facility-lane pace, the
      playtest driver and the co-driver's approach to a red all read. The
      curve's place on the ramp is still the layout's assumption: nothing
      baked says where along an exit its bend sits.
- [ ] The co-driver hands back for the end of their hours, an overdue
      break or damage at highway speed. A real swap happens parked; the
      game has no shoulder pull-over to make it there yet (2026-10-19).
- [ ] A slept-through stretch judges whether a scale ahead is open at the
      time the jump starts, not when the truck would reach it (2026-10-19).
- [ ] A slept-through stretch in bad weather is paced by the weather at
      the start of each jump, for at most an hour of game time at a time,
      not by the weather the truck would meet along it (2026-12-08).
- [ ] One player's game stops responding every time they switch to
      another window (player report, 2026-10-21); it does not happen on the
      owner's machine. The game log now notes each focus change and names
      the part of the frame that held the game for five seconds or more.
      Waiting on that player's log.
- [ ] How far past a lane closure the truck stays out is chosen by the
      closure's name; it belongs on the hazard row as a length, so a new
      long hazard (a spill, a work zone) gets it too (2026-10-19).
- [ ] Doubles drive like one trailer: the set weighs no more empty than a
      53-foot van, hooking skips the converter dolly and the second pup,
      and nothing about the rear trailer's sway or the no-backing rule is
      modelled. Turnpike doubles also share the parcel pups' trailer
      program (2026-10-20).
- [ ] The agent server's `start_at` resets the clock a `scenario` set
      (asked for 10 PM, staged at 8 AM), and nothing stages a road hazard,
      so a deer or debris call can only be waited for (2026-10-19).
- [x] Achievement sweep (owner, 2026-10-09): four badges whose triggers
      had fallen behind the map or the job board now match them.
- [x] Driver window and cab climate (player report, 2026-10-17); see
      [the dated section](#october-17-the-driver-window-and-the-cab-climate-found-along-the-way).
      Placeholder sounds and the engine's open-window filter are open there.
- [x] A way out of the training fleet (player report, 2026-10-10): a
      company driver at Great Lakes Training Transport can move to another
      carrier at level 4 with full dispatch trust.
- [x] Engine brake on the driver's terms (player report, 2026-10-14): a
      full brake stop with the engine brake on no longer damages the load, a
      stage the driver picks is no longer dropped by cruise or the bend
      assist, and automatic engine brake off with Alt J lasts between drives.
- [x] Speech that keeps up with a compressed road, first slice (player
      report, 2026-10-17): a cut-off limit line is not replayed after a
      newer one, a zone's end waits behind a limit line, one shift
      countdown instead of two, and Job details say the hours and fuel a
      run needs. See [October 17](#october-17-speech-that-keeps-up-with-the-road-found-along-the-way).
- [x] The owner took the proposal's recommendations the same day: a
      posting passed before its line could end is not spoken or charged,
      one calm countdown notice per driving mode, and a departure line
      with driving time left and fuel.
- [ ] The pace governor, after the reporter tries the above.
- [x] Plainer career and equipment wording, and a Common questions page
      in How to play and the manual (owner, 2026-10-11, from a livestreamer
      asking what the fleets meant and when he could get or buy a truck,
      plus questions from the #FreightFate tag, AppleVis and GitHub). The
      Weather app now lists active live weather alerts.
- [x] Controller help (owner, 2026-10-12, from a player with a new Xbox
      controller): How to play and the manual name the View and Menu
      buttons, warn that the Xbox button opens the Game Bar, list the
      default buttons, and say what to check when a controller does nothing.
- [x] Controller driving through the whole manual (owner, 2026-10-12): every
      driving key names its controller button, and each chapter says how to
      do its part on a controller. A push of the left stick changes lanes on
      full lane keeping, and Driving status lists every driving command, so
      the commands with no button are reachable from the controller.
- [x] Key and button practice (owner, 2026-10-13): the keyboard and
      controller counterpart of gesture practice. Every key, button, trigger
      and stick names its driving command without running it. Shift F1, or
      Back plus Start on a controller, opens it over any screen, the drive
      included; the main and pause menus carry it too.
- [x] Snapped chains offered again (player report, Colorado, 2026-10-14):
      after a set snapped, the pause menu still offered to hang it, and it
      snapped again as soon as the truck rolled, until the chain-law ticket.
      The menu now reads the truck's own wear, so a scrap set stays off.
- [x] Reputation lost to faults the driver can't fix on the road (player
      report, 2026-10-17): the deadhead to a pickup was cited for the lamp
      on the trailer still parked in the shipper's yard; post after post
      wrote up the same lamp, tires or damage, and a patrol re-cited a chain
      law the checkpoint had already ticketed; a chain law posted by a live
      alert on a wet road wore chains at the bare-pavement rate; and Report
      truck trouble saw only body damage. A fault now counts once per drive
      (one that parks the truck still counts), chains wear as on snow inside
      a posted control, and dispatch sends a mechanic for a trailer fault.
- [x] A driver who ran out of chains mid-trip could only wait out the law
      or turn back, because chains were sold only at the terminal garage
      (same report). The owner chose both: Report truck trouble under a
      chain law with no usable set sends road service with one (1,000
      dollars plus the 500 callout, an hour and a half), and a truck stop
      in a chain-control state sells a set for 1,000 dollars (assumed: the
      garage's 750 plus a road markup).
- [x] Preventable equipment incidents piled up on a new company career
      (player report, 2026-10-18: 8 incidents and 10 citations). A tractor
      left the yard still carrying the last run's damage, and the dock
      ruled the whole band preventable again for a single shoulder scrape,
      load after load, until the driver used the carrier's free repair. A
      grounding and the same run's delivery were also counted as two
      incidents. A run is now ruled only for a band it took the truck into,
      and once.
- [x] New drivers lost all their reputation to minor tickets before they
      had learned the road (same report; owner ruling 2026-10-18). Below
      level 10 an officer gives a warning instead of a citation, with no
      fine, no reputation and nothing on the record. Serious speeding, the
      work-zone barrels, failing to pull over, running a scale and anything
      out of service are still cited.
- [x] Dispatch handed a company driver a damaged tractor without the
      carrier's shop touching it, though the career start says the carrier
      maintains the tractor (same report; owner ruling 2026-10-18). At 40
      percent damage, where an inspector writes it up, the shop repairs it
      when the load is accepted: free, an hour on duty, and said.
- [ ] With several controllers connected (a second pad, or Steam's virtual
      one), the game listens only to the first it found, and the other's
      buttons do nothing. It could switch to whichever controller the
      player presses, once a duplicate pad can be told apart from a second
      one.
- [ ] States visited is readable only on the online profile; a player
      asked where to hear it in the game (Mastodon, 2026-07-05).
- [ ] The exit-call truth test (`test_the_exit_calls_name_the_road_that_is_really_left`)
      failed once on the Linux ARM runner in the v1.9.1 tag build, hearing
      only the two-mile call, and passed on re-run. It passed 80 of 80 runs
      alone on x86_64 and in its module; the source of the nondeterminism is
      not found yet.
- [x] A relayed pickup (corridor joined to the shipper's street chain)
      called every street of the chain "Keep right for ... toward" the city
      it was already in, left turns included (owner drive into Indianapolis
      Dry Warehouse, 2026-10-10). The chain's streets now get their baked
      turn cues, the join is "Continue onto" the first street, and the
      city passage line no longer fires at the join.
- [ ] A relayed pickup still posts the corridor's "destination approach"
      and "facility gate" zones over the chain, not each street's own limit
      and the yard: the street-detail zones, and the other layers gated on
      a pure facility route, do not yet look at a joined route's streets.
- [x] The Hearken sound backend is the default and only real backend
      (2026-10-17): every effect, loop, the horn, the engine, music and
      radio streams play through it, the sound device opens off the game
      thread, and BASS, `bass-sys` and every BASS fetch and staging step are
      gone. A saved or environment `bass` preference gets Hearken. Stations
      are called as `FreightFate/<version>`, Hearken's own reconnects are
      off (the driving state's re-tune and the playlist hold stay the only
      retry), and titles go through the game's own ICY, Ogg and HLS parsers.
- [ ] The owner's listening pass before any stable release: the menu and a
      drive, an engine rev sweep, the horn, blinker pan, a radio tune-in and
      a Channel 3000 seek, listening for fade, pan and loop-seam drift.
- [ ] Known Hearken gaps. The owner rule (2026-10-17) is that the
      changelog does not announce the engine change or its side effects;
      only a change a player must act on (Linux's ALSA) gets a line.
      On Linux, HE-AAC (AAC+ stations, most HLS radio and their kind of
      `.m4a`) plays muffled, as its base layer only: Fraunhofer's licence
      permits `fdk-aac` only under AAC patent licences the game does not
      hold, so it stays off. Windows and macOS decode it in full through
      the system decoder (below).
      Tracker modules (`.mod`, `.xm`, `.it`, `.s3m`, `.mo3`) are refused,
      since no small pure-Rust player exists. Hearken checks a station's
      TLS certificate with the operating system's verifier, as a browser
      does, where BASS did not check at all: a station whose server leaves
      out an intermediate plays on Windows and macOS (the OS fetches it),
      and one with a self-signed, expired or wrong-name certificate fails
      to tune. On
      macOS, Kira reopens the output only when the old device disappears,
      so game sound stays on the device it opened on when the player
      switches outputs (BASS followed the system default; speech still
      does). On Linux the executable now links ALSA (`libasound.so.2`, via
      cpal), so a machine without it fails to start instead of running
      silent; the README names it. Hearken clamps a sound's volume at 1.0,
      and an engine band at full volume asks for up to about 1.06 (level
      times band weight times the gain walk), so the loudest band loses up
      to about 0.5 dB at the top settings.
- [ ] (Found along the way) Hearken follow-ups from the M6 review: poll the
      default output device on macOS and swap the backend when it changes;
      let the engine bands' gain go above 1.0 (or rescale them); run
      `ios-build.yml` on the ported tree; consider bundling `libasound` in
      the AppImage. The iOS `AVAudioSession` category is now set to
      Playback by the game (`ios/ff_lifecycle.m`) before Kira opens. Done
      2026-12-08 (player report, AppleVis): sounds did not come back after
      a phone call, because cpal resumes only an interruption with "should
      resume" and the device watcher's stall check had backed off to 16 s.
      The game's WakeAudio now calls Hearken's `wake_output` for the sound
      and the built-in voice, and a stream still silent at the next check
      is reopened. Waiting on an on-device check: a call answered at the
      wheel, one declined, and one with the game in the background.
- [ ] (Found along the way) Before release, run
      `test_hearken_music_never_loops_catalog_tracks` with `music.pak`
      present: no M6 run had the pack, so no shipped catalog track has been
      opened through Hearken yet (including whether any is HE-AAC or a
      tracker module).
- [ ] (Found along the way) Replace the other shrill short cues the way the
      toll sound was replaced on 2026-10-17 (ElevenLabs takes, owner picks
      by ear): lane drift (a pure 3 kHz beep), inspection warning (mostly
      above 2.6 kHz), turn left and right (1.5 kHz tones), and the scale
      and ramp-light green chirps (1.76 kHz).
- [x] Hearken milestone M6 (2026-10-17): every engine service under the
      game runs on Hearken. That is the speech sink stack, the event-voice
      pacer (the priority ladder stays in `ff-core`), sound, music and the
      radio, the key, controller and binding types, the single-instance
      guard and the held-key tracker. The game keeps its own state stack,
      menus, speech delivery, settings and logging, so nothing a player
      hears changed except the sound engine. Hearken's
      `docs/superpowers/notes/2026-10-17-freight-fate-on-hearken.md`
      records what moved, what stayed and why.
- [ ] Release prep for M6 (owner): push Hearken's branch and merge it to
      `main`, `cargo update -p hearken` so `Cargo.lock` pins that commit, a
      manual `rust.yml` run on Windows, Linux and macOS, the listening pass
      above, then the tag. Hearken is public (2026-10-17), so CI fetches it
      with no secret.
- [x] HE-AAC through the system decoder (2026-10-18, Hearken PR 5). The
      radio decodes AAC with Media Foundation on Windows and AudioToolbox
      on macOS, as BASS did, so AAC+ and HE-AAC v2 stations, HLS included,
      play at full bandwidth in stereo; Microsoft and Apple carry the
      patent licences, and the game ships no AAC decoder. Where the system
      decoder cannot open (Windows N without the Media Feature Pack),
      Symphonia plays the base layer as before. Linux stays on the base
      layer.
- [x] CI back on GitHub's hosted runners (owner, 2026-10-17: Blacksmith's
      paid minutes stay with the private repositories), with the nightly's
      tests beside its packaging rather than before it, and the Spanish keys
      help no longer the 2.5-minute tail of every test run.
- [x] Fragmented-MP4 (CMAF) HLS segments and `EXT-X-MEDIA` audio
      renditions in Hearken's radio (2026-10-17).
- [ ] (Optional) Moving the screens onto Hearken's own screen stack. It
      needs Hearken to grow the push-then-speak ordering, reveal sounds,
      the menu differences and the delivery hooks listed in the Hearken
      notes first, and it would rewrite most of the test suite.
- [ ] FF on a real Mac with Hearken: the macOS link (Prism frameworks and
      the clang runtime) is proved by the manual CI run, but VoiceOver and
      CoreAudio output need a person at a Mac.
- [x] Smaller updates (player reports, owner go-ahead 2026-10-18): every
      update downloaded the whole 531 MB archive, and 497 MB of it is
      `music.pak` (383 MB) and `channel3000.pak` (114 MB), byte for byte the
      same from 1.9-tester-20261014 to 20261017. The release carries no
      extra files for this: the updater (`updater::slim`, `zip_index`) reads
      the zip's index from its last bytes with HTTP range requests, compares
      the two packs' size and CRC-32 with the install's (`build_info.json`
      records them, so the check reads no pack when sizes agree), and then
      fetches only the byte ranges around them, about 35 MB, writing a new
      index so the result unpacks normally with every kept file's CRC-32
      checked. Any failure falls back to the full archive, and a Mac bundle
      gets the player's packs copied in before the swap. Linux tarballs and
      AppImages still download in full. The first update to carry this is
      itself full size.
      Superseded 2026-10-30 by the engine updater's file index, which
      covers every large file rather than the two packs.
- [x] Configurable GitHub update mirror (issue #449, owner go-ahead
      2026-10-22): Settings, Updates can route both release discovery and
      archive downloads through a player-supplied HTTPS prefix. It is off
      by default, ships with no mirror, leaves every other network feature
      direct, and keeps the release asset's SHA-256 check.
- [x] Release page trimmed (owner, 2026-10-18): each snapshot run deletes
      tester snapshot releases beyond the newest seven
      (`tools/prune_snapshots.py`); their tags stay, and stable and
      `nightly-*` bridge releases are never touched.

- [x] Low fuel warning could also fire when remaining range is shorter than
      the distance to the next fuel-capable stop (issue #272 shipped the
      once-per-threshold 15 percent cue first). Shipped for 1.9.4
      (2026-10-08): the range is the run's own miles per gallon (DERIVED:
      miles driven over gallons burned, once 15 miles and 2 gallons are in,
      held to 3 to 10; ASSUMED 6 before that), F speaks it, and a fuel range
      warning speaks once when it falls short of the next fuel stop this rig
      can use, or of the destination when none comes first.
- [x] Stops say whether they sell fuel (issue #272 follow-up, a truck
      parking lot named "The 115 Truck Stop" had no pumps). Truck stops,
      travel centers, fuel stations, service plazas and truck parking say
      Fuel or No fuel in the stop callout (terse keeps only No fuel), and
      one without pumps says No fuel here on arrival. Public rest areas,
      repair shops and weigh stations say nothing about fuel: nobody
      expects pumps there. The 15 percent low fuel warning names the next
      fuel stop this rig can use before the destination, or that there is
      none.

- [x] Toms River to Newark was labelled for the Garden State Parkway,
      which bans trucks over 10,000 lb north of Interchange 105, and after
      Parkway Interchange 98 it ran about 50 miles of state and US highways
      (NJ 138, NJ 34, NJ 18, US 9, US 1&9) beside I-195 and the Turnpike;
      a 102-inch truck may use those only to reach a terminal or the
      National Network directly (2026-10-06, a realism check). It now runs
      US 9, I-195 and the Turnpike from Interchange 7A to 13A; 66 paid
      miles became 85.
- [x] Thomas Edison sat on Toms River to Newark at mile 49.55, its place
      on the old line. It is a southbound plaza, so the service-plaza fix
      (#297) took it off this northbound leg, which now has no stops.
- [x] Toms River to Newark has no northbound Turnpike service plazas
      (Joyce Kilmer, Grover Cleveland) and no Turnpike toll event (the leg
      is flagged as a tollway with none). Fixed 2026-11-22 on
      `feat/career-2.0` (South Jersey roads): Joyce Kilmer and Grover
      Cleveland serve the northbound run, Molly Pitcher and Thomas Edison
      the southbound one, and the Turnpike ticket from 7A to 13A is charged
      at the exit booth each way.
- [ ] Toms River to Newark keeps its curated top-level two lanes per
      direction; the Turnpike's dual roadways from Interchange 6 to 14 carry
      more (the baked lane segments hold OSM's counts).

- [x] More music on the Terrestrial dial (owner, 2026-10-03, from player
      feedback): 156 commercial music stations in 35 states, each heard
      playing and naming itself from an open network before it went in.
- [ ] Transmitter coordinates for those 156; they sit at their city's
      centre for now, and their ranges are by class or estimated.
- [ ] Music stations for South Dakota and Maine, where none of the
      2026-10-03 candidates played.
- [ ] Daytime recheck of the stations silent on every night sample
      (KMSA, WMUC, WVOF and 25 imported); retire those still silent.
- [ ] Restore the 189 earlier-dropped imported stations that answered the
      2026-10-03 sweep; needs the importer's caches to rebuild.
- [ ] New station IDs for the 16 stations still without them, moved out
      of the gate by the owner 2026-10-02 for a post-launch build. Made in
      Suno that day, waiting on downloads (none left until October 21): a
      "Short Sung ID" per station, two takes each, plus two Speech-tab
      liners each; re-voice the liners with ElevenLabs after its
      October 6 reset if the Suno ones are not downloaded
      ([September 13](#september-13-driver-directory)).
- [x] A truck parked with the cab radio on stayed on the live drivers
      board all night: each new song counted as activity, so neither the
      game's half-hour idle sign-off nor the site's idle filter fired
      (2026-10-03, a driver at 0% for seven hours). Both now ignore the
      radio clause; the site half is on orinks-net branch
      claude/project-thread-ml6w19 awaiting deploy.
- [x] Discord status could freeze on a long session: the IPC crate never
      read Discord's reply to a status change, so replies piled up unread
      and a refused change went unnoticed. The game now reads each reply
      and reconnects on a refusal (2026-10-03). Whether the unread pile
      was what froze it is inferred, not reproduced.
- [ ] Simulated snow by region and month, not a hard Dec-Feb gate
      ([October 1](#october-1-seasons)).
- [x] Updater, issue 266: after "Restarting to finish the update" the window
      stays up, unpumped, while every service shuts down (bounded, but up to
      about twenty seconds), which macOS reports as not responding. Hide the
      window first, or pump events through the quit. Pumped through the quit
      (2026-10-03).
- [x] A tester snapshot re-cut the same day (the 2026-10-03 release
      candidate) kept that day's tag, so copies from the earlier run were
      told they were up to date. Builds now record their commit and the
      updater offers a same-tag rebuild on a different one (2026-10-03).
      Copies built before this have no commit and still wait for the
      next day's snapshot.
- [x] The nightly publishes a tester snapshot even when the day's commits
      changed nothing a player notices (1.9-tester-20261007, four hours
      after v1.9.3), and a 1.9.3 copy on the snapshot channel was offered
      it. The updater now skips a snapshot unless a stable release or a
      snapshot with real notes came out after the running copy, and the
      orinks.net downloads page hides such a snapshot (2026-10-07).
- [x] AG Now (owner request 2026-10-18): AG Now launches every session with
      `AGNOW=1` and updates the game with its own script, and it drops any
      program a game downloads into its own folder. With the variable set,
      the game makes no update check, startup or manual, and Settings hides
      the Updates category.
- [x] When the updater offers a tester on an older snapshot a quiet one
      because a stable release came out in between, What's new read "No
      user-facing changes", which is untrue for that player: they get the
      stable release's fixes. It now reads the notes of every release since
      that copy, newest first, each under its name (2026-10-07).
- [ ] Updater, issue 266: a stalled download now fails after sixty idle
      seconds, but its blocked read thread and socket linger until that read
      returns or the game quits. A per-read socket timeout would end both.
- [ ] Each chain-control state's own law on its signs and fines; every one
      reads Colorado's today ([October 1](#october-1-seasons)).
- [ ] Roadcheck on CVSA's announced dates under the live calendar
      ([October 1](#october-1-seasons)).
- [ ] Dawn and dusk from latitude and date, not fixed hours
      ([October 1](#october-1-seasons)).
- [ ] Trip weekday (weekend traffic, weekend scales) from the calendar
      clock ([October 1](#october-1-seasons)).
- [ ] Fewer simulated work zones in a snow-belt winter; deer strikes peaking
      in November; holiday billboard windows on the real holiday
      ([October 1](#october-1-seasons)).

- [x] A CDL suspended at speed (a second run off the road asleep, or the
      work-zone barrels) now ends the run on the shoulder the way a
      roadside stop does; Escape on a stop that pulled the CDL no longer
      drives on; a saved run on a pulled CDL closes out instead of resuming.
      Ported from 2.0's PR #261 (2026-09-30).
- [x] "Bobtail to a nearby city" is refused on a suspended or disqualified
      CDL, from the terminal and from an open bobtail menu, with the date
      the suspension ends. Ported from 2.0's PR #259 for 1.9.4
      (2026-10-08).
- [ ] Scale reminder state is one key and one age for the whole drive. Two
      open scales under about a mile apart would let the second reminder
      overwrite the first, and the first could be charged without its
      real-seconds grace. No leg has such a pair today (scan, 2026-10-08);
      keep the age per scale if one is ever added.
- [ ] A scale crossed during a frame the cab is busy (hazard, microsleep)
      is never judged at all: the check returns early and its previous
      position covers one frame. Lenient, not a charge (review, 2026-10-08).
- [ ] Placed attraction billboards speak in one direction only since
      2026-09-30; the other side hears the random pool. Signs standing at
      their attraction could be marked `both`, and the rest need copy
      written from the other side ([1.9 in flight](#19-in-flight-ships-from-dev-and-main)).
- [x] Some legs disagreed with their own geometry (billboard audit,
      2026-09-30, and the 2026-10-01 billboard passes, REVIEW-east-south and
      REVIEW-midwest). Fixed 2026-10-01: the Buffalo and Rochester to New
      York City Thruway legs, Dallas to St. Louis (I-44 via Tulsa and
      Joplin), Washington to Charlottesville, Harrisburg to Wilmington,
      Norfolk to Petersburg, Green Bay to Grand Rapids and Binghamton to Utica
      were rerouted onto their roads and rebuilt; the Florida Keys markers
      were placed from their coordinates; Indianapolis to Nashville's
      Kentucky exits were rebuilt; every river callout was placed on its
      crossing of the leg's geometry; and state lines across the world were
      re-derived from OpenStreetMap state boundaries.
- [x] Legs off their own geometry: Sacramento and San Francisco to Portland,
      Duluth to Fargo, Hibbing to Minneapolis, Norfolk and Virginia Beach to
      Raleigh, Burlington to Albany, Clarksville to Huntsville, Washington to
      Philadelphia and Charlotte to Lumberton were rerouted onto their
      labelled roads; the other eight kept their road and had route points
      and checkpoints rebuilt on it. Durango to Moab now runs US 160, US 491
      and US 191 through Cortez and Monticello. Every leg's route points now
      lie within 10 miles of its geometry and its checkpoints within 3.
- [x] Checkpoints announced in the wrong state: Tallapoosa (Georgia),
      Oldtown (Maryland), Dakota (Minnesota), South Point (Ohio) and Hope
      Valley (Rhode Island) replace the misplaced towns, and the rerouted
      legs' checkpoints follow their new roads. State lines come from
      OpenStreetMap state boundaries.
- [x] River callouts: 2,880 callouts across 1,070 legs now sit on the road's
      crossing of the named water, and 240 that named water the road never
      crosses were removed.
- [x] Dallas to St. Louis sleep stops were never missing: the planner read
      each leg's stop miles as route miles and did not turn them around on
      reversed legs. The chain's largest gap between curated sleep stops is
      now 178.8 miles.
- [x] The USS Alabama now has signs on I-10 in both directions and Madison,
      Georgia on I-20 in both directions; the US 45 and US 129 signs stay.
- [x] Billboards stay silent on Washington's scenic system (I-90 Issaquah
      to Thorp, US 195, US 101 around the Olympic Peninsula) and Colorado's
      scenic and historic byways, in both directions.
- [ ] Interchange connector arcs have no curvature in the lane model; with
      lane keeping and curve assistance both off their lean asks for
      steering the lane cannot answer ([1.9 in flight](#19-in-flight-ships-from-dev-and-main)).
- [x] Player builds carried the agent server: `freightfate --agent-server
      --online` copied the driver's identity into a session with cloud
      backups on, where `scenario` sets any level, money or credentials. It
      is the `agent-server` Cargo feature now, and `tools/build_release.py`
      builds without it (2026-09-25).
- [x] A source build still has the agent server, so `--online` is gone: no
      agent session reaches production. Site checks use `--staging`, its
      own driver on the staging backend (dev.orinks.net until 2026-10-02, the
      orinks-net `dev` preview since), connected once by the owner, with no
      identity copied from the real saves (2026-09-25).
- [ ] The site cannot tell an invented career from an earned one. Anyone
      who builds from source can set their own money or level before a
      backup, agent or not, and every client-side mark can be edited out.
      The check has to live in the cloud validator: earnings against the
      miles, hours and deliveries that paid them; level and experience
      against deliveries; credentials against their level gates and the
      clock. Calibrate against real backups, then mark rather than refuse
      (owner, 2026-09-25).
- [x] Trucks stop for customs at the Alcan / Beaver Creek ports of entry and
      southbound at Blaine; driving past the booth brings a penalty.
- [ ] Posted speed profiles on the BC Alaska Highway south of Fort Nelson
      still use placeholders.
- [ ] CBSA commercial hours at Beaver Creek remain unverified and are not
      modeled.
- [x] Adaptive cruise lost its set speed at every pickup since the stopping
      assist started holding at pickup gates (2026-09-20): the hold, and the
      parking brake the gate asks for, ended the session instead of pausing
      it for the departure (tester report, fixed 2026-09-28).
- [x] What a driver did at a stop lived on the stop's menu, so leaving it and
      pressing T again forgot the fuel that made the shower free, the weigh
      station check-in, and the CAT Scale reweigh price. It lives on the
      drive now (tester report, fixed 2026-09-28).
- [x] The load report named fuel idled during check-in as if the engine ran
      through the load; it says the idling came before the shutdown now
      (tester report, fixed 2026-09-28).
- [x] A shipper or receiver screen replaces the drive, which silenced the
      engine loop: a running engine idled in silence and "Shut down the
      engine" made no sound. Both screens bring the idle back (2026-09-28).
- [x] Loyalty shower credits and points were spent and bought nothing; they
      make the shower free at a stop that sells one now. Stop-visit memory
      is saved with the drive (2026-09-28).
- [x] Manual downshifts with the clutch held match revs like the automatic
      (tester request, 2026-09-28).
- [x] Company drivers no longer see the truck dealer, upgrades, trucks,
      trailer programs or tire choice (owner, 2026-09-28).
- [ ] The loyalty parking, food and laundry rewards were hidden because
      nothing in the game charges for what they discount. Wire each to a
      real price, or drop them from the loyalty model (2026-09-28).
- [x] Rest-stop waits (break, food, walk-around, shop work) burn no idle
      fuel with the engine running, while the pickup and the dock do. Burned
      in `advance_rest_clock` now, and the dock's own charge is gone
      (2026-09-28).
- [x] The manual-transmission pay bonus reads the mode only at the gate, so
      a run driven on automatic is paid it after one switch. A per-run
      `drove_automatic` flag, kept in the save, withholds it now (2026-09-28).
- [x] Sweep of shipped 1.9 features (2026-09-28): ticket reputation written
      from the shown standing, record-hold dates naming the oldest entry
      instead of the day the hold lifts, relayed deadlines padded with the
      deadhead, failed log checks counted as passed inspections, courses
      off the hours clock, the paused-cruise dial pointing at the off key,
      Synthesized fades unannounced, a Roadhouse piece lost to its stand-in,
      pause sub-screens signing the driver off the board, ramp-end controls
      seeded from a leg-local mile, work zones raising low limits, descent
      control lost after an off-and-on, straighten inert on partial. Manual
      stalls under braking and leaving an open scale settled by owner ruling.
- [x] Release-candidate sweep of the 190 commits since main (2026-09-28),
      each finding checked by two reviewers: a scale checked in at the taper
      charged later as bypassed, a yard spare wiping a wrecked load, the
      manual stall line shifting up into a second stall, cruise's snub held
      under a manual's clutch,
      the exit hold passing a lower limit, a cancelled destination exit never
      retaken, the sleep preview promising a full reset, Back at a closed
      scale running an inspection, the lane guide tone lost after pause,
      route calls dropped behind a hand-back, live closures matched 25 miles
      apart, read under the start state and applied to both carriageways,
      Virginia and Montana rural rows baked with the car limit, and a dozen
      spoken lines naming the wrong key or saying something untrue.
- [ ] Predictive cruise's build-up for a climb is clamped only to the
      posted cap, so it can bank a few miles an hour past a bend's number or
      a hill's safe descent speed. Clamping it to those too (2026-09-28)
      made the bend sweep hear "too fast" on I-80 Donner with a half-full
      tank under cruise, so it was backed out; find why a lower build-up
      lands the tank's surge on that bend before clamping again.
- [x] Dispatch trust's spoken band and its effects read different inputs:
      the line used the worst of service, licence, record and debt, while
      the board, refusals and load choice read reputation alone. All three
      follow the spoken band now (owner ruling, 2026-09-28).
- [x] Three prompts still name default keys a player can move: "Hold Right"
      and "Tap Right" on the exit approach, and the one-time "Hours of
      service moved to Alt A, Alt S, and Alt D" notice. All three read the
      bindings now (2026-09-28).
- [x] The blinker recording was 1.6 s of clicks that the game could only
      restart on its next 0.9 s beat, so every fourth click landed about
      0.1 s late. `vehicle/turn_signal` is now one flasher cycle (tick, then
      tock 0.45 s later, 0.7 s long) rendered with genny from
      `sound-test/turn_signal.json`, and the steering cue and a canceled
      exit blinker end on a new stalk click, `vehicle/turn_signal_off`,
      where the steering cue used to borrow the signal tone (owner's pick by
      ear, 2026-09-29).
- [x] Freight Fate builds for iPhone and iPad: the same Rust game, speech
      through Prism's VoiceOver backend, controllers through SDL, touch and
      VoiceOver gestures as key presses, and F2 or a three-finger tap for a
      spoken list of driving commands. `tools/build_ios.py` packages it;
      `docs/ios/README.md` has the gestures (2026-09-29).
- [x] iOS 27 launch: the app declares a scene lifecycle and puts SDL2's
      windows on its window scene, since iOS 27 stops an app built with its
      SDK at launch without one (2026-10-22). Moving to SDL3, which has
      scene support of its own, would retire the shim.
- [x] iOS VoiceOver responsiveness: the game loop waits out each frame in
      the main run loop instead of asleep, so VoiceOver's questions about the
      touch surface are answered at once and a menu swipe no longer beeps
      and speaks about 250 ms late (verified on an iPhone 18 Pro, iOS 27.2,
      2026-10-30).
- [x] iOS field review: VoiceOver uses the native field, named for its purpose, to
      review and edit at the cursor without submitting. The Freight Fate
      control is absent while the native field is open.
- [x] First-day briefing cues on iOS and Android name Back and the two-finger
      scrub, then point to Quit to main menu after returning to the terminal.
- [x] iOS sideload packaging: `cargo tools build-ios --sideload` builds a device
      IPA without an Apple certificate or provisioning profile, ready for
      re-signing in a sideloading tool; the signed `--device --ipa` path is
      documented too (2026-10-08).
- [x] iOS driving gestures run commands directly and can be rebound in
      Settings, Gameplay, Controls, Touch gestures: a second finger while holding a
      pedal (cruise, shifts, parking brake, engine), plus tap for speed,
      swipes for the cruise target, magic tap to pause (2026-09-29).
- [x] iOS wheel fixes, step 1 of the iPhone gesture plan (2026-11-16):
      every screen reports a touch mode (`TouchMode` in `ff-core`) and one
      route table maps each gesture per mode, so a Driving School lesson is
      the wheel too. With cruise off, flick up turns cruise on and flick
      down does nothing; a two-finger turn left stops the engine only under
      `touch_parking_brake_mph`; double tap answers the road (`RoadOffer`:
      exit, pull-over, arrival); two-finger tap stops speech everywhere and
      the Status menu is the first row of the three-finger tap list; exit
      prompts on touch say "Double tap to signal", and the exit hint follows
      the device mid-drive. The agent server's
      `gesture` tool sends gestures by name, and `status` reports the touch
      mode and road offer. Nothing was tried on a phone.
- [x] iOS menus like VoiceOver, step 2 of the iPhone gesture plan
      (2026-11-16): in a menu, flick right and left move and flick up and
      down change a value (VoiceOver's adjustable swipes still move, for
      direct touch off); a tap reads the focused row again; the two-finger
      double tap resumes from the pause menu and does nothing in other menus
      or name fields; a tap, magic tap and the message flicks no longer type
      into a name field; a three-finger tap reads the route picker's weather;
      the three-finger hold is gone; the touch surface recognises the
      two-finger scrub itself, and the message flicks wait for it to fail.
      Menu help, row help and prompts that named keys have touch sentences
      (`MenuCore::with_touch_help`, `MenuItem::touch_help`), picked when
      spoken. The scrub and the message flicks after it are untested on a
      phone.
- [x] iOS driving command list in groups and a touch clutch, step 3 of the
      iPhone gesture plan (2026-11-16): F2, the controller's Driving commands
      row and the three-finger tap open the same eleven-row list in a fixed
      order, Status menu first, with seven groups that open in place and
      return to their own row. Radio volume and Radio category change in
      place. A manual shift asked for by touch works the clutch itself
      (`ff_core::sim::touch_clutch::TouchClutch`, reported by `status`), and
      the touch engine start after a stall in gear takes neutral first.
      Nothing was tried on a phone.
- [x] iOS prompts at the wheel, step 4 of the iPhone gesture plan
      (2026-11-16): every driving, rest and stop prompt that named a control
      has its own touch sentence ("Turn two fingers right to restart.",
      "Double tap to signal, then stop on the shoulder."), picked when the
      line is built; the parking brake prompts say gas releases it; a
      command with no gesture is named by its group on the three-finger tap
      list (`GameContext::touch_instruction`). The brake-hold tap and double
      tap default to Nothing. Driving School lessons and the How to play
      pages keep their wording. Nothing was tried on a phone.
- [x] iOS manual drops to neutral, step 5 of the iPhone gesture plan
      (2026-11-17): on touch, where a manual in fourth or taller would lug
      toward a stall, the gearbox takes neutral, brake or no brake
      (`TruckState::lug_to_neutral`, `TouchClutch::Neutral` in `status`),
      and says "Neutral." with the gear sentence until three touch shifts
      out of neutral retire it; a touch flick up from neutral takes the
      lowest gear the road speed does not over-rev. Keyboard and controller
      manuals still stall at the lift and take first. Nothing was tried on a
      phone.
- [x] iOS swipe length, step 6 of the iPhone gesture plan (2026-11-17):
      while Practice gestures is open, the touch surface reports how far
      each one-finger hold travelled as it lifts, and practice reads a swipe
      down's length with where the deep swipe starts ("Length 64. The deep
      swipe starts at 90.", "Deep swipe. Length 112."). Touch gestures has a
      "Deep swipe starts at" row, 60 to 180 points in tens; the settings
      file keeps `touch_deep_swipe_factor`. Nothing was tried on a phone.
- [x] A cloud run can play as an iPhone (2026-11-22, the iPhone whole-game
      pass, task 1): "this is a phone" is a run-time fact
      (`freight_fate::device`), and the agent server's `scenario` takes
      `phone: true`, so the phone's menus, rows and help can be walked
      where no phone build compiles. The input prompts name (keyboard,
      controller or touch) is one machine, `ff_core::input_device`, and
      `status` reports it on an INPUT line. The walk's findings are in the
      project's `ios-ui-pass/findings.md`.
- [x] iPhone tilt steering (2026-11-22, the whole-game iPhone pass):
      Touch gestures has a Tilt steering switch, off by default, and a "Tilt
      for full steering" row (15 to 45 degrees in fives, 30 by default).
      On, tilting the phone steers where the controller's left stick does:
      one lane per tilt past half way with lane keeping on full, in
      proportion with it off or partial, with a 4 degree dead zone. Level is
      the pose when the drive starts or resumes, or when "Set tilt level"
      (Truck group of the driving command list, any gesture slot) asks. The
      screen stops rotating at the wheel while it is on. The accelerometer
      comes through SDL's sensor API on iPhone and Android; the decisions
      are two `ff-core` machines (`sim::tilt_steering`, `sim::lane_push`),
      and the agent server's `tilt` tool stands in for the sensor. Driven
      by agent only; nothing was tried on a phone.
- [x] Tilt dead zone and a steeper full tilt (2026-11-25, a player's
      request): Touch gestures has a "Tilt dead zone" row under "Tilt for
      full steering" (2 to 12 degrees in twos, 4 by default), and full
      steering now goes to 60 degrees; the defaults stay 30 and 4. A
      player who cannot hold the phone steady found that at 30 a slight
      movement changed lanes. Driven on a Pixel 10 Pro: at 60 with a dead
      zone of 12 the truck changed lanes only on purpose. The phone help's
      Steering and curves page says which rows to raise.
- [x] Settings, Online and the name field on a phone (2026-11-22, the
      whole-game iPhone pass, brief 5): Controls lists the keyboard rows
      only while a hardware keyboard is connected and the controller rows
      only while a controller is (the Controller row stays while support is
      off), puts Touch gestures first, and follows a keyboard or pad coming
      and going with the focused row kept. Online has no Discord row on a
      phone. Settings help that named keys has a touch sentence; help on a
      phone says "this device", not "computer", and leaves out version 1.8
      and the update channel. The Touch gestures command picker uses the
      driving command list's groups, and its gesture rows share the
      screen's help. Help in a name field reads its opening line again.
      Driven by agent only; nothing was tried on a phone.
- [ ] (Found along the way) A controller on a phone: the Controls rows
      that need one could not be staged through the agent server, which
      has no controller; a test covers them. Worth one pass with a real
      pad on an iPhone.
- [ ] (Found along the way) Tilt steering on a real iPhone: which way is
      left, whether 30 degrees feels right, whether the screen stays put at
      the wheel and turns again in menus (the lock goes through SDL's
      orientation hint and `ios/ff_orientation.m`), and tilt with VoiceOver
      on.
- [x] Tilt steering on Android (2026-11-24): SDL's sensor module is built
      again (a stand-in header replaces the `ALooper_pollAll` that NDK r27
      and later refuse), and the activity holds the screen's orientation
      while tilt is at the wheel, putting back SDL's request when it ends
      (SDL reads its orientation hint only when the window is made). Driven
      on a Pixel 10 Pro: it steers the right way and the screen stays put
      during the drive.
- [x] Second layer bumper (2026-11-18, a player's request): Settings,
      Gameplay, Controls swaps the bumpers, so the left bumper holds the
      second layer and the right bumper is the clutch. The pad's presses
      are swapped as they arrive, each keeping its role until released, and
      the game's own control names and fixed instructions name the swapped
      bumpers (`controller::bumpers`); finished lines, and the names in
      them, are never rewritten. With the default layout every line keeps
      its translation.
- [x] (Found along the way) Translate the swapped bumper lines: with
      Second layer bumper on left, the instructions that name a bumper are
      new catalog entries (some in `lang/extra.pot`), spoken in English
      until each language translates them. All 11 languages have them
      (checked 2026-12-11).
- [x] (Found along the way) iPhone gesture plan step 7: the gesture
      recogniser moved into `ff-core` (`ff_core::touch`), and iPhone and
      iPad can read raw fingers with it, the one Android uses, behind the
      last row of Touch gestures, "New gesture reading", off by default
      (2026-11-22). The agent server's `fingers` tool drives it, and the
      differences found against `ff_touch.m` are in `docs/ios/README.md`.
- [ ] (Found along the way) Once Orinks has played New gesture reading on
      a phone: delete the native recognisers in `ff_touch.m` and the row,
      so both phones read gestures one way.
- [ ] (Found along the way) The default deep swipe still waits on swipe
      lengths measured on a phone (Practice gestures reads them).
- [x] Freight Fate builds for Android phones, Android 14 or newer
      (2026-11-18): the same Rust game under SDL2's Android backend, speech
      through Prism's Android text to speech, and the iPhone's gestures
      recognised from SDL's finger events with the same settings and
      haptics. `cargo tools build-android` packages a signed APK without
      Gradle; `docs/android/README.md` has the rest. TalkBack has to be
      suspended while playing (Android has no direct touch), and the game says
      so through TalkBack. Settings, Speech browses voices by engine, then
      language, then voice. Played on one phone: menus, speech, sound and
      music, a delivery, cloud restore and the orinks.net link.
- [ ] (Found along the way) Android: the game compiles its own copy of
      Prism's Android text to speech voice, which centres rate and pitch on
      the voice's normal values (Prism 0.1.6's 50% pitch spoke at 2.1 times
      normal) and lists every installed engine's voices. Drop the copy once
      Prism does both; the build refuses a Prism whose file has changed.
- [ ] (Found along the way) Android controllers (a DualSense Edge, 2026-11-18):
      menus, driving and rumble work over USB and Bluetooth.
      SDL 2.26's HIDAPI manager registered its receivers without the
      exported flag and asked for USB permission with an implicit mutable
      PendingIntent, both refused by Android 14, so HIDAPI was off; the game
      now compiles a corrected copy (`crates/freight-fate-android/sdl`).
      SDL 2.26 cannot rumble a Bluetooth controller on Android, so the game
      rumbles it through Android's VibratorManager, on every connected
      controller with motors.
- [x] (Found along the way) Android: a DualSense on a USB cable is also a
      four-channel sound card (headphones on the first two, the haptic
      motors on the last two), and Android copied mono speech into all
      four, so the motors buzzed under every line. While a controller's
      sound output is connected, each line is now synthesized and streamed
      to an `AudioTrack` on the controller, the voice in the front pair and
      silence in the motor pair (`SpeechRoute`, from the file-and-AudioTrack
      idea in review of PR 672). Stereo game sound never reached the
      motors. Played on a Pixel 10 Pro with a DualSense Edge, 2026-11-18:
      a whole trip on the cable with no buzz; where each line played is
      logged to `logs/speech-route.log`.
- [ ] (Found along the way) Android: Settings has no Problem reports
      category. The iPhone has one now; Android keeps it off until a
      report has been sent from a phone and the log screen suits a log in
      the app's private storage.
- [x] The background saves the drive for a possible OS exit (iPhone,
      2026-11-22). Leaving pauses the drive on Android; on iPhone and
      iPad a call, an alarm or headphones out still pause the drive.
- [ ] (Found along the way) Android: the same save is in, but SDL2 holds
      the game's thread while Android has it paused (its block-on-pause
      default), so the four app events
      reach the loop only on the way back, after the moment Android could
      have ended the app. A real save on pause needs SDL's event filter
      (which runs on Android's own thread) to hand the save to the loop and
      wait for it, within Android's limit.
- [ ] (Found along the way) Android: the TalkBack reminder is English only;
      it is sent from the activity, outside the game's translations.
- [ ] (Found along the way) Android: strokes that start at a screen edge
      can be taken by the system's back and home gestures. The activity
      could exclude the side edges (`setSystemGestureExclusionRects`); the
      home gesture cannot be excluded.
- [ ] (Found along the way) Android: the orinks.net sign-in is an
      owner-only file in the app's private storage, since the `keyring`
      crate has no Android backend (its in-memory fallback forgot the
      sign-in at every launch). Android Keystore encryption would be
      stronger. HTTPS checks certificates against the bundled WebPKI roots,
      not the phone's store, because the platform verifier needs extra
      Android setup.
- [ ] (Found along the way) Android: only 64-bit ARM is built; 32-bit
      phones and x86 Chromebooks are untried.
- [ ] (Found along the way) Cleanup: menu intro help is spoken only when a
      menu has no rows, and on job and stop details, which lead with it. The
      help key and gesture keep reading the row's own help. The keyboard
      intro strings that are never spoken can be deleted; touch ones were
      added only where they are heard.
- [ ] (Found along the way) Keys on menu screens no gesture reaches: the
      message category jumps ([ and ]), the first and last message (Control
      Comma and Period), copying the message in review (Control C), and
      first-letter jumps.
- [ ] (Found along the way) Touch prompt rewrite: the parking brake prompts
      name the brake-hold tap, though gas already releases the brake and a
      deep swipe at a stop sets it. Once the prompts say so, the brake-hold
      tap and double tap can default to nothing.
- [ ] (Found along the way) The iOS second-finger gestures (hold a pedal,
      then tap, double tap or swipe with another finger) need a pass on real
      hardware: the Simulator's touch replay lifts both fingers together, so
      cruise, engine and parking brake from a held pedal are covered only by
      the headless tests.
- [ ] (Found along the way) Hearken's 3 s speech health check re-acquires
      the backend it already holds (`Speech::refresh` in
      `hearken-speech` runs `pick_backend_gated`, which acquires every
      candidate it tries). On Apple platforms that rebuilds
      AVSpeechSynthesizer and re-posts VoiceOver's screen-changed
      notification every interval. Its same-voice check also compares
      display names, and Prism's VoiceOver registers as "VoiceOver" but
      answers "VoiceOver (iOS)", so on iOS the main voice reads as switched
      every refresh. The fix belongs in Hearken: pick by registry id and keep
      the held instance while it is still usable, and stop re-trying an
      event voice whose name is not in the registry (the periodic "SAPI not
      available" log on iOS). PR 339 carried this for the pre-Hearken speech
      module; it could not land here once speech moved (2026-10-20).
- [ ] iOS runs from TestFlight on a real iPhone (2026-10-03) but still
      needs a real controller, Hearken sound on hardware (no iOS build of
      the Hearken-based tree has run yet; the audio session category is
      Playback since 2026-11-22 and wants the silent switch tried on a
      device), and VoiceOver's scrub and
      on-screen-keyboard typing on hardware. For the App Store: a privacy
      manifest, and a title screen or review note for the blank game screen.
- [x] Gear skipping follows the load (player report, 2026-10-13): the
      automatic skips a gear when the one two up still pulls the load, so
      an empty or part-loaded truck skips more and a full one takes every
      gear. A gentle launch in third no longer drops to second.
- [ ] (Found along the way) From 1.9.5 to the 2.0 nightlies: the 1.9.6
      list, the switch rule and the one-channel rule, agreed by the owner
      2026-10-26 ([October 26](#october-26-the-road-to-the-20-nightlies-found-along-the-way)).
      The 1.9.7 gate and what stands before the 2.0 beta, 2026-11-14
      ([November 14](#november-14-the-road-to-197-and-the-20-beta-found-along-the-way)).
- [ ] (Found along the way) The speed keeper trails a posted drop on a
      street: 38 in a 30 on North Arnold Boulevard before "easing to 30"
      (Abilene departure drive, 2026-10-26).
- [ ] (Found along the way) Damage climbs with nothing said until the 50
      and 75 percent lines: a no-assists drive reached 76 percent with no
      impact sound and no line between (Abilene departure drive,
      2026-10-26).
- [ ] (Found along the way) A 70 mile-an-hour posting is announced as
      coming up on a city boulevard beside the Abilene yard; the arterial's
      rural limit reaches into town (Abilene departure drive, 2026-10-26).
- [ ] (Found along the way) "Going around the block" is the whole price of
      a missed street turn: about four game minutes, no horn, no curb, no
      traffic. Carried into the 2.0 streets plan as the turn judge.

### Release gate record

What closed on the way to 1.9.0, and the owner decisions still pending. The
open items are in the [release gate](#release-gate-190). The
[detailed backlog](docs/roadmap-details.md) retains the supporting notes and
[completed gate work](docs/roadmap-details.md#completed-19-release-gate-work).

#### Release cutover checklist

The two cutover steps still open, the radio stream sweep and the tag push,
are in the [release gate](#release-gate-190).

- [x] Revert-the-revert on dev for the driving-assists withdrawal
      (2026-09-20, `d00faad1`), and public career selection the same
      way (`2b5cba9f`) now that its server side is on production.
      Both resolved toward feat/career-1.9.
- [x] The invariants-export regen against PRODUCTION (2026-09-20). It
      turned out none was owed: `ff-invariants --check` against the
      merged tree matches the file already on the staging line byte for
      byte, so the dev->main promotion carried the correct export
      (sourceSaveVersion 5 to 11, 60 achievements to 181, 9 levels to
      30, 2 trucks to 35). Verified by running the export and diffing
      it, not by assuming.
- [x] The cutover replay (2026-09-20) -- by differential, not by sample.
      Production reads were unavailable, so instead: every membership
      check in the new validator is LOOSER than production's (city,
      trucks, upgrades, achievements, market keys all went from "must be
      in the known set" to a shape check; `exactFields` now tolerates
      unknown keys; the money floor widened; the accepted version range
      widened from 4..5 to 4..11). The only added check is gated on five
      fields no 1.8 build writes, so it cannot fire on an existing save.
      The freshly-played-career half is covered better than a replay
      would: staging has run this exact validator against real 1.9
      careers for weeks.
- [x] Flip `DEFAULT_BASE_URL` back to production and drop the
      2026-08-staging key (2026-09-20). `tools/build_release.py`'s
      music-pack URL moved off the staging host in the same change --
      the `/downloads/music.pak` route ships on production now.
- [x] Convex deployed to production before any 1.9 build ships
      (2026-09-20, orinks-net `c3da9bc`), verified server-side: the
      driver directory answers with 164 public profiles rather than
      Vercel's green status. This nearly did not happen -- the staging
      rework left the Vercel build deploying a backend only on `dev`,
      so `main` would have shipped the new site against production's old
      Convex functions. Fixed in orinks-net `9925714` first.
- [x] The place-callouts ladder is on dev (`e340995e`): `place_callouts`
      is off, sparse or all, sparse by default, and split from the
      sitting-budget chatter.
- [x] **The 1.9 stable-release path is written; pushing a `v*.*.*` tag
      cuts the release** (`9bbe8f12`). The tag push drops `--prerelease`,
      takes the version and tag from the tag, and writes the notes with
      `tools/release_notes.py stable`; CI never creates, moves or deletes a
      stable tag. `main`'s copy of `build-career-1.9.yml` matches `dev`'s.
      OWNER RULING 2026-09-20: 1.8 gets
      no further releases of any kind, and the next stable is 1.9. So
      `build.yml` was deleted rather than retired in stages -- it built
      the Python game (no `rustup` step, no `fetch_bass.py`, and
      `tools/build_release.py` runs its Python mode unless given
      `--rust`), and with 1.8 closed it had no job on either trigger: its
      nightly could not succeed against a Rust `dev`, and its tag trigger
      would have handed a `v1.9.0` to Nuitka. `build-career-1.9.yml` is
      the only workflow that builds the game now.
      * [x] Also freed by the ruling, and DONE in the Python sunset
        (2026-09-21): `tools/build_release.py`'s Python/Nuitka mode,
        `tools/build_appimage.py`'s Python path and their tests are
        deleted. The Rust build is the only one; `--rust` is still
        accepted and does nothing.
- [x] The release candidate reaches 1.8 developer-snapshot players
      (2026-09-28). Their updater reads only `nightly-YYYYMMDD` prereleases
      among the 20 newest releases, and a `-macos.zip` asset, so it had
      offered them nothing since 2026-08-29. Dispatching the snapshot
      workflow with `release_candidate` also publishes the build as
      `nightly-YYYYMMDD` with a `-macos.zip` copy of the Apple Silicon app.
      Rehearsed on Windows: the 1.8 apply script's copy over a 1.8 nightly
      install leaves 1.8's Python files beside the new ones, and 1.9 boots
      from that folder with the 1.8 settings. Stable notes are bounded now:
      the Unreleased block alone was 153,255 characters, past the tag
      build's 120,000 check, so `v1.9.0` would have failed after building.
- [x] The owner voice pass over seven achievement titles (2026-09-22).
      The category-description cut landed and the owner accepted all
      seven titles as-is. The physical-Mac VoiceOver listening pass was
      DROPPED as a release gate (2026-09-20, owner): there is no physical
      Mac to test on. Prism reaches VoiceOver the same way it reaches
      every other reader, and the native runner boots the packaged app
      before it ships, so that sub-gate could never have been cleared
      here anyway. Revive the Mac listen only if a Mac tester appears.
- [x] The Unreleased block is ready to cut stable notes from
      (2026-09-20). The four tester-line bullets are gone: the staging
      orinks.net copy, the Update channel developer-snapshots row, and
      the "1.9 updates look for tester builds" fix were dropped outright,
      and the "tester snapshots are ready to play" bullet was reworded
      rather than dropped -- it carried the only statement anywhere in
      the block that Intel Macs are unsupported. The two Linux bullets
      say "the release" instead of "each snapshot" for the same reason.
      * Both pairs settled from the code, not by preference. Curve speed
        assistance: `driving_updates/lanes.rs` raises the engine brake
        only where `retarder_warranted()` says the drums cannot hold the
        hill, so the "engine brake first" Added bullet described
        behaviour that was later corrected and is now one bullet saying
        engine brake on a steep downgrade, service brakes elsewhere.
      * The dispatch cap: nothing in `models/jobs/board.rs` filters on
        gross weight, cargo reaches 25 tons, and the board's own readout
        can say "over the gross-weight limit with current fuel" -- so
        "dispatched loads stay at or under 80,000 pounds" was false. It
        now says the board weighs each load against the limit and that
        fuel counts toward it, which agrees with the fuel bullet instead
        of contradicting it.
      * The third, the Learn game sounds collision entry explaining
        itself by the retired terse mode, was SETTLED earlier the same
        day: four entries named terse, and the rung table says a
        confirmation and a bend advisory only become a sound at Urgent
        only, so all four say Urgent only now.

- [x] Mac installs are offered the stable release (2026-10-03). Every
      stable updater on a Mac, 1.8.8.1's and 1.9's, picks the archive ending
      `-macos.zip`, and the stable step published only `-macos-arm64.zip`;
      it now publishes both, as the release-candidate bridge does. Stable
      notes open with Compatibility, which says 1.8 careers do not carry
      over.

- [x] The stable 1.9.0 notes are a curated summary (2026-10-04). The
      `## 1.9.0` block holds Compatibility, Highlights, New features, Fixes
      and Changes; the tag build publishes it whole to the GitHub release,
      which the downloads page on orinks.net and every updater read, and
      ends it with a link to the full changelog at the tag. The ~1,100
      snapshot bullets moved under `## 1.9.0 complete change list`, which
      nightlies stop reading once the `v1.9.0` tag exists.

- [x] The Mac app is Developer ID signed and notarized (2026-10-03). The
      macOS job imports Joshua Tubbs's Developer ID Application certificate
      into a throwaway keychain, signs each bundled library and then the app
      under the hardened runtime, and notarizes and staples it with the App
      Store Connect key before archiving; a stable build without the signing
      secrets fails. Players no longer need Open Anyway. TestFlight for the
      iOS port can reuse the same App Store Connect key.

#### Player-impacting release blockers

These items are part of the release-gate sweep:

- [x] Lane centering assist retired (2026-09-16): the settings row and
      preset writes are gone; lane keeping full already holds center.
- [x] Signal running is dice and tickets (2026-09-12): the crossroad's
      seeded traffic decides whether a blown red or stop sign meets nothing,
      a horn, a clip or a heavy broadside, and a flat seeded roll draws the
      red-light or stop-sign citation on the chain-law checkpoint rails.
- [x] The 2026-08-13 Dropbox tester findings are triaged (2026-09-01),
      and the line calling them untriaged was stale. Two of the three
      are settled: the doubled "middle lane" went with
      `MAX_DRIVABLE_LANES`, and the one-lane passing cop is fixed. One
      leftover is NOT a release blocker and lives in the detailed
      backlog: enforcement and passing-cop sounds cut the in-cab radio,
      a game-SFX-over-radio mix issue. The far-right lane of a
      five-lane road stays unreachable by design.
- [x] Cruise switches its traffic focus on the actual held-wheel lane
      crossing, keeping the origin lane until then and protecting traffic in
      the lane entered.
- [x] Braking estimates share the live brake-force calculation. Generic
      hazard warnings retain service-braking and reaction time; emergency
      braking has its own stopping estimate.

- [x] Testers hear sounds quieter at the quiet speech rung. CLOSED: the
      Aug 19 earcon duck covered say_event; the main say path (cruise/stop
      confirmations) now ducks the bed the same way when game sounds step
      back for speech is on. The cue levels were never low; the unducked
      road bed was masking them.
- [x] Departing straight into a hazard at route mile zero -- DONE,
      CLOSED 2026-09-22 at the current `origin/dev` tip (`e2d27d5b`),
      closing the 1.9 release gate at current tip coverage. The real-zone
      floor and the merge-free opening miles landed 2026-08-16. The Sep 16-17
      ship-line history already on `dev` includes `2cbd19ed`, `a378909c`,
      `fdcbe821`, `ba06486f`, later `4d2150cb` (2,416/5,037, about 48%),
      and `5f26a6d8`, among the follow-ups. At this tip,
      `data/facility_approaches.json` has 2,456 / 4,271 `turn_level`
      approaches (57.5%); its `generated.merge` metadata is dated 2026-09-20,
      and the all-49-state batch is present. This closes the gate at the
      documented coverage; it does not claim turn geometry for every facility.
      Builder side landed 2026-09-16: the turn-level route pass now takes
      cold storage, food processors, grocery DCs, grain elevators and ports,
      and a state batch merges into the checked-in file instead of
      rebuilding it (a prior chain is never demoted, untried facilities
      keep their rows). A 24-state Geofabrik route sweep on 2026-09-16
      raised the file from 1,415 to 1,647 chains of 5,037 facilities (28
      to 33 percent); 92 of the newly eligible types now carry turn-level
      streets. A California, New York and Texas sweep the same day took
      it to 1,713 chains (34 percent): California 103 to 130 of 316, New
      York 37 to 46 of 76, Texas 81 to 111 of 412. Every state on the map
      (48 plus DC) is in the extract set now.
      Leftovers worked 2026-09-17, all 49 extracts re-swept: 1,713 to 1,913
      chains (38 percent); California 130 to 135, New York 46 to 51, Texas
      111 to 128. Every one of the 88 CA/NY/TX "no connected path" failures
      was classified. 52 had a path and ran out of search budget, because
      the budget was sized from the facility's representative pin near the
      city centre while the route went to a sourced endpoint three to seven
      miles out. 22 were a town cut in two because its main street is a US
      highway OSM classes as trunk, or the only join is a link way. Both
      were builder bugs and are fixed; no threshold moved. The other 14 are
      correct refusals: 8 behind private yard roads, 2 reachable only by
      motorway, 2 across water, 1 inside a site, 1 too far from any road.
      The 44 "under the chain floor" rows are true negatives (the endpoint
      is within a few blocks of the city context) and stay refused. Also
      fixed: a path longer than eight streets kept the first eight out of
      the city centre and dropped the ones at the yard (109 of 287 CA/NY/TX
      chains; the kept part covered a median 68 percent of the path); it
      keeps the facility end now. One street heard several times under
      different route refs (271 of 1,713 chains) is one street now.
      What limits this layer now: reading the OSM tags of all 2,779
      "source-backed" endpoints back out of the extracts shows only 567 are
      freight sites. 906 are railway track (main lines named for their
      subdivision), 313 power-grid objects (a substation tagged
      substation=distribution matched "distribution"), 223 shops, 174 roads
      and bus stops, 128 public amenities, and 236 carry no industrial tag.
      The endpoint sweep matches substrings of the name plus every tag
      value. Only 317 of the 1,713 chains that existed before today lead to
      a freight site. The approach builder now screens the endpoint's own
      tags before it routes (read, positive list, in
      tools/facility_endpoint_screen.py) and records the refusal as the
      row's reason: 783 chainless rows are refused, and the screen can be
      switched off with one flag. Existing chains were not demoted.
      Steel, automotive and chemical endpoints: 193 were matched by name
      substring, 45 pass the screen plus a stated-trade rule (14 steel, 14
      automotive, 17 chemical), and 37 of those carry chains now.
      Endpoint re-sweep, also 2026-09-17, all 49 extracts: chains went from
      1,913 to 2,364 of 5,037 (47 percent), and the ones that end at a
      freight site from 517 to 1,722. Sourced endpoints that are freight
      sites went from 568 to 1,939 of 2,934. 1,224 railway lines,
      substations and shops were replaced by a freight site inside the
      6.4-mile city bound, 155 fallbacks were filled, and 995 found nothing
      better and carry the screen's refusal in their own row. 175 of the
      sites state no trade (a named industrial business standing in for a
      template cross-dock), and those rows say the trade is assumed. Every
      endpoint that already passed was kept byte for byte, and the 419
      estimated rows were not touched. 642 chains still end at a non-site:
      560 whose endpoint found no replacement, kept by owner ruling, and 82
      whose endpoint was replaced but whose new site no public road reaches
      (61 behind private yard roads, a motorway or water, 12 under the
      chain floor), kept with a stale_endpoint note until a chain replaces
      them.
      Yard roads, 2026-09-17 (owner ruling the same day): a chain may begin
      on the facility's own access=private road, at the facility end only,
      spoken as "a service road". The 142 rows whose cause was
      "disconnected" were re-routed: 89 gained a chain (52 new, 37 stale
      ones rebuilt), so chains stand at 2,416 of 5,037 (48 percent), 1,811
      of them to a freight site, and 45 are still stale. The other 53 stay
      refused: 47 are cut off even with private ways open (the Mississippi
      at Baton Rouge and New Orleans, the Connecticut at Hartford, a
      motorway or water elsewhere), 2 would need a private road mid-route
      or a gate on a public street, 1 has under half a mile of public
      street, and 3 have a private stretch past the cut (see below). A
      matcher/sibling facility-type widen is explicitly deferred past
      2026-10-04. The ruled-out private-yard and no-path leftovers remain
      honest refusals, not a data-PR target.
- [x] Re-sweep facility endpoints with a matcher that reads an object's own
      tags, not substrings of the tag dump. DONE 2026-09-17, by the owner's
      ruling that the 1,396 chains to non-sites stay until a re-sweep
      replaces them. tools/facility_endpoint_match.py states every rule
      and the kind of each value: the endpoint screen is the gate, the
      trade must be stated by a tag or by whole words of the name, rail
      yards serve the intermodal types and industrial=port the ports, and
      the 6.4-mile bound is the far-pin regeocode's, not tuned. A border
      screen reads admin_level=2 relation ways, because the Arizona extract
      holds the maquiladoras on the fence at Douglas. The re-sweep is a
      merge and can be re-run a state at a time. The approach builder
      rebuilds a chain whose endpoint was replaced and labels the ones it
      could not. Numbers are in the item above.
- (Release gate) 995 sourced endpoints are still not freight sites, 560 of them under
      a chain. Named sites ran out: OpenStreetMap names few warehouses in
      small towns. OWNER DECISION: 365 of the 995 have an UNNAMED
      building=warehouse, works or rail yard of their own family inside the
      bound (measured from the cached extracts, before two facilities
      compete for one building). The tag states the trade, so the match
      would be read, but a tool shed is a building=industrial too, and a
      floor area to keep sheds out has to be calibrated against named
      warehouses first. Recommended: yes for the warehouse and
      manufacturing families, with the floor reported and the row labelled
      unnamed. Not built.
- [x] Facility types the endpoint sweep had no rule for: grain elevators,
      quarries, construction materials yards, lumber and paper. DONE
      2026-09-20. Each family's site tag is scoped to its own family, the way
      a rail yard serves the intermodal types: a silo for elevators, quarry
      land for quarries and aggregate yards, craft=sawmill for sawmills. A
      silo is a STRUCTURE every farmyard has, so it opens the gate but must
      be NAMED as grain to count; bare "pit" is a barbecue and bare "paper" a
      stationer, so each carries its trade word. All 419 of these rows were
      fallbacks, so no row could be demoted by trying: 129 gained a sourced
      endpoint and every one passes the screen. The long synthetic approach
      test had already moved off Payson Quarry in the 2026-09-20 stand-in cut.
- [x] Route the sibling types the approach builder skipped: intermodal,
      rail, manufacturing, air cargo, food terminal and industrial park.
      DONE 2026-09-20. The stated blocker was a dozen tests pinning Chicago's
      first facility (Cicero Rail Hub) as the stock single-leg approach; read
      back, three tests reach it and each already branches on whether the
      facility has a chain, so nothing needed re-pointing.
- [x] Departure chains behind private yard roads. DONE 2026-09-17 on the
      owner's ruling: a truck leaves a yard over the yard's own road, so a
      chain may use access=private ways as one stretch at the facility end,
      never anywhere else, spoken as "a service road" and never by the
      private way's name, and the half-mile chain floor is held against
      public miles alone (tools/yard_roads.py states each rule and its
      kind). access=no, military, no-truck ways and gates on public streets
      stay refused. The private stretches found run 0.03 to 0.85 miles with
      a clear gap before 1.49, so the cut is one mile; the owner allowed
      three sites past it by name (Gary Works steel mill 1.49, Tampa cold
      storage 1.94, Port Tampa Bay bulk docks 1.97).
- (Release gate) Two endpoints reached only over five to eight miles of private road,
      left unbuilt by owner ruling 2026-09-17 because that reads like a
      wrong endpoint: Huntsville cross-dock (endpoint "Kuskokwin Building",
      tagged only building=warehouse, whose coordinates put it inside
      Redstone Arsenal, so the 4.86 miles are the arsenal's roads) and
      Ukiah company yard (endpoint "Retech Systems LLC", an industrial area
      with the trade assumed, 7.4 miles south of town beside US 101, which
      is a motorway there, so the graph's only join is 7.69 miles of
      private road). Both want an endpoint fix, not a routing one. San Diego cross-dock (2.06 miles of port road)
      also sits past the cut, unruled.
- [x] The public road graph honours barrier nodes and ways signed
      motor_vehicle=no or hgv=no (2026-09-20, owner ruling the same day).
      MEASURED FIRST, as this item asked: not one of the 2,314 existing
      chains needed a way signed against trucks, so nothing was demoted.
      The rule is two rules, judged apart. A truck sign is a FACT about the
      road -- there is no reading in which a loaded truck may drive up one --
      so it refuses a new chain AND drops an existing one, the only case
      where the merge lowers the chain count. An untagged barrier=gate is a
      GUESS: as often a farm gate standing open as a locked one, and at an
      industrial site usually the facility's own gate, which the 2026-09-17
      yard-road ruling already lets a loaded truck pass -- so it refuses a new
      chain and never takes an existing one away. The builder records WHICH
      rule closed a route (`truck_banned`, `gated`, `disconnected`) by asking
      connectivity three times with each rule opened in turn, so the split is
      in the data and re-judgeable without a sweep;
      `--no-truck-legal-public` restores the old search so the cost stays
      measurable. A gate AT the dock is still arrived at.
      Chains stand at 2,456 of 4,271 rows (2,314 before), sourced endpoints
      at 2,874, and 2,049 of them are freight sites.

#### World data and sound licensing blockers

World-data geometry for 1.9 (curves, refuse legs, far approach pins)
closed 2026-09-16 on feat/career-1.9. Departure chains are the last open
world-data item (see above): every state was re-swept 2026-09-17 with the
path failures fixed, the endpoint re-sweep landed the same day, and the
yard-road rule after it (2,416 chains, 48 percent, 1,811 of them to a
freight site). What is left is the third of sourced endpoints with no named
freight site in reach, the facility types with no matcher rule, and two
endpoints behind miles of private road.

- [x] ~250 legs' curves/limits/ramps still describe pre-repair geometry.
      CLOSED 2026-09-16: curves-only re-bake, refuse-collateral mismatch
      25 to 0, connectors and screens restored; curve inventory green.
- [x] 33 legs a truck router would refuse. CLOSED 2026-09-16: 25 adopted
      truck-legal geometry with paid miles synced to path length; 8 leftovers
      retired by owner decision. Refuse inventory 0.
- [x] 776 facility approach pins land too far out. CLOSED 2026-09-16: far
      pins regeocoded within city bounds (776 to 0); estimated-near-city
      labels landed. Residual estimated pins and the OSM source_backed
      quality follow-up are deferred; neither blocks far pins.
- [x] The Duff-shared sound cues flagged unlicensed by the provenance
      audit. N/A 2026-09-16 (owner): dropped from the release gate.
- [x] Street corners carry their measured angle (2026-09-20). The
      facility-approach rebuild writes the turn angle per junction: 8,454 of
      10,900 corners are READ from OSM geometry, against 5 before, so a
      sweeping junction is now genuinely faster than a square one and a
      switchback slower. The local-geometry layer still reports 0 read; it
      serves the retired city-service rows and nothing the game drives.

#### Owner decisions

These decisions remain with the owner: engine off at trip start;
the per-aid assistance-mode assessment; the two CONFIRMATION lines
silenced at quiet (2026-08-22 build); the two parked branches
(honest-brake-decel; the speech-ladder branch predates the Rust cutover
and needs triage before revival); public career following the opened
career (Shane's design ask).

The detailed backlog retains the remaining work and its recorded release scope.
Update each item where it is recorded; this reorganization does not change
its status or release decision.

### September 21 Prism from the prismer crate

- [x] Prism comes from the `prismer` crate (0.1.3 or later), compiled from
      source and linked into the executable, instead of the in-tree
      `prism`/`prism-sys` crates loading a vendored library at run time.
      The screen-reader client DLLs stay delay-loaded on Windows; Linux
      links the system's speech-dispatcher, so a Linux install needs it to
      start, and loses Prism's Orca backend (Ubuntu 22.04, the build host,
      has no glibmm 2.68). Found on the way and fixed upstream as
      trypsynth/prismer#2: the binding described version 3 of `PrismConfig`
      while Prism wrote version 4, overrunning the caller's stack. Prism's
      static backend anchors are MSVC-only, so `crates/freight-fate/build.rs`
      links the archive whole on Linux and macOS, and the nightly now fails
      when a platform's own backend (SAPI, AVSpeech, Speech Dispatcher) is
      missing from `--list-speech-backends`.
- [x] (Release gate) Prism's backend anchors cover MSVC only; a GCC static link drops
      every backend unless linked whole. Reported with a standalone
      reproduction as ethindp/prism#130, fixed upstream 2026-09-22 by
      ethindp/prism#135 (anchors for GCC and Clang). `prismer` 0.1.4
      (Prism 0.18.3, 2026-10-02) vendors it, so `build.rs` dropped the
      whole-archive link. The same release opens the Windows screen-reader
      DLLs and Linux's Speech Dispatcher at run time, so the `/DELAYLOAD`
      and failure-hook flags went too, and a Linux install no longer needs
      Speech Dispatcher to start (the nightly's Debian, Ubuntu and openSUSE
      boots now run without its client library).

### October 22 the tools are Rust

- [x] Every live Python tool is a command of the `ff-tools` crate, run as
      `cargo tools <command>`: the release build, AppImage, iOS build and
      TestFlight signing, release notes and the changelog gate, snapshot
      pruning, the translation kit, translation extraction and checks, the
      world index, the radio stream sweeps, sound packing and the playtest
      watcher. Translation extraction and the world index produce the
      committed files byte for byte.
- [x] The Python is deleted: `tools/*.py`, the Python tests, `sound-test/`'s
      scripts, `pyproject.toml` and `uv.lock`. CI runs `cargo test -p
      ff-tools` under the same required check names, and the git hooks are
      plain scripts in `.githooks/`.
- [ ] (Found along the way) The map, sound and city-data tools (OSM
      extraction, curve and grade bakes, interchanges, tolls, city services,
      audio rendering, the imported radio catalog) were deleted, not ported.
      They are in git history. Port each into `ff-tools` when a data
      refresh needs it.

### September 21 the Python sunset

- [x] The Python game is deleted (2026-09-21). The Rust workspace in
      `crates/` is the only game; the Python survives in git history
      (`v1.8.8.1` is its last release). The world data tree moved from
      `src/freight_fate/data/` to `data/`, sounds, packs and the BASS
      add-ons to `assets/`, and `src/` is gone. `tools/` stays Python, with
      the world loader as the `tools/ffworld/` package, and `pyproject.toml`
      is tooling only (`uv sync --group dev`). The installed game's layout
      did not change. The playtest launchers are game flags now:
      `freightfate --playtest-road --find <feature>` and
      `freightfate --playtest-sandbox --launch`; `tools/playtest_watch.py`
      still follows their logs.
- [x] `av` and `scipy`, imported by `tools/encode_music_opus.py`,
      `tools/patch_loop_transients.py` and the `sound-test/` scripts, are
      declared in the `tooling` group and locked, so a fresh checkout runs
      them with `uv run --group tooling ...`.
- [x] `sound-test/` is ruff-clean (lint and format); the pre-commit ruff
      hooks no longer exclude it and CI's lint step covers it too.
- [x] The "bear is CB voice only" source sweep is ported (2026-09-24).
      `test_bear_is_cb_voice_only_in_every_player_facing_string` reads every
      string literal in both crates, multi-line and raw strings included, and
      fails on "bear" or "bears" in any case outside a line that names the
      CB; the song title "Black Bear Road" is the one exception. It lands
      green: today's hits are all CB chatter.
- [x] CB calls say "trooper" now, and the sweep
      (`test_bear_is_never_spoken_in_any_player_facing_string`) bans "bear"
      from every spoken string but the song title (owner, 2026-10-11).

### September 11 trucking corrections

- [x] Commercial bobtail repositioning records driving time while moving and
      on-duty time while stopped, including terminal turnaround.
- [x] Tires, brakes, and engine warn at the 80-percent game maintenance
      threshold and require service at 100 percent. Garage and roadside
      recovery remain available to company drivers and owner-operators.
- [x] Remaining diesel contributes to gross weight. Dispatch previews use
      the assigned tractor, and fuel menus report full-tank weight margin.
- [x] HOS advice selects a compatible reachable rest stop and warns before
      the last usable exit. Interrupted warnings retry after pause or resume;
      completed warnings stay suppressed until the relevant reset.
- [x] T while rolling asks what the stop is for (fuel, a break, sleep, fuel
      and sleep, or food) and plans the next stop that serves it, each row
      with its distance; the list opens on fuel when the tank is low or will
      not reach the next pumps, else on what the hours advice calls for, and
      arrival focuses that row of the stop menu (owner, 2026-10-22: T had
      planned a sleep stop for a driver who needed fuel).
- [x] Skip speech voices that fail to initialize and retain spoken agent
      readouts when sound output is busy. Native SAPI and OneCore checks pass.
      A live session with normal Windows access used NVDA and SAPI, completed
      a short drive and stop, and returned status and HOS readouts without
      speech errors. The earlier initialization failure reproduced in the
      restricted shell without the agent server.
- [x] The long half of a sleeper split (7 or more berth hours) pauses the
      14-hour window while it runs, as 49 CFR 395.1(g)(1)(iii)(B) excludes
      qualifying rest from the window; the short half counts until the pair
      is credited. Tester report 2026-09-11: 7 duty hours plus an 8-hour
      berth rest woke to a closed window.
- [x] Rest-stop sleep choices preview the resulting driving allowance, legal
      driving cutoff, fatigue, game-clock cost, and delivery deadline before
      a second press commits the rest. Arrival at a planned sleep stop focuses
      the full reset. A 30-minute break, either 7/3 split order, and full
      10-hour reset have menu-level scenario coverage.
- [x] At loaded departure, reconcile the delivery deadline once against the
      chosen route and live HOS clock. A cached short offer cannot penalize a
      mandatory 10-hour sleep; the adjusted time is spoken and saved. Existing
      still-on-time active deliveries get a one-time repair on resume. A full
      sleep also satisfies a due break in the deadline estimate.
- [x] Optional HOS planning hints, off by default, use the legal-reach planner
      as the next limit reaches three game-hours. An earlier compatible stop is
      suggested when its estimated arrival leaves a useful 30-to-90-minute
      buffer; the last legally reachable stop remains the fallback in the hint
      and Alt+D. While rolling, T selects the recommended break or sleep stop,
      with its matching rest row focused on arrival; repeating T cancels it.
      If the fallback is tight, an earlier safe stop is still named
      even when it is more than 90 minutes early. Hints speak once per break or
      shift in Standard, including a no-reachable-stop case; Quiet and Urgent
      only remain silent. Required warnings and requested readouts stay active.
- [x] `--agent-server --operator-keys` keeps the window up and lets the
      owner's keyboard reach the game, to drive alongside the agent; the
      repo's `.mcp.json` passes it. Without the switch the keys are still
      dropped at the door. Since 2026-09-24 the window also comes up when
      the desktop app launches the server hidden (STARTUPINFO `SW_HIDE`
      turned SDL's first show into a hide); the startup log records
      whether a show had to be forced.
- [x] `freightfate --key-probe` and the agent server's `key_probe` tool
      (2026-09-29) replace Noel's deleted `tools/key_probe.py`: they record
      every key event with its frame, what the keyboard and the held-key
      tracker each said, and how many JAWS-style press-and-release pairs the
      tracker missed (a frame over 40 ms, or a pair split across two frames).
- [x] JAWS held keys (2026-09-29): probed on the owner's JAWS machine. The
      game is not at fault (frames under 20 ms, every pair read as a hold).
      JAWS runs its own arrow script per key, one pair every ~255 ms, so
      speech lags the longer an arrow is held and menus react slowly; JAWS
      Key+3 (pass-through) restores native 34 ms repeats and normal speed.
- [x] JAWS held arrows survive another key's tap (2026-09-29). The keyboard
      repeats only the last key pressed, and JAWS never sends the release,
      so tapping Space while holding Up looked like a lifted finger.
      `HeldKeys::set_bridge` (on when Prism's voice is JAWS) carries an
      established arrow hold 1.5 s past such a tap, 4 s at most, and never
      for the opposite pedal. Still true: JAWS hides the real key state
      (Windows reported a 17 ms hold), so a finger lifted mid-tap keeps the
      pedal for that bridge.
- [x] The JAWS arrow script ships as an opt-in Settings, Speech row (2026-09-29,
      owner-approved shape): `jaws_script` copies `tools/jaws/freightfate.jss`
      into the player's own `%APPDATA%\Freedom Scientific\JAWS\<version>\
      Settings\<language>` and compiles it with that version's `scompile.exe`,
      on a worker thread, touching only its own two files. It sends each
      arrow on at once instead of JAWS's ~255 ms script, which fixed slow
      menus and held-arrow speech lag on the owner's machine. Tested on
      JAWS 2026 only; other versions and languages await a JAWS tester.
      Tried and dropped: passing arrows through natively
      from a script (no effect) and holding the key for the game with
      `PressKey` (arrows stopped working); resending while `GetKeyState`
      says down ran the truck away, because JAWS reports the key down after
      it lifts. Key+3 still passes one key through without the script.
- [x] `weather_collector`'s copy names all nine skies the award needs
      (2026-09-24). It listed eight and left out ice, which it now calls
      freezing rain, the word the weather readout speaks. The award is
      unchanged; the catalog digest and the invariants export moved with the
      copy, and orinks.net carries the new export.
- [x] Achievement triggers audited (2026-09-20). 181 badges: 177 wired, 3
      deliberately retired into "first_day" and tested as such, and 2 --
      `thrifty_run` and `coffee_regular` -- that had never been awardable in
      either runtime: catalog copy from the day they were written, no award
      site, no test, no note. Both wired. The mileage one needed per-run fuel
      accounting that did not exist; `Trip.fuel_used_gal` reads it as the
      DROP in the tank each frame, so a refuel stop adds gallons without
      crediting the run with ones it did not spend.
      The same audit found a live bug: `first_dispatch_done` still read the
      retired `first_dispatch` badge, so it was false for every driver
      forever, and the dispatch board's recommended-load line fell through
      that dead check for anyone not on a company training profile. It reads
      `first_day` now, and the six tests that hand-seeded the retired badge
      to make their setup work seed the real one.
      A test now asserts every catalog badge is either awarded in shipping
      code or named as retired, and that a retired one is never awarded
      again. It reads source, so it proves REACHABILITY, not correctness.
- [x] Every wired badge has a moment test (2026-09-24). The 131 no test
      named, plus 24 only named in a catalog check or as a truck key, each
      take their real trigger step (a settled delivery, a trip event, a menu
      row) and are checked absent on the step before or the near miss
      (`crates/freight-fate/tests/it/badge_moments_*.rs`). Two fired at the
      wrong moment and are fixed: "hooked_a_bad_one" was awarded at the hook,
      announcing the defect before the walk-around its copy names, and
      "dropped_the_bad_one" read the origin yard's trailer, so a driver who
      refused it at pickup still earned it at the receiver.
- (Release gate) Verify wear thresholds and interrupted warnings over a
      longer drive. The owner's listening pass was replaced 2026-10-03 by an
      agent-server drive, which passed the same day (see the release gate).

- [x] `--list-speech-backends` names every screen reader and voice Prism finds
      on the machine it runs on, says which can speak right now, and which one
      the game would choose (2026-09-20). There has never been a list of
      approved readers in the game: `pick_backend` walks the registry in
      priority order and keeps the first whose own runtime check passes, so
      ZDSR, PC-Talker, BoYing, SenseReader, System Access and ZoomText are
      already chosen wherever they run. None of them can be installed here,
      which is why the switch exists: it moves the question to somebody who
      has one. Read here, the three Prism reaches through a delay-loaded SDK
      (ZDSR, PC-Talker, BoYing) register at priority 101, above JAWS.
- [x] Stabilized the curve-assistance test's empty-road fixture. It clears
      current vehicles and disables random traffic replenishment before the
      bend cases run. One full run reported cargo damage; focused and full
      reruns passed.
- [x] The clock key's arrival estimate on the departure streets adds the
      parked highway run at its route pace, and the speed readout names a
      lead vehicle that is setting the speed keeper's number (agent drive,
      Dallas to Sherman with every assist on, 2026-09-11).
- [x] Facility stopping assistance is a preset field again (owner ruling
      2026-09-11): Realistic off, Balanced and All assists on, hand changes
      read as Custom. The 2026-08-31 rest-stop merge had left it outside the
      presets while the manual promised Balanced stops at the destination.
- [x] The S key names mainline bends only (2026-09-12). It used to add a
      connector arc's advisory ("The bend here advises 40") at a
      highway-to-highway interchange, though connector arcs are excluded
      from the curve call, the curve servo and the cargo model by design,
      so the driver was told about a bend no assist acts on (I-30 to I-35
      at Fort Worth). D still answers with the connector's safe speed.
- [x] The curve servo holds a bend on a downgrade on one application
      (2026-09-18). Inside its hold band it let go, the hill carried the
      truck back over, and the snub came back as a new application ten
      times a second: 125 psi to the spring brakes in one bend of AZ-260,
      Camp Verde to Payson. With adaptive cruise holding the same bend it
      did the same on the band's edge. The pedal is feathered now: the snub
      scales with how far over the number the truck is, the hill is held
      tapering to a band under it, and the whole run makes 8 applications
      where it made 277. Judged across 140 grade, advisory and entry-speed
      cases.
- [x] The clock stays real until curve assistance has finished slowing
      for a bend (2026-09-18). The pacenote decompression lets go at the
      advisory plus its margin while the servo aims at the advisory itself,
      so the last 3 mph were shed on the compressed clock and took a full
      application (same AZ-260 trace).
- [x] A bend can be held at its own advisory (2026-09-19). The lane model's
      cornering ceiling was a flat 0.35 g, and advisories are priced at
      0.30 g plus up to 6 percent of built bank and then rounded to the
      nearest five, so the tightest bends ask 0.36 to 0.43 g at the very
      number the cab calls out: AZ-260's 146-foot hairpin, advisory 30, ran
      the truck wide at 30 whatever the driver or the assists steered. The
      ceiling now reads the bend's own advisory demand, screened at 0.49 g
      -- what the advisory formula can produce at the 15 mph floor -- so a
      row asking for more than the formula allows cannot raise it. Above the
      advisory the truck still understeers wide (agent drive, Camp Verde to
      Payson).
- [x] The assists allow for a liquid load (2026-09-20). `surge_decel_penalty_mps2`
      has answered "how much rate does this tank give back at the worst
      moment" since it was written, and only the ramp bar asked: the facility
      arrival, the curve servo and the speed keeper all priced their shed at
      the dry-van rate, so a part-filled tank arrived over every number. All
      three read it now, which is the CDL manuals' own rule -- with a liquid
      load you brake earlier -- taken from the truck's own model rather than
      a factor somebody picked. The surge physics itself was already right:
      `ZETA_LATERAL` equals the smooth-bore value whatever the baffles,
      matching FMCSA's Cargo Tank Incidents Study -- "in all cases, tank
      structure does not control side-to-side sloshing".
- [x] Adaptive cruise's own closing snub -- following a lead, easing to a
      lower posted limit, or shedding for a ramp -- stacked on top of
      whatever engine-brake stage a downgrade had already raised (2026-09-24).
      The snub was sized as though it were the only thing slowing the truck;
      on a steep, loaded descent with the retarder doing real work, the two
      together crossed the freight's hard-brake line the same way an
      emergency stop does, for an ordinary approach. The snub now nets out
      the retarder's own deceleration first, so the two share one planned
      stop instead of compounding.
- [x] A part-filled tank rolls over first where the liquid is moving
      (2026-09-24). FMCSA's 2007 Cargo Tank Roll Stability Study still
      refuses every fetch (403), so the read is NTSB HAR-11/01 2.3.4, which
      cites UMTRI-85-35: in a steady curve an 80 percent and a full tank
      "would not differ significantly", and in a transient the liquid swings
      "twice the level of the steady-state amplitude". So a tank is priced
      full in a steady bend at any fill (read at 80, assumed below it), and
      the lateral wave running past its steady place takes back the stability
      its lower weight would have bought (derived, `vehicle/roll.rs`). The
      wave is fed each bend over a 2.0 s transition (Green Book Table 3-21,
      read), so entering a 250 ft bend a half-full tank goes over at 35.1 mph
      (34.6 until the wave was judged against the bend's own pull, 2026-09-24)
      and a full one at 36.2; held long enough to settle, both at the same
      speed. Curve and exit speed assistance plan against the half-full
      figure.
- [x] The map stops inventing freight where it cannot see any (2026-09-20).
      Of 623 markets, 137 had no facility whose endpoint the freight-site
      screen accepts -- Nevada 11 of 15, Montana 9 of 15, Arizona 12 of 22 --
      and each was stamped with four or more invented warehouses anyway.
      They hold one company yard now; 766 generated facilities retired, and
      the screen's `passed` count did not move, which is the proof the cut
      took only fiction. A facility the world generates is also approached by
      a generated road: no snapped real street stands in for a site that is
      not there. Drive-throughs, parking aisles, fire lanes and permit-only
      ways left the routing graph in the same pass.
- (Release gate) Wholesale and trade sites are refused as retail. `shop=wholesale` is
      how OSM tags a distributor -- Shamrock Foodservice Warehouse in
      Billings is a bare node carrying it and nothing else -- and the screen
      refuses any `shop` object outright. Accepting the tag alone would also
      admit a Costco, so this needs a rule that separates the two, probably
      trade words in the name on top of the tag.
- [x] A street corner is priced for the load that is actually in the trailer
      (2026-09-20). The corner model derived its lateral from the 0.35 g
      rollover threshold of a LOADED combination and applied it whatever was
      on the fifth wheel, so a driver deadheading to a pickup was advised 9
      mph at a square corner -- the owner's report. UMTRI-83-10 Figure 38
      measures the threshold at -0.01 g per inch of payload centre-of-gravity
      height, and Figure 33 puts the empty van body's own centre at 60
      inches, which walks the loaded 0.35 g up to 0.70 g empty: the same
      square corner is 13.2 mph with nothing aboard, 9.4 mph full, and a
      ladder in between. A part-filled tank is still priced full, because
      slosh makes it the worse case, not the better one.
- [x] The destination-exit approach asks for the signal (2026-09-19). With
      the lane work the driver's, the signal alone commits the truck to the
      exit, and no line on the approach named it: the announcement and both
      distance anchors gave the lane and the ramp speed, and the first
      mention of a signal in a whole run was "The turn signal was not set"
      after the miss. The loop-back line had always named the control, so
      the gate was only ever explained once it had closed.
- [x] Two hidden badges, 181 in the catalog (2026-09-19). A mile held at the
      old national 55, nodding to the trucker game that still asks it of
      blind drivers and to Congress letting the limit go in 1995; and a load
      settled on October 4, which reads as ten-four. Both carry the invariants
      export, so the cloud validator's copy needs regenerating on staging
      before a build ships with them.
- [x] Real-date badges read the server's clock (2026-09-28). Ten-four day
      and Friday the thirteenth moved off the career calendar to the real
      date, taken from the last orinks.net reply's Date header carried on
      the monotonic clock, so setting the computer's date earns nothing and
      an offline session earns none. Christmas and New Year's stay on the
      career calendar: their copy is the game world, and New Year's reads
      the career hour. New hidden badge for National Truck Driver
      Appreciation Week (ATA: second Sunday of September through Saturday),
      182 in the catalog.
- [x] Losing the exit lane is spoken (2026-09-19). "Exit lane set." was a
      promise the drive could break in silence -- a lane change away or a
      quarter-lane wander left decays the alignment -- and the next word on
      it was "You missed the exit. You were not in the exit lane." at the
      gore. Debounced a second, because one frame past the pin that holds
      the alignment reads as lost and a truck on partial lane keeping would
      otherwise call the lane lost and set down a straight mile.

### September 12 live data and dispatch

- [x] Dispatch reads the state 511 construction reports onto each route
      option at the pickup departure, takes the next route when the road is
      closed or the delay outweighs the extra miles, and says why. Fifteen
      more states' feeds came in from the FHWA WZDx registry, all keyless;
      29 states carry live construction.
- [x] National Weather Service warnings ride the real weather toggle:
      dispatch plans around a blizzard, ice storm, hurricane or tornado
      warning, prices a winter storm, high wind, flash flood or dense fog
      warning into the route, and only mentions a thunderstorm; the cab reads
      a warning out as the truck drives into it, and a winter warning posts
      the chain law before the first flake. Driven live out of Pittsburgh.
- [x] Convenience stations the map had typed as travel centers with only
      assumed truck parking read as bobtail-only at load: no announcement,
      no exit signal, no rest stop with a trailer on. 242 stops, nine in ten
      kept; the sleep-gap corridors held.
- [x] The pumps charge this week's federal survey diesel price with each
      region's usual spread on top, on by default; Settings, World, Fuel
      prices switches back to simulated.
- [x] Company drivers get a load RELAYED from a nearby freight town when the
      board here is thin (few loads, poor pay, or half the freight of a market
      in range), deadhead paid and timed as part of the assignment, driven as
      one pickup drive that resumes from a save. The one-in-nine empty
      reposition is gone. Home-time relays wait for the 2.0 home terminal.
- [x] The agent server's `scenario` tool stages the sandbox career in any
      situation; the sandbox turns every live feed on. Driven live: Tonopah,
      relayed Las Vegas load assigned and accepted.

### September 12 profiles and the safety record

- [x] The public profile explains each badge: the invariants export carries
      every badge's description and category (hidden ones included, since a
      badge on a profile is earned) and orinks.net dev renders them under
      the title; the in-game driver profile speaks the description too. The
      song behind each badge stays out of the export.
- [x] Two safety-record gaps closed: the chain-law checkpoint citation was
      charged but never booked on the licence file, and an out-of-service
      order only ever counted on the trip, never on the career field the
      scale screening scores. Both reach the record now.
- [x] Out-of-service orders go on the public safety record as a count
      (owner ruling 2026-09-24: FMCSA publishes inspection out-of-service
      results); fatigue events and the reason behind an order stay private.
      The save already carries `out_of_service_events`, an allow-listed
      profile field, so no invariants regen; the in-game driver profile
      reads `outOfServiceOrders` when the site sends it.
- [x] orinks.net side of the out-of-service count (orinks-net `fcdc9f3`,
      live on staging and production 2026-09-24): the snapshot carries
      `outOfServiceOrders` from the save's `out_of_service_events`, the
      profile page lists "N out-of-service order(s)" after major offenses,
      and the validator checks `out_of_service_times` and `fatigue_times`
      against the career clock like `citation_times`.
- [x] The driving record bites through the carrier and the insurer, and is
      spoken (owner ask, 2026-09-12). Endorsements stay untied to the record
      (hazmat is a TSA threat assessment, 49 CFR 1572, criminal and
      immigration disqualifiers only; tank and doubles are knowledge tests,
      383.93). Citations now carry career times; the carrier's annual record
      review (391.25) is a fourth dispatch-trust input for company drivers
      (guarded over three citations or one serious violation in three years,
      termination at six or two, floors ASSUMED from common insurer hiring
      standards) with the age-out date spoken; the owner-operator insurance
      reserve carries a surcharge (a tenth per citation, a third per serious,
      capped at double, ASSUMED); the record line and the terminal greeting
      read the live consequence.
- [x] Endorsement freight reaches the drivers who hold it (owner approval
      2026-09-16). Staging had 1,186 deliveries and not one placarded or
      bulk-fuel load: the board offered a hazmat holder 1.2 percent placarded
      and 0.25 percent fuel map-wide, and both needed a chemical terminal at
      each end. A cargo that asks for a course-earned credential (hazmat,
      doubles, TWIC, LCV) now weighs four times at the shipper when the
      driver holds it and the shipper itself is favoured; fuel and placarded
      loads also ship from ports and elevators and land at plants, quarries,
      elevators, ports, airports and yards. Measured: placarded 10 percent
      and fuel 2.6 percent of a level-18 holder's offers map-wide, seven in
      ten Houston boards carry one; pinned in the jobs tests.
- [x] Roadside inspections (owner approval 2026-09-16). Nobody was ever
      inspected: the random roadside check fired only over hours, and the
      scale lane was a fifteen-minute wait that credited a pass. Now the
      lane is a Level 1 (CVSA levels; decal per Operational Policy 5,
      three months), a roving trooper runs a routine Level 3 on a legal
      driver at a rate that rides the safety-record band (clean 1x,
      watched 2x, targeted 4x, Roadcheck week 3x, relaxed halves), a
      critical item parks the truck until the roadside mechanic fixes
      it, and a walk-around row at the terminal and every stop reads
      the same items first. ASSUMED and adjustable in
      `sim/roadside_inspection.rs`: the wear percentages standing in
      for tread depth and brake stroke (75 citation, 90 out of
      service), the fines (150 equipment, 300 critical), the durations
      (45/30/15 minutes) and the 6,000-mile clean-driver interval (the
      real rate is about one per driver-year, which a career here
      never reaches). Same day, the rolling look: a pacing unit or a
      commercial-vehicle unit on the shoulder reads the tread and the
      hooked trailer's lamp or tire as it passes (never under the trailer)
      and pulls the truck in for a Level 2 walk-around, so most equipment
      pull-ins start with something seen, the way they do in life. Not
      built: Level 5, cargo securement (no data), and a CSA-style carrier
      score.
- [x] A career that is over stays readable (owner ruling 2026-09-12, over
      automatic deletion): the second major offense lands as a terminal
      notice, the greeting says the career is over, the buy-in waits for a
      clear CDL, the public profile carries a Career ended row with the last
      verified career behind it, and Close out this career (terminal menu,
      last row, confirmed) is how the game removes an ended career's save and its
      cloud backups. Real-life basis: 49 CFR 383.51 Table 1 lifetime
      disqualification, 49 CFR 384.225 55-year record retention.
- [x] Two record gaps from the same research. The scale-house safety
      record now counts citations, serious violations, out-of-service orders
      and fatigue events inside the one-game-year window reputation and the
      carrier review use (`SAFETY_RECORD_WINDOW_DAYS`), where the real
      carrier score is time-weighted over 24 months; orders and fatigue
      events carry career times from this build (older ones are never in
      the window, like undated citations), and clean inspections stay a
      lifetime credit. Driving under an out-of-service order (383.51 Table
      4) is unreachable, not unmodelled: an order is written only once the
      truck is stopped and is served in full before control returns, and
      equipment orders are repaired on the spot. A test pins it, so the
      offense gets modelled if a path ever opens.

### September 14 reputation reads the record

- [x] Reputation is the delivery ledger less the driving record inside a
      ONE-GAME-YEAR window (4 per citation, 10 per serious violation, 20 per
      major offense for life, capped at 60), read by every gate, the trust
      band, the pay bonus, the stats screen and the public profile (the save
      now carries `career.standing`; invariants regenerated on both sides).
      The raw ledger is untouched, so an aged-out record gives the points
      back. Owner ruling 2026-09-14 after Jess read 98 beside three serious
      violations. Cargo claims already hit the ledger directly and were left
      out of the penalty. The window is a year, not the review's three,
      because the clock only moves on the road: staging shows about a game
      day per delivery, so three years outlasts every career played.
- [x] Audit of every wait keyed to game time (2026-09-14): the hazmat (30
      days) and TWIC (20 days) background checks and the 60/120 day
      suspensions are reachable, and a suspension can be waited out at the
      terminal. The 391.25 carrier review and the insurer surcharge moved to
      the same one-game-year window as reputation (REVIEW_WINDOW_DAYS), so
      the equipment hold's age-out date is one a driver can reach; the 383.51
      licence ladder keeps its three years because it is the law, not the
      carrier. Lifetime counts (claims, terminations, repossessions, fatigue,
      out-of-service) stay lifetime by design.

### September 14 screens of lines

- [x] Four screens that answered with one long sentence are lists of lines
      on the shared readout screen (`SimpleMenuState::readout`): Time and
      weather, Trip status, Career plan, and the first-day briefing. The
      logbook drops its duplicated status and its heading row, splits the
      hours limits one per line, and reads entries newest first, led by the
      status. Business status rows, action results, and the driving readout
      keys stay single answers on purpose.
- [x] Every citation and violation booked at the wheel keeps its reason,
      fine, game hour and place as a record entry (the last 60), and Career
      stats opens them newest first. Counts from before this build read as
      "recorded before reasons were kept". The entries ride inside the
      record, which the cloud validator already knows as one top-level
      field, so no validator change was needed.
- [x] Whole hours are spoken whole ("3 hours", "1 hour") by the one helper
      every hours answer shares; the hours summary and the logbook read
      through it too.

### September 14 work zone approach

- [x] Automatic speed control follows the warning's two numbers: cruise
      eases to the taper's 55 first, then to the zone's 45 once the barrels
      are inside the larger of its braking window and the keeper's ease
      distance; the keeper, which takes the taper over at its start, sheds
      for the barrels from that moment instead of holding the taper's
      number until its 0.75-mile window opened. Measured at standard
      pacing: entry 47.2 before, 45.7 after (owner report).
- [x] The mile ahead of a work zone is spoken as the reduced-speed approach
      ("speed limit 55 from one mile out, then 45 through the work zone";
      entry "Reduced speed for construction"), matching how a real
      interstate work zone steps its limit down through its advance warning
      area. "Taper" now names only the short merge at its end, as in MUTCD
      Part 6, where the traffic-squeeze advisory still uses it.

### September 14 keyboard shortcuts and controller buttons

- [x] Every discrete driving control resolves through one table
      (`crates/freight-fate/src/bindings.rs`) the player edits from
      Settings, Gameplay, Controls: Keyboard shortcuts and Controller
      buttons, one row per control, Enter then a press to move it, refusals
      by name for a taken or fixed key, a reset row. Saved as two text fields
      in the settings file. The F1 help, the spoken "press X to" prompts, and
      the mastery counter that retires them all follow the moved key. Fixed
      by design: Escape, Enter, F1, the Control keys, Shift and the left
      bumper as the clutch, plus and minus, the radio dial keys, message
      review, Start and Back on the pad, and every menu key.
- [x] The How to play pages render every control name from the live table
      (`{{id}}` placeholders in `main_menu_help.rs`), following the device
      in use: the pad button when a controller is active and the control
      has one, else the keyboard key. The Controller page pins pad names.
- [x] The agent server's `press`, `hold`, `release` and `pedal` tools take a
      control's shortcut id as well as a key name, resolved against the
      sandbox player's own table, chord included.

### September 14 pause stays on duty

- [x] Pausing keeps the driver on the drivers list, shown as paused, instead
      of signing them off after twenty seconds and back on at resume (which
      read "went off duty" and "is on duty" to everyone's duty watch for a
      bathroom break). The game posts the pause once and sends no
      heartbeats while paused; the server holds a paused row for the
      thirty-minute idle window instead of the six-minute heartbeat one,
      so a pause left for good ages off like a parked truck, dated at the
      pause. Server side deployed first; builds before it keep the old
      behaviour.

### September 18 a night's parking on every road

- [x] A leg with no stop a loaded truck can sleep at takes the federal
      truck-parking inventory's rest areas on its own road, whatever its
      stop count. Two bobtail-only Kwik Trips had met the minimum for the
      65 miles of I-35 from Owatonna to Minneapolis while Heath Creek and
      New Market sat unlisted, and the cab answered "no sleep-capable route
      stop ahead". 22 rest areas on 14 legs; on the road means within the
      annotate pass's one-mile corridor bound, not the 20-mile search
      radius chain stops are offered from. The same run confirmed parking
      on 51 stops added or renamed since the July annotate pass.
- [x] F1 on a course row under Licenses and training says what the
      credential opens, as the board names the freight, and both roads to
      it: the carrier's sponsor level or the one level earlier it can be
      paid for, or course only with its level, cost, prerequisites and
      background-check wait. Earned and pending rows say it too. The row
      used to give cost and level and nothing about what the course was for.
- [x] Settings, Audio, Shuffle personal playlists: a playlist of the
      player's own files plays every track once per lap in a seeded
      random order, a new order each lap that never opens on the track
      that just ended; off resumes top to bottom. Asked for by Hailey on
      the drivers board: the Playlists folder was built for M3U stream
      lists and is being used for MP3 collections.
- [x] A playlist station sitting on a stream entry now reports the song it
      is playing, the same as a station on the dial. The song readout
      answered for every playlist that it sends no song information,
      which is only true of a file off the player's own disk.
- (Release gate) 196 legs still have no sleep stop a loaded truck can use and no
      inventory record on the road. US-12 Willmar to Minneapolis is one:
      its only stop is a Kwik Trip typed bobtail-only. Needs another
      source, state DOT rest-area lists or truck parking read from the OSM
      extracts, before the rest key can plan a stop on them.
- (Release gate) Inventory rest areas are one per carriageway (Heath Creek serves
      I-35 north, New Market I-35 south) and the map stores each as serving
      both directions, so a pair is announced twice within a mile. The
      runtime only knows forward and reverse relative to a leg; deriving
      that from the leg's heading and the record's route suffix is the fix.

### September 17 the dial follows the road

- [x] A station that fades out of range hands the dial to the strongest
      terrestrial station still in range, named in the same line; the route
      playlist is the landing only when nothing is on the air (Brandon,
      2026-09-17). Only a clean signal counts, at or above the static
      threshold, so the dial is not handed a station that fades again a few
      miles on, and a sibling site of the lost station is a handover, not a
      landing. A stream that will not open still goes through the existing
      two-strike fallback, and the line names what the radio actually landed
      on.

### September 17 truck stops listed twice

- [x] A chain truck stop listed twice on one leg is read as one stop, at
      load, across the whole map (`data::stop_twins`). The map import typed
      many chain truck stops as service plazas under the chain's bare name
      ("Flying J Travel Center"); the curated pass later added the same
      stores from the chains' own locators under their full names, with the
      exit and the ramp's control. Both stayed, a mile or three apart by mile
      marker, and the opposite-direction copy of 2026-09-16 carried the pairs
      to legs that had held only one. A driver signalling for the Flying J at
      Corfu seven miles out was armed for the bare record: no exit number, no
      stop sign for route-transition assistance to brake for, and the truck
      rolled through the stop. Found by the adversarial battery
      (`ramp_speed_control_handback`, odd from that copy until this screen).
      The rule: same chain, within four miles, a common direction, and either
      one record carries only the chain's name or both name the same place;
      two records that name different places are never merged. The
      better-documented record stays. Screened, not deleted, so the rule can
      be re-judged. It drops 90 records on 61 legs (Love's 54, Flying J 21,
      Pilot 15), and every leg keeps its to and from stops.
- [x] Where four miles comes from, measured 2026-09-17: for bare records
      beside a named record of the same chain, 77 pairs sit inside three
      miles (36 under one, 29 at one to two, 12 at two to three), then a
      trough of 8 at three to four, then a second rise that keeps going (27
      at four to six, 31 at six to ten), which is real neighbours an
      interchange or more apart. Four is the bottom of the trough. A false
      merge hides one of two same-chain stores under four miles apart and
      leaves the driver the other; a missed twin is a phantom exit.
- [x] `tools/reverse_pair_stops.py` no longer copies a store onto a partner
      leg that already lists it under another name (the same rule, mirrored),
      and a copy of a copy no longer stacks the source note: 257 of its 960
      copies carry the note twice, one per hop.
- [x] A chain truck stop the map import typed as a service plaza is read as
      a travel center, at load (`data::branded_plazas`). A service plaza is a
      toll road's own plaza on the highway, and the import had no such
      distinction to read, so the type was its default. The rule is a
      self-contradiction screen: the type says toll-road plaza and the name
      begins with a national truck-stop chain. A record whose own name also
      says service plaza or service area would stay. Measured 2026-09-17,
      after the twin screen: 1,317 records retyped (Love's 396, Pilot 356,
      Flying J 212, TA 137, Petro 117, Road Ranger 32, Sapp Brothers 32,
      ONE9 28, Stamart 3, Onvo 3, Roady's 1) and none kept. All 1,317 are
      sourced to the amenity query and none to a toll authority's listing;
      the 99 plazas that name themselves are separate records and are left
      alone. 29 of the retyped records sit on a leg that charges a toll, and
      each is a store at an interchange. The value is derived from the name,
      not read, and the data keeps the recorded type so the rule can be
      re-judged. "Sapp Brothers" joined the chain list, which only knew
      "Sapp Bros".
- [x] What the type changes, checked 2026-09-17: the spoken label and
      nothing else. Actions, assumed parking, vehicle access and loyalty are
      the same for both types. The exit number and the ramp's control are
      found by mile marker for every stop, so the retyped records were never
      short of them because of their type: 58% have a numbered exit within
      two miles and 5% a recorded ramp control within 0.15, against 62% and
      3% for the map's other travel centers. 312 of the ones with no exit
      number are on legs with no interchange records at all.
- [x] The chain truck stops carry their store (`tools/import_chain_locators.py`,
      2026-09-17). The terms-of-use check came first and ruled the locators
      out: Love's, TA and Petro, and Road Ranger forbid automated access, and
      Pilot Flying J (with ONE9) forbids copying its listing. Sapp Bros posts
      no terms; its one page lists 17 towns. So the store table is read from
      the cached OpenStreetMap state extracts: 1,764 stores, a town for 1,556
      (read from the address, branch or linked store page for 1,275, the
      curated record's own town for 39, derived from the nearest mapped town
      within two miles for 239 and labelled so),
      a store number for 897, a truck parking count for 8. No exits. Records
      match a store by coordinate inside 0.1 mile (1,462 records under it,
      none between 0.1 and 5 miles). A record with no coordinates matches the
      only store of its brand within 5 miles of its mile marker, or the one
      store carrying its own town's name. Of 1,726 bare records 1,326 are
      named, 126 are typed and sourced with no town to name them by, 52 match
      a store nothing says serves trucks, 77 found no store, 9 would repeat a
      name already on the leg, and 145 were twins. 164 twins deleted in all,
      38 kept records took the deleted twin's better mile marker, and 563
      records gained coordinates. The two load-time screens stay as the net:
      the twin screen now drops 2 records where it dropped 90, and the retype
      acts on 52 where it acted on 1,317 (counted with a Python mirror of both
      rules that reproduces the 90 and the 1,317 on the map before).
- (Release gate) Chain stops' mile markers are loose: a median of 0.9 miles and a 90th
      percentile of 3.4 from where the store projects onto the leg's own
      line, and 5 to 40 miles for about 110 curated records on long legs.
      Exit numbers and ramp controls are found by mile marker, so re-project
      each from the store coordinates it now carries. Exits and parking
      counts would need the chains' written consent to use their locators.
      Owner ruling 2026-09-17: not asking; the OpenStreetMap store table
      stands.
- [x] A stop carries the interchange that serves it, decided once when the
      data is built (`tools/snap_stops_to_interchanges.py`), and the exit
      number, the ramp's control and the ramp's advisory speed are looked up
      by that identity with no tolerance. The old lookup searched within 0.15
      miles of the stop's mile marker, which is a projection: measured on
      1,223 stops whose read coordinates put them beside a junction, it is
      within 0.15 miles of that junction for one in six and over a mile off
      for half. The stop gains `exit_ref` (read), `interchange_mi` (derived:
      the `at_mi` of the leg's record with that exit number) and
      `exit_source`. Evidence in order: the stop's own source names its exit
      (a chain's store listing) and the leg's record of that number lies
      within 5.3 miles, the measured 99th percentile of mile marker error;
      else read coordinates within 0.6 miles of a junction node on the leg's
      own highway (within 200 m of the leg's geometry, on a motorway or trunk
      way that shares the leg's route number, read from the cached state
      extracts in 48 seconds); else the same store under another name on the
      leg. 0.6 is where the distance cluster (peak at 0.20 to 0.25) meets the
      flat rate of stops that are merely somewhere along the road, which
      bounds chance snaps at 8%. The one check independent of the snap, a
      store's listed exit against its coordinate twin's snap, agrees 40
      times in 40. Measured 2026-09-17 on 3,936 stops reached by an exit:
      ramp control read from the map 133 (3.4%) to 574 (14.6%), seeded 3,803
      to 3,362, exit number spoken 1,926 (48.9%) to 2,230 (56.7%), and of the
      1,390 exit numbers now decided by identity the mile marker had named
      another exit 464 times. On the loaded map after the twin screen, 828
      stops are matched, 476 read a control, and the 0.15 mile search reached
      59 of those. The controls are still mostly assumed. A stop with no
      evidence keeps the old lookup. 485 opposite-direction copies carry
      coordinates that are their own mile marker again (a point on the source
      leg's line, written by `tools/reverse_pair_stops.py`) and are ignored
      as evidence; 48 stops name an exit their leg puts over 5.3 miles away
      (Love's Heyburn appears at mile 121.9 and again at 143.6 of Idaho Falls
      to Boise, and exit 211 is at 119.9) and are listed, not linked.
      Re-run the same day on the map after the store import, which gave 563
      more stops read coordinates: of 3,772 stops reached by an exit, 965
      carry their interchange, ramp controls read from the map go from 118
      (3.1%) to 616 (16.3%), exit numbers spoken from 1,797 (47.6%) to
      2,136 (56.6%), and the mile marker had named another exit for 527 of
      the 1,506 now decided by identity. 41 stops name an exit their leg
      puts elsewhere.
- (Release gate) What still leaves a truck stop's ramp to the seeded control, in order
      of size: 1,353 stops are on the 532 legs with no interchange records
      (the interchange build only reads Interstate shields); 390 snapped to
      an exit their leg does not record, because the build drops an exit
      within two miles of a richer neighbour, and should keep one that
      serves a truck stop; 375 matched records carry no control because the
      map tags none. Remove the copied coordinates and the 48 misplaced
      copies at the source, in `tools/reverse_pair_stops.py`.
- [x] The 320 service plazas with no chain name that do not name
      themselves a service plaza or service area are each typed as what
      OpenStreetMap says they are (`tools/nonchain_plazas.py`, with what it
      read committed beside it in `nonchain_plazas_evidence.json`). The type
      was never an import default: the import gave `service_plaza` to every
      `highway=services` feature, a tag U.S. mappers also put on truck-stop
      lots, convenience stores and now and then a welder. Each record's
      feature was looked up in the Geofabrik state extracts, read
      2026-09-17. Of 151 places with a same-named feature, 110 sit within
      0.0004 miles of the record (coordinate rounding) and the next is at
      0.025, so the cut is 0.001; past it a place is identified by name
      only, and never when the name is a multi-store brand. Corrected in the
      data, with what was read appended to `source`: 156 travel centers (134
      read from HGV fuel lanes, HGV parking or a truck scale, 22 derived
      from the name), 18 fuel stations (9 read, 9 derived), 1 public rest
      area, and 38 confirmed as service plazas (28 read from a toll
      authority's operator tag, 10 derived). Removed as not stops, 75
      records of 18 places, most of them a bare `highway=services` feature
      under another business's name: Horner Industrial Group 15, Bay 2 12 (a
      Nashville bus bay), Lucky Spot 8, Auto Repair 4, and a rest area on
      CT-15, where trucks are banned, listed 9 times on I-95 and I-91. Two
      legs now list no stop (Fortuna to Eureka, Stockton to San Francisco).
      The 32 records that only their name decides ("Flags West Truck
      Stop") are read as travel centers at load (`data::branded_plazas`).
      5 stay service plazas on no evidence: Modena Travel Plaza 2, Super S
      Travel Plaza, one QuikTrip, one Circle K. `tools/reverse_pair_stops.py` now
      asks a fuel-type stop for the access screen's evidence before copying
      it; the type alone had carried 4 of the removed records onto partner
      legs.
- [x] 21 convenience-brand records (QuikTrip 16, Casey's, Speedway, OnCue)
      have HGV fuel lanes and a truck scale mapped in OpenStreetMap, and the
      access screen still reads them bobtail-only because their services
      list no scale. Owner ruling 2026-09-17: left as they are. Their truck
      parking is only assumed, so they stay closed to a trailer.

### September 16 radio range and the cruise floor

- [x] Driving out of a station's range is announced and retuned again. The
      per-frame settings sync re-pointed the dial at the new position before
      the reception tick compared, so the tick saw the fallback on both sides:
      no line, no static, the dead stream left running at full volume, and
      the drivers board naming the Eagle while the cab played KVSC (owner,
      Willmar to Owatonna, 2026-09-16; inherited from the Python frame order).
      The tick and the board now go by the station the playback seam
      recorded.
- [x] A hazard that leaves the truck below cruise's holding speed no longer
      parks the armed session silently. The keeper bridges the crawl on open
      road, as it does the acceleration lane, and hands to adaptive cruise at
      20; with the keeper off the cab says once what the session waits for
      (owner, US-12 near Litchfield, 2026-09-16: "Well done" at 17 mph, then
      nothing).

### September 13 driver directory

- [x] A driver directory beside Drivers on duty, in the game and on
      orinks.net: every driver with a public profile, on duty first, then by
      when they were last on duty in round figures. The server stamps a
      driver's last-on-duty time once per session end (the sweep that ages
      a silent game off the board, or the game's own sign-off), never per
      heartbeat, so the live board stays as cheap as it was. Same audience
      as the board: public, consented, unflagged. Drivers whose last session
      ended before the stamp existed read as not seen on duty yet until
      their next one ends.

- [x] September 19 radio expansion: eight country songs, eight classic rock,
      eight blues, and Dashboard Glow for Night Line, with selected duet retakes.
      The music pack preserves its prior 380 entries and adds 25.
- [x] Lights Over Superior borrowed into the day menu rotation, by owner
      request, and still in the classic rock station playlist.
- (Release gate) Download and integrate the eight remaining jazz songs, then 19 station
      jingles, after the September 21 Suno allowance refresh.
- [x] 2026-09-25 pack: the eight jazz songs, ten station IDs (Roadhouse
      and Neon Drive four each, Desert Rock two) and hiring ads for
      Northstar, Prairie Link and Summit Value. 405 -> 426 entries, re-pinned.

- [x] Two owner-supplied instrumentals in the music pack: D-Major Medley
      in the menu rotation, From Bossa to Blues in the day drive pool (so
      the Roadhouse plays it). Pack re-pinned at 380 entries and
      republished.
- [x] From Bossa to Blues joins the menu rotation from level 9 on, next to
      Million Mile Morning, by owner request (2026-10-20).

### September 12 long sessions and speech

- [x] The three-second voice health probe re-published the whole speech
      snapshot each time, and the snapshot's event-voice options are built by
      acquiring every Prism backend. Prism 0.18.2's OneCore acquire leaks one
      USER object, two handles and about 30 KiB per call (measured with
      `cargo run -p prism --example handle_leak_probe`; NVDA, SAPI and the
      rest are clean after first use), so the game gained 1,200 USER objects
      and 2,400 handles an hour: the 10,000-object process limit and the
      desktop heap, which is the tester's low-memory warning and NVDA failing
      to restart beside the game. The probe now enumerates only when a voice
      changed, and the game's registry holds each Prism backend it acquires
      for the session instead of re-acquiring per request, which also covers
      a session with no screen reader running, where OneCore is the automatic
      main voice and the probe re-acquired it on every pass. 1.8 never
      enumerated outside the settings menu.
- [x] Closed for 1.9.0 by owner ruling 2026-09-24: the game-side workaround
      is the fix. Before anything goes upstream the owner verifies the
      OneCore leak with Prism's author; no issue or PR from this side (owner rule 2026-09-12).
      Hand-off is the probe, which left the tree with the in-tree Prism
      crates on 2026-09-21: `git show f9c06a7f:crates/prism/examples/handle_leak_probe.rs`.
      Pinned 2026-09-12: the leak is in FREEING an
      acquired (registry-cached) OneCore instance, not in acquiring it
      (acquire-and-never-free is flat); prismatoid 0.16.7, which 1.8 runs,
      frees the same way and is clean, while 0.17.3 and 0.18.2 both leak
      (`FREIGHT_FATE_PRISM_PATH` points the probe at any build). The Rust
      game enumerates exactly as 1.8 does; the library under it changed.
      Holding each instance for the session sidesteps it on every version.

### September 19 keyless public data sources surveyed

Verdicts, licences and the requests behind them: `docs/data-sources.md`. The
map's 624 cities across 48 states and DC are what each source was judged
against.

- [x] The FHWA Jason's Law truck parking survey reads through
      `tools/ntad.py`, which keeps a snapshot on disk, re-runs offline, and
      carries the public-domain licence and the FHWA acknowledgment in the
      file. Paging off the ArcGIS `exceededTransferLimit` flag read 1,000 of
      1,915 records and reported success -- the GeoJSON responses never carry
      that flag -- so the fetch pages on length instead.
- [x] The federal work-zone registry was re-swept and holds nothing the
      September 12 sweep missed. Oklahoma answers (60 zones) but publishes its
      access token inside the URL, which is still a key; New Mexico still
      answers 503, a week on, so it is dead rather than briefly down.
- [x] A driver can pull onto a CAT Scale at a truck stop, pay, and hear what
      each axle group weighs before a scale house tells them. The stop menu's
      Weigh on the CAT Scale row costs CAT's published 15.25 dollars, 5.25 for
      a reweigh at the same scale within 24 hours (read from catscale.com's
      FAQ, 2026-09-24; company drivers bill the carrier), takes ten minutes on
      duty (assumed), and reads the ticket: steer, drive and trailer axles and
      gross in pounds, then legal or which groups are over the 34,000 lb
      tandem and 80,000 lb gross limits. The split comes from a lever model
      on the mass model's own parts (`sim/vehicle/axles.rs`), derived per
      truck so a full legal load scales 12,000 / 34,000 / 34,000; the one
      assumed number is a bare tractor's 55 percent on its steer axle. Which
      stops have one is read: `tools/cat_scales.py` snapshots the 2,127
      CAT-branded OpenStreetMap weighbridges and gives the `scale` service to
      1,667 truck-stop records within 0.25 mi of one (calibrated: 844 of 1,102
      travel centers within 0.1 mi, 868 within 0.25, 880 within 0.5), on top
      of the 176 read from brand pages. Stop details now say "CAT Scale".
- (Found along the way) An axle cannot go over while the gross is legal: the game has no load
      placement, fifth-wheel slide or tandem slide, so the axle model is fixed
      per truck and a state scale still judges gross only. Real drivers weigh
      mostly to catch a heavy drive tandem at a legal gross; that needs load
      placement and an axle check at the scale house.
- (Found along the way) 234 travel-center records with a coordinate have no mapped CAT Scale
      within 0.25 mi, and records with no coordinate are never matched. CAT
      Scale's own locator is the check on both.
- (Release gate) Where the state scale houses are is still unsolved. 78 of 1,283 legs
      carry one, every one of them found off an exit sign rather than looked
      for, and no keyless national source beats that -- OpenStreetMap's
      weighbridge tag holds 72 enforcement scales against 2,127 commercial
      ones, and the federal Weigh-in-Motion layer is 763 sensor sites nobody
      pulls into. Fifty state lists in fifty shapes is the only route.
- [x] Every grade the load screen clamps was read a second time against USGS
      3DEP and the clamp held up. `tools/screen_grades_3dep.py` sampled 9,484
      real elevations over the 1,271 clamped spans (keyless, public domain, 1
      to 10 m against the baked profile's SRTM 30 m; cached, so a re-run is
      offline and instant). 976 of them -- 77 percent -- are slopes 3DEP flatly
      contradicts, several with the sign reversed: the profile reads +9.5 where
      3DEP reads -6.5. The clamp is catching real noise.
- [x] Two elevation models agreeing does not make a slope real, which is the
      thing this screen was built to find out and the reason road class still
      leads terrain. 47 spans came back with 3DEP confirming the profile at 10
      to 13 percent on an interstate -- a grade no interstate holds. Both
      models read ground, and over three tenths of a mile the ground under a
      bridge is not the road on it. No second elevation source can close that;
      the class ceiling is the only thing that does.
- [x] Loosening the ceiling was scored against the 3DEP readings and rejected.
      Taking the looser of the two terrain labels, or dropping terrain where
      the labels disagree, or dropping terrain entirely, each recover about 70
      genuine grades and admit 386 to 543 artifacts. The rule stays as it is.
- [x] 1,106 grade spans now carry a measured slope instead of a profile
      reading or a clamp. Wolf Creek Pass, the redwood coast, Santiam and
      Canyon Creek were each held to 6 percent because HPMS returns one
      terrain verdict for a whole leg and called 500 to 800 sections "level";
      they now read what 3DEP measured over the same span. The world went from
      455 segments over 8 percent to 141, and from 1,271 clamped at load to
      242. Each re-sourced segment names 3DEP and keeps the profile's own
      number in its `source`, so the swap reverses by reading.
- [x] The 165 spans where 3DEP itself reads 10 to 13 percent on a road that
      cannot hold it were deliberately NOT written. They stay as the profile
      left them for the load screen to clamp, because baking a bridge deck in
      as a grade would put it beyond the one rule that catches it.
- [x] USGS answers an out-of-coverage point with HTTP 200 and the text
      `Call failed.`, so a reader that trusts the status stores that string
      as an elevation. `tools/screen_grades_3dep.py` refuses any non-JSON
      body (pinned by `tests/test_screen_grades_3dep.py`), and the gotcha is
      written up in `docs/data-sources.md` for the next USGS reader.
- [x] California reads Caltrans's Lane Closure System, fetching only the
      districts a leg crosses. Counties come from the Census 1:20M outlines,
      widened by their measured 3.24 mi error against the 1:500k file, and
      map to districts through Caltrans's own county layer (Kern also gets
      District 9, which files eastern Kern's closures). The CSV feed is the
      size fix: District 7 is 2.2 MB and arrived in 4.5 to 5.0 seconds on
      2026-09-24, where its 13.6 MB JSON took 11 to 16. Only mainline closures
      in effect now are kept, and an incident closure open over a week is
      dropped as stale: that day's feeds held a full closure of I-5 through
      Los Angeles "under investigation" since June. No state's feed is
      fetched twice at once any more.
- The keyed feeds (Colorado and the other states that want a registered
  key, and EIA fuel prices) moved to the 2.0 section, under "Deferred from
  1.9: live feeds that need a key".
- [x] The National Highway System and FHWA toll facility datasets were
      checked and left: the route graph already carries truck-restricted
      geometry, and `tools/toll_rates.py` already carries what a five-axle rig
      pays, which the toll inventory does not.

### September 23 flight's driving notes

flight drove with every assist off and sent four notes. All four have
shipped; the second shipped the third way, below.

- [x] **The drift lean reads the heading, not only the position.** Both
      drift producers (the engine lean and the opt-in tone) lean on
      `lane_guidance::settled_offset`: the offset plus the heading's lateral
      stopping distance, from a two-choice reaction time plus the lean's own
      slew, and the driver's yaw authority in `sim::lane`. In a closed-loop
      test, a driver who follows the old position-only lean out of a 0.6
      drift ends up 1.5 past centre, off the other edge. With the new lean
      it is 0.05. The agent drive that checked it found one more gap: the
      lean went quiet as soon as the settled point was centred, with heading
      still on, and the truck carried on across. `drift_speaks` now keeps
      it awake until the truck is also pointing down the road.
- [x] **A hill's speed is spent on the clock that gave it.** Integrating
      motion on the game clock (merged to `dev` 2026-09-23, reverted
      2026-09-24) made the truck pull away at the pace's multiple in real
      time and rattled the gearbox through its gears, so motion stays on
      the real clock. A grade clock followed (2026-09-24: 3% or steeper ran
      in real time) and came out on 2026-09-25 at the owner's call: it
      dragged every mountain pass into real minutes and made flight's
      switch for the driver, real time down the grade and paced on the
      flat after it. Fuel is billed at the pace, so at one pace a climb, a
      coast and a pulse-and-glide each cost what they should per mile; the
      free energy was only speed gained on one clock and spent on another.
      A Driving mode change made mid-drive now waits until the truck is
      stopped (`PACE_CHANGE_MAX_MPH`). At a faster pace a hill passes in
      fewer real seconds and moves the speed less, the trade a compressed
      map makes.
- [x] **Real time from the brake point, not from the corner call.** The
      call stays time-based; `controlled_turn` now goes on at
      `turn_brake_point_mi` (eight real seconds of reaction and settle plus
      the shed to the advise speed at the keeper's 0.4 m/s²), and
      `Trip::turn_clock` slides the pace down over the three real seconds
      before it, the exit release run backwards. A 30 mph approach that
      crawled four real minutes from a two-mile call now runs real time for
      its last fifth of a mile.
- [x] **A straighten-up key.** Slash, held, applies only the heading half
      of partial lane keeping's steering law (`LaneKeeping::straighten`), so
      the truck points down the road and keeps its place in the lane. A
      bindings-table row, keyboard only: a pad steers on the stick.

### September 23 agent drive into Abilene

An agent drive of `feat/momentum-game-clock`, Aberdeen yard to the Abilene
gate, turned up these on dev's own code.

- [x] **The ramp stop sign.** The terminal servo presses after physics and
      was missing from the frame's `assist_floor`, so the pedal decayed under
      it: 0.43 m/s² against the 0.6 planned, 13 mph sixty feet out, then half
      a pedal. The cap's "released" line is held while the terminal owns the
      stop.
- [x] **Music source.** `roadhouse_synth_state` read the Roadhouse off the
      radio state `with_radio_backend` had swapped out, so Synthesized to
      Original never restarted the rotation.
- [x] **Limit changes ride ROUTE.** The advance "drops to 55" marks the
      limit announced; dropped as stale, it silenced the boundary too.
- [x] **One call per street turn.** The route lead is dropped for a turn
      already called, and a call after the lead keeps only its advise speed.
- [x] **A flushed line's hand-back plays first.** `should_flush` handed
      back a route line not a word of which had been heard, and it was
      requeued behind the line that flushed it, so the road played
      backwards. The hand-back is now spoken ahead of that line
      (`EventSpeechPacer::note_ahead` keeps the newcomer the protected one).
- [x] **Ramp readouts.** The route readout on a destination ramp adds the
      street chain to the gate; U drops highway stops off the highway; the
      unrecorded ramp control is seeded by the exit, not by each stop.
- [x] **Data: the Flying J listed at exit 286A** on the Wichita Falls to
      Abilene leg is the I-20 exit 277 (FM 707) store, placed from 7.5
      miles off this road by its own source note. Two legs pass the store:
      Big Spring to Abilene (I-20) already lists it, as "Flying J Travel
      Center Tye" at exit 277, so the record moved to Lubbock to Abilene
      (US-84, on I-20 for its last miles), which listed nothing there. It
      carries the store's coordinates read from OpenStreetMap, sits at mile
      155.7 by projecting them onto that leg (derived), and the stop snap
      reads exit 277 from its own source. That leg has no interchange
      records, so the ramp control stays seeded.
- (Release gate) **The speed keeper between close street turns.** It built back to
      the zone limit between turns a quarter mile apart (9 to 21 mph), then
      eased in the last 0.07 mile at about 0.3 g. It now holds the next
      turn's advise speed when that turn is inside its own build-and-shed
      distance (`keeper_build_and_shed_mi`; build rate 0.4 m/s2, under the
      0.49 measured with 18 t aboard and 0.94 empty). Pinned: peak between
      the corners at or under the second's number, under 0.2 g into it.

### September 24 realistic interstate exit

A tester said the drive off the highway, the speeds and the slowing for the
ramp, was unrealistic. The owner approved a redesign built on NCHRP Research
Report 1081 (2024) and the Green Book 2018 over the old ramp-speed-on-the-
mainline behaviour.

- [x] **Mainline.** Cruise and exit speed assistance ease at most 10 mph
      under road speed before the gore (`EXIT_MAINLINE_EASE_MPH`, TxDOT RDM
      9.4.4, read); the old floor was the ramp's own number, about 44 mph in
      a 70 lane for the last half mile. The countdown and lane-prep lines ask
      for the lane and the signal only; the gore line and its "Stay under" are
      gone.
- [x] **Deceleration lane.** Crossing the gore starts a lane of Green Book
      Table 10-6 length (all four curve columns now, 40 mph fixed to 320 and
      45 mph added at 385) with the book's own deceleration grade factors
      (0.9, 1.2, 0.8, 1.35), keyed on the corridor limit and the ramp's
      speed. Speed control pauses there, "Exit speed N." is said once, and
      exit speed assistance (or route-transition assistance) brakes to it by
      the curve.
- [x] **Ramp curve and run to the bar.** The ramp's curvature applies only
      in its curve (45 degrees, assumed, at the ramp speed's AASHTO minimum
      radius), which now feeds the load and the tank the way a mapped bend
      does. The ramp past the lane is level (assumed). Gore-to-bar length
      comes from `Trip::ramp_length_mi`: lane, curve, a derived 590 ft climb
      and an assumed 200 ft queue, about 1,200 to 2,000 ft where the flat
      unsourced half mile was 2,640.
- [x] **Per-exit ramp length from OSM.** Each exit carries its ramp length
      per direction, measured along the ramp from where it leaves the
      motorway to where it meets the surface road (or the merge on a
      freeway-to-freeway ramp). It covers 16,882 of 18,165 exits (92.9%),
      median 1,474 ft (5th percentile 735, 95th 3,456); 172 values under
      300 ft and 47 over 1.5 miles were dropped. The OSM length starts at
      the gore, so `Trip::ramp_length_mi` adds the deceleration lane in
      front of it; exits without a length keep the derived default.
- [x] (Release gate) **The exit lane is the deceleration lane** (owner's
      drive, I-70 East to exit 263, partial lane keeping). The old "exit
      lane" was an offset held inside the right lane for miles: already in
      the right lane he was told to steer right, pushed at the shoulder,
      went "set" and "lost", overcorrected across into the left lane and
      steered back onto the right-lane semi his adaptive cruise had been
      following. Now the arming line, the destination callout, the 2 / 1 /
      1/2 mi anchors and the exit speed assistance line ask for the right
      lane only while the truck is out of it. The exit lane opens
      `EXIT_TAPER_MI` (300 ft, derived: Green Book 2018 10.9.6.6.2 parallel
      taper 25:1 on 12 ft) before the gore; the cab says "Exit lane opening.
      Steer right into it." once, the lane model treats the right side of
      lane 0 as a lane line (no rumble), and crossing it takes the ramp at
      once. It stays open, on the real clock, until the gore window closes;
      no steer by then is "You were not in the exit lane." Full lane keeping
      takes it at the gore as before. The exit lane is not a traffic lane:
      entering it runs no mirror check. The lane-open readout flip in the
      same log was the message history being replayed plus a real 3-to-2
      lane drop, each change said once; now pinned stable where the count is.
- [x] **The exit blinker runs from half a mile out** (owner ruling,
      2026-09-24: a driver flicks it on a quarter to half a mile out, never
      miles of blinker; agent drives blinked 7.3 and 5.8 miles to the gore).
      X still commits the truck wherever it is pressed and stays the gate;
      the clicks, for X and for lane keeping on full taking the exit, start
      at `EXIT_BLINKER_MI` (0.5 mi, the last advance guide sign). Armed
      farther out the line says "Signal set for ...", "Signal on for ..."
      once it clicks; a new ontology row names the pair.
- [x] (Found along the way) **Sideswipe window.** `finish_lane_change` called any
      vehicle in the new lane from 0.15 mi behind to 0.35 mi ahead a
      sideswipe, the same clearance the lane-open cue uses. A truck landing
      a few hundred feet behind a car heard it hit. Fixed 2026-12-09 (owner:
      contact needs a vehicle alongside): `TrafficManager::vehicle_alongside`
      calls it contact only when a vehicle's body overlaps the truck's own
      length, with 19 feet at each end. The truck's length comes from the
      hitched trailer program, or the tractor alone running bobtail; each
      traffic class has a body length from its AASHTO design vehicle
      (`body_length_ft`). The lane-open cue, the L key, the hazard call's
      open side, the platoon and the work-zone merge keep the clearance.
- (Found along the way) **Per-exit ramp grade.** The ramp past the deceleration lane is
      assumed level because nothing records its climb or drop. Needs an
      elevation bake (USGS 3DEP) of each exit's gore and terminal nodes.
- [x] **Truck rollover, on ramp curves and mapped bends alike**
      (feat/rollover-model, 2026-09-24). One model (`vehicle/roll.rs`): the
      bend's pull in the truck's own frame, `v^2/gR` less the bank, against
      the static rollover threshold of the load aboard (0.35 g full, 0.70 g
      empty; a ramp curve credited the 6 percent roads are built to, its
      radius having been derived at 8). The ladder is shares of that
      threshold: from 0.857 (0.30 g, the most any advisory is established
      at per FHWA-SA-11-22 3.7, over a full trailer's 0.35) the freight
      shifts, replacing the flat 0.40 g that sat past
      where a full trailer rolls; at 1.0 the truck goes over, the load is
      scrap, and `recover_out_of_service` runs as for any truck that may not
      be driven. The too-fast warning names the speed that costs nothing,
      inside the curve or on the approach once the road left is the Green
      Book's 2.5 s and 11.2 ft/s2 (read), and is heard before any cost; it
      replaced the flat 15 over the sign. Curve and exit speed assistance
      hold under that speed, and the exit assist matrix stays green.
      Also fixed from the same agent drive: leaving the pavement was free
      with the lane-departure warning off, and the ramp curve's engine lean
      went silent with it (the curve is a turn now, like a mapped bend).
- [x] **Partial lane keeping steers through the road's bends** (owner
      ruling, 2026-09-24). The steering cap (`MAX_STEER_LATERAL_G`, 0.2 g)
      bound lane keeping's own correction as well as the driver's key, so
      with curve assistance off a bend ran wide at its own advisory under
      partial lane keeping. Partial now supplies the road's wheel the way
      curve assistance does (`Settings::road_steers_the_bend`); lane changes
      and speed stay the driver's, and lane keeping off stays manual.
- [x] **The assists hold every mapped bend without rolling the truck**
      (test/rollover-assist-sweep, 2026-09-24; the owner's question). A
      sweep (`states_driving_bend_rollover_sweep`) drives twelve bend-dense
      three-mile stretches -- I-70 Floyd Hill and Glenwood Canyon, I-5
      Siskiyou and Shasta Lake, I-40 Pigeon River, I-80 Donner, I-90
      Lookout Pass, US-550 Red Mountain, US-62 Ozarks, US-60 Salt River
      Canyon, CA-299, US-50 -- with bobtail, empty, half, full, and tanks at
      50 and 95 percent, under curve assistance with the driver on the
      throttle, the All preset with cruise, Balanced with cruise, and a
      driver obeying only the number the cab speaks. None rolls and no bend
      moves the load; the assists never hear "too fast", make at most one
      full application per bend, and keep the air up; a driver 10 over every
      sign rolls on seven of the twelve, warned first. It found five faults, all
      fixed: the servo armed only off the spoken call, whose margin (3 mph,
      8 on a gentle bend) sat past where a full trailer goes over, so the
      Siskiyou's 6 percent rolled one at 60 with curve assistance on (it now
      looks ahead on the load's own number); the call itself used that
      margin, so a driver obeying every number spoken rolled on US-550 and
      the Salt River Canyon (it now calls past where the bend costs this
      load, or runs a manual lane wide); a half-full tank's wave was judged
      against a pull still being built, or a gentle bend's tiny one, and
      rolled at 50 and at 23 under its number (judged against the bend's own
      pull, and the rollover pull where the bend asks less); adaptive cruise
      held the throttle against the servo's brake -- half the pedal against
      a sixth, the tanks at 48 psi down US-50 (it caps to the servo's number
      and yields to its brake); and the too-fast warning looked only under
      the truck, so the next of two bends was warned once the load was
      already moving (it looks at both, and prices a downhill bend where the
      truck will be after the reaction time).
- [x] **A half-full tank's swing from one bend into the next**
      (fix/roll-near-misses, 2026-09-24). The plan now counts the swing
      the liquid still carries (`LiquidLoad::planning_overshoot`): its
      energy about where the present pull holds it, as a share of the
      steady shift at the rollover pull, on top of what a bend entered from
      rest leaves. Energy, not position, so the number eases as the wave
      settles instead of rising and falling with it; the position was what
      made the first try brake more. On Lookout Pass the spoken-number
      driver's closest call went from 0.98 of the rollover threshold,
      unwarned, to 0.74 with two warnings, and no bend in the sweep moves a
      load. The sweep now caps every setup but the daring one at 0.90 and
      fails any bend past the warning share (0.857) with no "too fast" in
      the ten seconds before; the highest is 0.85. Curve assistance's surge
      allowance on the approach went on whole the moment the shed passed
      the road's own drag, which chattered the pedal every other frame for
      fifteen seconds approaching a Shasta bend; it fades in with the
      braking now.
- [x] **Partial lane keeping in tight esses with an empty truck**
      (fix/roll-near-misses, 2026-09-24). Three faults behind US-62's late
      warnings: a bend already called stopped the call search, so the
      bends behind it in a run went uncalled until the truck was in them; a
      warning cut off by the next bend's came back after it, naming a bend
      already behind with a higher number, which is the one the driver
      heard last; and a curve call cut off any warning still being spoken,
      which then came back behind it. Calls skip bends already called, a
      warning is handed back only while its bend is ahead or underfoot and
      the truck still over the number, and a call waits behind a warning or
      another call instead of cutting it. The sweep fails any setup but the
      daring one that leaves the pavement; "too fast" warnings to the
      spoken-number driver across the sweep fell from 302 to 231.
- [x] **Adaptive cruise and a half-full tank on a climb**
      (fix/roll-near-misses, 2026-09-24). The surge model, not cruise: a
      slug that reached a tank head rebounded at nearly the speed it
      arrived with and also handed that momentum to the truck, whose lurch
      threw it back harder. Once a wave reached the heads it ran itself up
      to 18 m/s end to end and cost the load with no pedal moving; cruise's
      throttle was only the first kick. The slug now stops against the head
      and the spring runs it back, as liquid piling against a head does.
      Pinned in `vehicle::tests` (the old rebound runs a kicked slug to
      29.7 m/s in a minute); the sweep's Donner cruise run keeps the load
      whole.
- [x] **A rollover goes on the driving record as a crash** (owner ruling,
      2026-09-24). 49 CFR 390.15's accident register lists every accident,
      and 390.5 counts a vehicle towed away; `DrivingRecord::crashes` and
      `crash_times` (nested in `driving_record`, so the cloud validator
      accepts it with no invariants regen) weigh on reputation and the
      safety record as a serious event does, and age out on the same
      window. The Citations and violations list names it "Crash".
- [x] **orinks.net: the public crash count** (orinks-net `743fa38`, live on
      staging and production 2026-09-24). The snapshot carries `crashes` from
      `driving_record.crashes`, the profile page lists "N crash(es)" after the
      out-of-service orders, and the validator checks `crash_times` against
      the career clock like `out_of_service_times`.
- (Found along the way) **Signs priced by the MUTCD, not at 0.30 g.** The curve bake prices
      every advisory at 0.30 g plus bank, so a full trailer at the number the
      cab speaks is 3 mph from going over at 45 and 4 at 65. MUTCD 11th ed.
      2C.59's ball-bank criteria read as 0.26 / 0.21 / 0.18 g
      (FHWA-SA-11-22) and leave it 14 and 20. Repricing that way (stacked
      branch `feat/mutcd-advisories`) calls an interstate slowdown every 25
      miles against the owner's floor of 100 (2026-08-23): the bake's
      minimum radii read low on flat interstates (I-94 Billings to Miles
      City, 1,323 ft, posted 65 in an 80). It needs the radius re-measured,
      or calibrated against OSM `maxspeed:advisory` or HPMS curve class,
      before it can ship.
- [x] **Every assist follows the exit rules.** One matrix
      (`tests/it/states_driving_exit_assist_matrix.rs`: nine assist setups
      by seven ramp kinds, from two miles out to the stop or the gate) found
      and fixed: facility stopping assistance ignoring the ramp curve; the
      run to the entrance on the compressed clock; a clear yield leaving the
      terminal servo's last press held (stopped 270 ft short) and a gap at a
      held yield never released; exit speed assistance pausing cruise for
      0.3 mph over; the street pull-ahead aiming at the mainline's limit; the
      steering lean bending the whole ramp; "oncoming lane" on a one-way
      ramp; the yield unnamed in the take line.
- [x] **A yield's gap is judged at the crossroad** (fix/yield-at-the-line,
      2026-09-24). It was judged about 100 ft past the line, so a gap clear
      at the line could read as "forced". The crossroad now starts 17 ft past
      the yield line (the middle of MUTCD 11th ed. 3B.19's 4 to 30 ft,
      assumed), is two 12 ft lanes (assumed), and a WB-67 (73.5 ft, Green
      Book Table 2-1a, read) must get across it on Long's truck acceleration;
      a gap that holds for that whole crossing is clean, one that closes
      during it is forced (`CrossTraffic::conflict_between`). The same timing
      decides when a yield or roundabout is clear to roll or to pull out
      from a stop. Stop signs still use the four-second look.
- [x] **"Live weather unavailable. Simulated weather in use." repeats every
      few minutes** (agent drive, 2026-09-24; fix/air-and-weather-repeat).
      A retry after a failed fetch read as "loading" while it ran, so the
      source flipped back to fallback after every failed retry and was
      announced again once a minute. A retry now stays unavailable, and a new
      route cell loading while simulated weather is in use is not a source
      change (trip and weather tablet). Said once; "Live weather ready" once
      on recovery.
- [x] **Air ready went false at 62 mph on the mainline** (agent drive D,
      2026-09-24; fix/air-and-weather-repeat). Pedal fanning again: cruise's
      service trim for a lower target switched on at 2 mph over at a
      fifteenth of the pedal, so an exit glide sliding down ahead of the
      truck held it on that edge and the pedal rose about fifteen times a
      second (8 full applications on the reproduced I-20 run, tanks to
      100 psi; now under 1, 120 psi). It now fades in over the mile an hour
      below the edge. Three siblings with the same switched edge, each
      measured pumping on its own bench, fade in too: interactive descent
      control's brake at 8 over its ceiling, exit speed assistance's 0.35 at
      the gore's acceptance, and the curve assist's drums at 10 over with
      the retarder on.
- [x] **The exit drives' speech and sounds** (fix/exit-drive-speech,
      2026-09-24, from six agent drives through signal, stop, yield,
      roundabout and truck-stop exits). The stop-bar ticks and held tone stay
      quiet on a green. The pacer no longer flushes a ROUTE or CRITICAL line
      the player is part way through when nothing else is queued behind it:
      the next line waits, so the take line is not said twice or cut by
      "Light red." A line about a hold at the bar is dropped once the gap or
      the green comes rather than replayed before the release. A mainline
      limit change at the gore is not spoken over the take line. A stop inside
      the held tone counts as a stop at the sign, and "Stopped N short" always
      names N and is said once per stop. Route-transition assistance says one
      line for one approach. U names the destination exit and reads the gate,
      not its zone; C estimates the approach from the road left to the gate.
      The pre-gate warning is silent when facility stopping assistance or the
      keeper already holds the gate's 15; the keeper says "easing" only when
      it is actually slowing; billboards wait out the last mile of an exit;
      the descent advice does not tell a driver with the jake on to press J;
      the jake growl holds through a gap instead of restarting. Adaptive
      cruise holding five over a lowered limit is the documented design
      (`ACC_LIMIT_OFFSET_MPH`, and the driving help: "never holds more than
      five over the posted limit"), left as is.

Streets from the ramp to the facility (owner order 2026-09-24). The data is
baked (`tools/street_chain.py`, `facility_approaches.json` coverage
`streets`), and the drive reads all of it (below).

- [x] **Ramp terminal per exit.** Each exit carries the OSM node its ramp
      ends at, per direction (`Trip::ramp_terminal_node_at`): 18,764 of the
      20,531 directional ramp lengths; a merge has none.
- [x] **Ramp walks end at public roads.** A service stub or driveway
      touching a ramp mid-link no longer stands in for its crossroad
      (Baltimore node 9879536272). Of the chains that failed on it, 65 of 404
      "disconnected" and 74 of 248 "terminal not on the street graph"
      recovered; 313 of the 340 still disconnected are facilities no route
      reaches today at all.
- [x] **One ramp rule with and without --force.** Every exit a run reaches
      is judged from the evidence alone; the bake is a fixed point.
- [x] **A chain from each ramp terminal.** For each leg into a city, the
      labelled exit nearest the city end (the game's own destination-exit
      rule) starts a chain at its terminal, kept whole
      (`World::facility_exit_route`): 3,054 chains, 1,386 of 2,049 routed
      facilities have one; 746 terminal-facility pairs failed (340
      disconnected, 215 beyond the 18-mile limit, 127 terminal not on the
      street graph -- a terminal across a state line from the facility's
      extract, or on a motorroad -- 54 over budget, 8 yard road too long, 2
      no road at the endpoint).
- [x] **Posted limit per street, with its kind** (`Trip::street_limit_at`):
      read from OSM on 49% of exit-chain miles, the state's statutory
      district default on 40%, assumed on 11% (states with no district
      default, and past the driveway).
- [x] **Signals and stop signs along the chain**
      (`Trip::street_controls_between`), read from OSM only: 25% of passed
      intersections and 29% of turns have one on the exit chains; the rest
      are unknown, not free. Signals dominate (35,335 against 1,473 stops,
      880 all-way stops, 203 yields); 531 stops drawn on an intersection
      node with no direction were left out as ambiguous.
- [x] **Driveway** (`World::facility_driveway`): where the chain leaves the
      public street for a service or private way, on 1,968 exit chains.
- [x] **Older city-centre chains matched to the map.** 277 of the 671 chains
      no re-route reproduces got their street detail by reading their own
      streets back off OSM (`tools/chain_match.py`); 270 name a street the
      graph no longer offers, 83 match the names but not the miles, 41 lead
      to a replaced endpoint.
- [x] **Road stops off an exit** (`Trip::stop_approach_route`): 1,005
      chains from the serving exit's ramp terminal to 888 stops' lots (756
      travel centers, 111 fuel stations, 17 service plazas, 4 truck stops),
      893 with a driveway. Rest areas and weigh stations get none: no exit
      is linked to them; 7 routes that never touch a public street are
      recorded on_mainline.
- [x] **Per-street limits in driving** (`Trip::street_zones`): one zone
      per street at its baked limit, joined where neighbours agree; the
      keeper, enforcement, corner advise speeds and the assists read the same
      number. A change is said as "Speed limit raised to 40"; only a drop of
      10 or more is warned, at the highway pacenote's lead. Chains with no
      street detail keep the old single zone and gate zone.
- [x] **The arrival picks its chain by the exit taken**
      (`DrivingState::destination_terminal_node`): the exit chain from that
      ramp terminal when one is baked, the city-centre chain otherwise.
- [x] **The yard from the driveway** (`Leg::local_yard`, `YARD_LIMIT_MPH`
      15, industry practice, assumed for any one yard): no 15 on a public
      street; the driveway is a judged turn at corner speed; the gate
      warning waits for the yard, and a gate standing on the street is
      warned at the braking distance or six seconds, whichever is longer.
- [x] **Street lights and signs** (`driving_events/street_controls.rs`):
      each READ signal, stop, all-way stop and yield plays through the ramp
      terminal's own state (`terminal_gap_mi`): light cycle, cross traffic,
      bar countdown, route-transition assistance, and the keeper pulling
      ahead when facility stopping assistance is on. A green is driven at
      street speed and not spoken past; an all-way stop has no crossroad
      traffic; the ramp terminal's own node is not played twice. Deadlines
      and pickup ETAs plan each street at its limit (`route_planning_limit`).
      The exit matrix gained a street chain with a red light and a stop sign.
- [x] **Street signal timing and progression** (`street_light_plan`): a
      90 s cycle (read range 60-150, assumed), 53 s through green (derived:
      the coordinated phase takes what the side street leaves), 25 s side
      street green (read range 20-40, assumed) where the chain turns at the
      light. Signals along one street share the cycle and are offset for its
      posted limit with a 21 s band (derived from the TTI handbook's worked
      two-way example, 0.23 of the cycle); the light runs on the trip clock.
      Mapped nodes within 0.03 mile are one intersection. Synthetic 10-signal
      arterial, 5 seeds: 0-2 reds at the limit (mean 0.8), 3-5 at half of it
      (mean 4.2). Real Dallas to Abilene Company Yard streets (exit 292B, 14
      mapped signals), every assist on, 20 seeds: 2.55 red stops before, 2.20
      after; most of what is left is the first light of each street and the
      side-street turn. Sourced from FHWA-HOP-08-024 and TTI 0-6402-P1.
- (Found along the way) **Check the street signal numbers against the Signal Timing Manual
      2nd ed. (NCHRP 812).** Its text could not be fetched (the PDF is past
      the fetch limit, the NAP reader serves page images); the cycle, splits
      and band come from the two documents it builds on.
- (Found along the way) **Street controls outbound.** A departure chain drops the READ
      controls, which face the inbound truck. Bake the controls facing the
      other way and play them on the way out.
- [x] **Road stops driven through their approach chain**
      (`begin_stop_chain`, `finish_stop_chain`): at the ramp's end a stop
      with `Trip::stop_approach_route` for this direction swaps to its
      streets like a facility chain -- per-street limits ("access road"
      zones), the same street controls, the driveway turn, the lot at the
      yard's 15 (no chain posts a sourced lot limit) -- and at the lot the
      highway trip comes back at the exit and the stop opens as before. A
      save on those streets saves at the exit. Stops with no chain keep the
      ramp-end entrance. The exit matrix's free-flow truck-stop cell drives
      a frontage road and a lot.
- (Found along the way) **Gate and dock are one point (NOT built; owner has not decided).**
      A real arrival stops at the check-in, drives the yard at 5 to 15 and
      backs into a door. Recorded only; not to be built unasked.
- [x] **81 legs' exit mileage re-derived on their polyline** (they were
      rerouted after their exits were discovered; Charlotte to Knoxville by
      a median 8 miles). `build_interchanges.py --force --only` on the 81,
      read from the June 2026 Geofabrik extracts (the rollback copy, swapped
      in for the bake and back out), then ramp controls, the stop snap, stop
      approaches (`--only`) and the facility chains of the 72 cities whose
      destination exit changed. Four builder faults were fixed first: the
      PBF prefilter boxed route_points (on 7 legs part of the polyline lay
      outside them, 77 percent of Dallas to St Louis), junctions snapped to
      the nearest vertex of an archive that keeps one every few miles on a
      straight (at 200 m that found 5,545 of the 13,841 junctions on these
      polylines), one exit number seen in two states was averaged into a
      mile between them, and a leg
      relabelled for its new road (Denver to Albuquerque, I-25 to US-285)
      was skipped and kept the old road's exits. Re-derived at_mi is
      labelled derived. Results on the 81: 3,082 exits to 3,379; labelled
      exits with no junction of their number on the road, 455 to 0; exits
      given a ramp length 1,940 to 3,313 and a surface terminal 1,826 to
      3,113 (all exits: length 16,253 of 18,165 to 17,626 of 18,462); the
      exit link changed on 154 road stops, and 69 to 114 have a street chain;
      facility exit chains 3,054 to 3,135, turn-level facilities unchanged
      at 2,456. The 19 exits still over 0.75 mi from a junction are split
      interchanges whose two directions sit 1.5 to 1.9 mi apart, averaged
      into one record like every other exit on the map.
- (Found along the way) **Lane segments on the 81 legs were not re-baked.** The lane
      bake reads live Overpass, not the June extract this bake used. Its
      only tie to exits is keeping a lane-count stretch under 0.3 mi within
      0.4 mi of an exit: 50 such stretches there now sit at no exit. Re-bake
      them with the next lane sweep.
- (Release gate) **In-town and rural statutory limits kept apart.** An untagged street
      takes the in-town district default only inside the boundary its
      state's code keys on (Census 2020 Urban Areas for a density district,
      incorporated places for corporate limits); outside it, the state's
      rural default for a numbered highway or a local road
      (`tools/statutory_rural.py`, 49 cited rows; the median 55 where a code
      sets none, labelled assumed). Each fill records its `limit_basis`. IA
      175 by the Love's off I-35 is now 55, not 20. 2,115 street segments
      (1,185 mi) changed.
- (Found along the way) **Minority speed tags on a street.** 995 filled streets (1,286 mi)
      carry an OSM maxspeed on some of their own ways but under half their
      miles, so the fill wins for the whole street. Splitting a street into
      read and filled stretches needs a per-stretch limit in the record.
      (The Wichita Falls "Waurika Freeway" 30 is not this: the chain drives
      the untagged frontage road; the 55 and 70 tags belong to the TX 79
      main lanes, which share the name. 24 filled streets share a name only
      with a freeway.)
- (Found along the way) **3,630 road stops have no decided exit**, among them every travel
      center the stop snap could not link; they get no street chain.
- (Found along the way) **394 older chains still carry no street detail** (above).
- [x] **How far to the signalled exit, on demand.** Owner, driving: "When
      the signal is on for the exit, I should be able to see how far away
      from the exit I am." With the signal on for the destination exit or a
      stop's exit, Space ends with that exit and its distance and U leads with
      it; neither is spoken unasked, and both drop it on the ramp.
- [x] (Release gate) **Street lights off for 1.9, and the live drive's
      street faults** (owner decision after the live drives into Abilene and
      Ardmore, `fix/street-lights-live`). Street lights and signs sit behind
      `STREET_CONTROLS_IN_PLAY`, road stops' streets behind
      `STOP_STREETS_IN_PLAY`, both false; no code or data is removed, and the
      street-control and truck-stop-street tests switch them on as the 2.0
      suite. Road stops' streets are off because most exits have a ramp end
      baked one way only (3,456 of 18,165 have both), so the Love's at Baird,
      I-20 exit 307, had streets eastbound and none westbound; the builder
      fix is on `feat/street-lights-2-0` and needs a re-bake
      ([2.0](#street-traffic-controls)). Also: a street zone is never spoken
      as a zone (`spoken_zone`); G says "Nothing steep ahead" with under a
      mile to scan; route lines raised in the same instant queue whole
      instead of each purging the one before and handing it back to be said
      again; and a corner taken under its speed settles at once. Its grace
      only defers a miss now: the Ardmore yard's off-the-ramp line held its
      first corner for 71 s (its words at the slowest modelled voice) while
      the truck drove the next two, 0.05 mile apart, and all three tones
      sounded together 0.2 mile on.

### September 24 descent control into Denver

Two live drives of I-70 east from the Eisenhower tunnel, a 76,000 lb truck on
Balanced. Descent control said it was holding 85 (the set speed) and then 77
on the 7 percent; the agent's run held 45 by its own words and ran to 55, the
automatic upshifting on the downgrade; the retarder walked 3, 0, 2, 1, 2, 1
inside half a minute; the G key called the 7 percent pitch "running 2 miles"
and then "for another 10 miles". A bench of the owner's run reproduced it: 68
to 72 mph down the 5.8 and the 7.0 on a tenth of the drums, the retarder never
raised, drums past 300 C, the box cycling ninth and tenth at the retarder's
rev ceiling.

- [x] (Release gate) **A safe descent speed, derived.** `TruckState::safe_descent_mph`
      runs the Grade Severity Rating System's rule (FHWA-RD-79-116, read) on
      the truck's own heat model: the highest multiple of 5 mph (MUTCD
      2B.13, read) at which the drums, holding what gravity leaves after
      drag, rolling and full engine brake in the gear an automatic holds,
      settle under GSRS's 500 F limit (read) or the shoes' own fade line.
      Derived numbers for the default truck, set at the top of the steepest
      grade inside the advisory's look-ahead:
      40,000 lb none up to 10 percent; 60,000 lb 45 at 8, 30 at 10;
      76,000 lb 65 at 5.8 and 6, 45 at 7, 30 at 8, 20 at 10;
      80,000 lb 65 at 6, 30 at 7 and 8. Descent control at every level but
      Off caps cruise there, raises full engine brake at once on such a
      hill, snubs past the number, snubs to keep the retarder's gear short
      of the protective upshift while a stage is on, keeps the snub through
      a shift, and never fuels against the retarder. The box holds its gear
      while descent control holds a grade, the way it does under a brake
      application (no pre-select without a stage on), and a retarder
      pre-select lands 100 rpm (assumed) under its ceiling. Past the held
      gear's top, the revs 100 rpm under that ceiling, the retarder answers
      as it would past the number. The bend sweep caught the first version
      pumping: it pre-selected a bobtail down into sixth with no stage on,
      and guarded a gear with no retarder in it on a snub every two seconds
      (Siskiyou, Red Mountain, Salt River; up to 1.1 applications a bend,
      now under 0.7). Over the number on the downgrade above a steep pitch, the
      retarder goes to full before the drums join in; the bench had the
      drums alone take the truck from 63 to 45 on the 2.4 percent above the
      7.0. The same run now holds 60 to 65 down the 5.8 and 43 to 46 down
      the 7.0, drums under 220 C, air at 100 psi or more, no upshift. D
      names the number "for the grade".
- [x] (Release gate) **The retarder no longer hunts.** Cruise steps a stage at a
      time, drops one only when well under its number and never with a
      steep pitch in sight, and waits 12 s (assumed) before stepping back
      the other way; the J key's manager gets the same reversal time and
      works to what descent control holds, not the set speed.
- [x] (Release gate) **One length per grade.** The G key's "for another" reads the
      same run as the grade look-ahead's "running".
- [x] (Release gate) **"Descent control holding N" once per number,** with no
      clock, and only for a number of descent control's own: the hill's,
      Interactive's 55, or a brake's capture. A grade that needs none is held
      at cruise's speed without a line; the same run said "holding 70" on a
      65 road, the limit plus five.
- [x] **Colorado's dead traffic feed is no longer fetched** (benched until
      the 2.0 keyed-feeds item).
- [ ] (2.0) **Two brake-heat lines.** The retarder comes up where the drums
      alone would settle past fade (400 C), while the safe descent speed
      works to GSRS's 260 C. On the 4.5 percent below the 7.0 the drums
      alone hold 50 mph at 76,000 lb and pass 200 C in a mile. Pick one
      line, or show why two are right.

### September 30 carrier pages

- [x] **A page per carrier on orinks.net** (`/freight-fate/carriers`): each
      company carrier's wage plan, dispatch leanings and favored freight, a
      side-by-side comparison, and what every carrier gives its drivers
      (fleet tiers, sponsored training, reputation and reposition pay, the
      owner-operator buy-in). The profile's Carrier line links to its page.
      Every figure rides the invariants export (`carriers`, `companyPay`),
      so a wage-plan rebalance needs an invariants regen to reach the site.

### October 1 lane keeping moves right for its exit

- [x] (Release gate) **Lane keeping on full moves to the right lane for an
      exit it is taking** (owner's drive, Kenosha to Chicago on I-94, All
      assists, urgent-only speech). He pulled out to the middle lane around
      truck traffic three miles from exit 50B; lane keeping held the middle
      lane through the gore and the exit was missed, then missed again on
      the loop-back, whose line had promised "lane keeping will take it".
      Full lane keeping only ever took the exit lane from the right lane and
      never moved there, and the one line that asked the driver to (the
      countdown's request to tap into the right lane) is cut by quiet and
      urgent-only speech. Now `keep_right_for_exit` moves one lane right at
      a time from `EXIT_KEEP_RIGHT_MI` (the 2-mile anchor) into a lane the
      lane-gap clearance calls open, says "Changing to the right lane for
      the exit.", and waits out a dodge in progress. The tap requests on the
      full-mode approach lines are gone.
- [x] **Lane keeping on full passes a slow vehicle** (owner ruling, same
      drive: braking to the speed of a slow car with a lane open beside it
      is not what a driver does). On a vehicle-ahead hazard call with a side
      open, `pass_for_hazard` starts the change at the call, which now says
      "Slow car right ahead. Passing on the left." (`passing_hazard_call`,
      carried on the event as `pass_message` with `open_side`). Left wherever
      left is open; right only where it is the one side. The lane-tap
      allowance already in the hazard window means emergency braking holds
      off while the pass lands, and the arrival is "In the left lane, passing
      the slow car." `update_pass_return` moves back once the lane-gap
      clearance calls the home lane open, which it cannot while the passed
      vehicle is still ahead or alongside. Not inside `EXIT_KEEP_RIGHT_MI` of
      an armed exit, and not for objects in the lane; partial and off are
      unchanged.

### October 1 seasons

Owner, October on I-94: a chain-control CB call and "Install snow chains" in
the pause menu, with no snow and no chain law. An audit of everything keyed
on the season or the date found more.

- [x] (Release gate) Chain law keyed on grade alone: 218 legs in 35 states
      and DC carried chain-law areas, Texas, Alabama and Wisconsin among
      them. Areas now need a state in `CHAIN_CONTROL_STATES` (CA, CO, ID,
      MT, NV, OR, UT, WA, WY; read from each state's chain-control program).
- [x] (Release gate) The chain-control post stood all year, staffed half
      the time, so the CB called it on dry pavement and its trooper watched
      for anything else. `sync_chain_posts` keeps it on the route only while
      `chain_law_level` is above zero.
- [x] (Release gate) Any visual or scale post could cite "running the chain
      control without chains" wherever it snowed. The road sample now needs
      a chain-law area at the truck, the same test as the entry citation.
- [x] "Install snow chains" in every pause menu; now only with snow or ice
      under the truck or a chain law posted.
- [x] With the live calendar, real snow was turned into rain outside
      Dec-Feb; the season guard now applies only to the independent career
      calendar.
- [x] Out of season, snow turned into rain, so the colder a March night the
      surer it rained ("rain, 14 degrees"); now overcast. Freezing rain stays
      unguarded: a March glaze on the Great Lakes is real, and the hard gate
      itself is the open item below.
- [x] A real winter warning reached a career in July on its own calendar,
      spoken and posting a chain law; winter alerts now need
      `winter_fits_calendar`.
- [x] Live-calendar weekdays were counted on 2001's calendar, three days off
      2026's (`real_weekday_name`), and a leap year shifted every date from
      March 1 a day late (`real_clock_game_hours` now maps month and day).
- [ ] (Found along the way) Simulated snow is allowed only Dec-Feb
      everywhere, so a simulated Colorado chain law can only happen then,
      though March is Denver's snowiest month (NWS Boulder) and CDOT has
      trucks carry chains on I-70 Sept 1 - May 31. Replace the hard gate
      with per-region windows.
- [ ] (Found along the way) The chain-law sign and the 580-dollar fine are
      Colorado's (Level 1 / Level 2) in every chain-control state; WYDOT,
      Caltrans R-1 to R-3, WSDOT and ODOT each word theirs differently.
- [ ] (Found along the way) Roadcheck is fixed to May 13-15; CVSA sets it
      each year (2026: May 12-14). A table of announced dates for the live
      calendar, and the blitz flag re-read when the date changes mid-drive.
- [ ] (Found along the way) Dawn, day, dusk and night are fixed hours all
      year, so a December 6 PM in Chicago is "day". Derive them from
      latitude and date (NOAA solar calculator).
- [ ] (Found along the way) `Trip.career_hours` is the raw career clock, so
      weekend traffic and weekend scale closures follow a weekday that
      matches neither calendar. Not spoken.
- [ ] (Found along the way) Simulated work zones run the same in January as
      July (northern DOTs build April to November); deer strikes have no
      November peak (IIHS: twice the yearly average); holiday billboards use
      loose windows ("Happy Thanksgiving" any day Nov 22-28).

### October 9 player-suggested stations

Owner, from a player asking to add stations: suggestions with automatic
vetting, and a station list that updates without a game release. The Radio
app's Suggest a station (and orinks.net/freight-fate/suggest-a-station)
sends a name and stream address, plus call sign, state, city and frequency
for an AM or FM station. orinks.net plays the stream's first seconds,
checks it against the shipped dial and earlier suggestions, and puts what
passes in the owner's daily station digest. Accepted stations are the
community station list the game downloads at launch and keeps in the saves
folder; a drive adds them after the shipped dial, which wins every
collision.

- [x] Suggest a station in the Radio app; community stations on the dial.
- [x] Control V pastes into every text field.
- [x] An accepted AM or FM station is placed at its licensed transmitter
      from the FCC's records when it is accepted, and plays on the AM and
      FM band near home; one the FCC does not list stays on the web band
      and is asked about again weekly.
- [x] Accepted stations ship in every build (`data/radio_community.json`),
      copied from the site as each build is cut, so a first or offline launch
      has them too. (The daily job that committed the copy to dev could
      not get past dev's required checks; the build folds it now.)

### October 9 achievement sweep

(Found along the way) Owner: "Been Everywhere" fired at fourteen regions while the map has
sixteen. A sweep of every badge trigger against the map and the job board
as they stand now found three more stale ones.

- [x] Been Everywhere, For Real counts the map's own region list and needs
      all of it; a region name a save kept from an older map no longer
      counts. Its copy says "every region" so it cannot go stale again. The
      catalog digest and the invariants export moved with the copy.
- [x] Grossed Out at the Scale House needed 24 tons of cargo, and dispatch
      clamps every load to what a stock rig carries under 80,000 lb (about
      21.8), so nobody could earn it. It now needs a load within a ton of
      that ceiling.
- [x] The Mother Road counts the twelve Route 66 towns the map gained
      (Bloomington and Springfield IL, Rolla, Springfield MO, Joplin,
      Tucumcari, Gallup, Holbrook, Winslow, Kingman, Barstow, Victorville),
      and Shadow of the Giants counts the redwood towns (Ukiah, Willits,
      Fortuna, Eureka, Crescent City) alongside Santa Rosa and Chico.
- [x] Short speed-limit dips off the highway (owner, 2026-10-17, from the
      Mark's feedback research): 31 postings where the route ran over a
      ramp or a side street fold back into the highway's limit at load.
      See [October 17](#october-17-speed-limit-dips-off-the-highway-found-along-the-way).
- [ ] Re-run the limit screen on the owner's machine for California,
      Florida, Iowa, New York, North Carolina, Texas and Virginia from their
      state extracts, which were too large to bring into the session.
- [ ] The dwell filter drops real village zones (14 of 38 checked).

### October 10 a way out of the training fleet (Found along the way)

A player asked whether a career started at Great Lakes Training Transport
was stuck there. It was: no company driver ever changed carriers, and the
termination notice promised a way back up that did not exist. Business
status now lists the other three company carriers for a company driver at
Great Lakes once they reach level 4 (Regional Company Driver, where
dispatch already moves a driver to the regional fleet) with full dispatch
trust and no pay advance outstanding. One bar for both kinds of driver: a
trainee meets it by finishing training, a driver who was let go by
rebuilding what cost them the last seat. The move keeps level, record,
money and home terminal; only the pay plan and dispatch change. Great Lakes
stays a starting choice.

- [x] Move to another carrier from Business status at the training fleet.
- [x] Employed company drivers can change carriers between loads. Browse
      nearby offers or separately review offers that move home, including
      across the US–Canada border. Great Lakes keeps its graduation gates.

### October 17 speed-limit dips off the highway (Found along the way)

A scan found postings where the limit drops and comes back within a short
span, US-19 between Albany and Tallahassee going 55, 45, 55 over 0.2 miles
among them. The load-time dwell filter already drops nearly all of the ones
under half a mile; 311 drop-and-return postings under 2.5 miles still play.

A hand check of 100 of them against OpenStreetMap (research note
`speed-limit-artifacts.md`, 2026-10-17) found length does not separate real
zones from artifacts: real town zones ran 0.2 to 2.3 miles, artifacts 0.2 to
2.5. What separates them is whether the leg's own highway carries the
posting. Every artifact was the route geometry leaving the highway (an
interchange ramp, a city street) or, among the ones already dropped, one way
tagged differently from its neighbours. Bridges and lane-count splits
produced none.

`tools/screen_limit_artifacts.py` asks that question of all 311 against the
state extracts (derived: nearest way carrying a maxspeed within 40 m, every
0.02 mile) and names 133 in `limit_artifacts.jsonl`. The loader folds a
named posting unless a village landmark or a town checkpoint sits within a
quarter mile, which keeps 102 and folds 31 (10 percent); the baker prints the
count. On the sample this folded 5 of 9 artifacts and none of 49 real zones.
Seven states came from an older way cache rather than their extracts; on
the other 43 the two inputs fold the same 31 postings.

- [x] Name off-highway postings offline; fold them at load with a place guard.
- [ ] Re-run the seven states from their extracts on the owner's machine.
- [ ] The dwell filter drops real village zones: 14 of 38 checked drops were
      Duncan NE, Cascade ID, Elliston MT, Hebo OR, West Point NE and others.
      Enforcement reads the same profile, so no ticket comes of it; the
      zone simply goes unannounced. The village guard there reads village
      landmarks only, and most towns are town checkpoints.

### October 17 speech that keeps up with the road (Found along the way)

A blind player on a Mac wrote that the speed limit sometimes changed faster
than his speech could follow, and that the shift countdown ran by
unrealistically fast on a long trip. He asked to hear before the trip how
much shift time he had and how full the tank was. A third of the posted
limits in the map are under a mile long, so at 10x a posting can be gone
before its line ends. The countdown fired three marks for each of two
clocks that end in the same sleep, with the alarm tone every time.

- [x] A limit line cut off and handed back speaks only if its number still
      governs the truck.
- [x] The end of a zone shares the limit lines' spacing when it raises the
      limit; the open-road check names the new limit once the window opens.
- [x] Driving time and the duty window count down as one, by the nearer.
- [x] The route summary at pickup plans from the driver's current shift.
- [x] Job details carry Trip hours, driving time left, and fuel with range.
- [x] A posting the truck leaves before its line could be spoken is not
      announced, warned of ahead, or charged, and the dash stays quiet in it.
- [x] One countdown notice per limit: one hour out on Relaxed, two on
      Standard, all three marks on Real time. None for a limit the trip
      ends inside, and the alarm and rumble only for a violation.
- [x] The loaded departure line says driving time left and fuel, and
      names a break, a sleep or a short tank when the run needs one.
- [x] The Driving mode help and the manual say Relaxed passes about ten
      minutes of road and clock per real minute.
- [ ] A governor that eases the pace where postings cluster (decided:
      later, after the reporter tries the rest).
- [ ] Short down-and-back-up postings that are mapping artifacts: sample
      them against real signs, then screen at load if the sample supports it.
- [ ] The event pacer assumes 13 characters a second whatever the speech
      rate, so a slow Mac voice falls behind; measure the rate it should use.
- [ ] Bridge expansion joints and passing under overpasses (same report).
- [x] A driver window and climate controls (same report); see the next
      section.

### October 17 the driver window and the cab climate (Found along the way)

The same player asked to open the window and run the heater or the air
conditioning. Z lowers or raises the driver window, Alt Z steps the fan
(off, low, medium, high) and Shift Z switches heat and air conditioning;
each press is confirmed in a word or two, and the status screen names the
cab only when it differs from a fresh one. It is pure ambience: no fuel,
fatigue or comfort effect, because neither has a source the game could
cite and he plays to relax. With the window down a wind rush rises with
the square of road speed, panned to the driver's side, and the tires, rain
and weather wind come up about 4.6 dB over the two seconds the glass
travels. The fan runs only with the engine. Nothing is saved: every drive
starts with the window up, the fan off, and heat or air conditioning by
the outside temperature.

- [x] Driver window, fan and heat or air conditioning at the wheel.
- [ ] The four cab sounds are synthesized placeholders (window motor, wind
      rush, blower, compressor clutch); the owner's ear should pick
      recordings to replace them under the same keys.
- [ ] The engine keeps its sealed-cab filter with the window down; a
      crossfade to the "window cracked" variant `cab_filter` already
      describes would let the engine open up too.
- [ ] A passenger window (Shift Z is taken; it would need another key) if
      players ask.

### October 27 dispatch stops bouncing (Found along the way)

The owner asked whether it was realistic that a load north is followed by
a load straight back south, nearly every time. Half: real freight runs in
lanes, but a planner rarely sends a truck straight back where it came
from; a tour is a loop. The game bounced because every board weighted
destinations by closeness alone with no memory of where the truck came
from, and the lane memory it had was one-directional (Dallas to Oklahoma
City never slowed Oklahoma City to Dallas) and only reordered assigned
dispatch, not the board a senior driver picks from. The design and the
comparison with real dispatch are in `docs/dispatch-realism-design.md`;
the owner chose the small fix for 1.9 and the regional freight model for
2.0.

- [x] The city the truck came from is on about one board in three after
      a delivery (a weight could not do it: at the low levels the nearest
      city takes nearly every draw however it is scaled, so the return is
      gated off the other boards by the board's own seed), and cities
      behind the truck draw down toward half, so careers trace loops. Lane
      memory counts both directions, and the straight return is never the
      assigned load or the cursor's load while another unlocked load is on
      the board. When it is on the board it is a choice, and a town with
      fewer than four cities in reach keeps it every time.
- [ ] Freight with a geography and a dispatcher who plans ahead: the 2.0
      bullets under [the working week and home](#20-in-progress-featcareer-20----the-working-week-and-home).

### October 24 Mall of America (Found along the way)

The owner asked whether the Mall of America was on the map. It was not, so
it is now a delivery stop in Minneapolis, near Bloomington, at the mall's
own position read from its OpenStreetMap footprint. It is the first stop of
a new type, the mall: it receives retail, general, electronics, food and
refrigerated loads and ships nothing. Real freight goes through the mall's
service loading dock off Killebrew Drive, after an inspection at its
security gate (Mall of America events handbook, 2023; Radisson Blu loading
dock instructions, 2026). OpenStreetMap does not map that dock, so the stop
has no endpoint record and arrives by the short scripted access road, like
most stops. Interstates 35 and 94 carry a billboard for it on the way into
Minneapolis.

- [x] Mall of America delivery stop and the mall stop type.
- [x] Mall of America billboard on the Interstate 35 and 94 approaches.
- [ ] The real way in. The game sends every Minneapolis delivery off at the
      city's own exit near downtown, about nine miles north; a real truck
      takes Interstate 494 to 24th Avenue, then Killebrew Drive to the
      security gate. That needs a stop to choose its own exit, then a
      street chain from the Interstate 494 ramp built the way the facility
      chains were, once that tool is ported.

### October 22 repository size and security audit

- [x] Update unpacking: the zip reader moved to a release that refuses
      entries and links pointing outside the update folder, and TLS
      libraries and root certificates were bumped past this month's
      advisories.
- [x] The apply script escapes the install folder, so a folder named with
      a percent sign (Windows) or a dollar sign (Linux, macOS) no longer
      sends the update somewhere else.
- [x] The browser only opens http and https addresses; the activation
      address comes from the site and is checked before it is opened.
- [x] Third-party GitHub Actions in the release jobs are pinned to commits.
- [ ] (Found along the way) Release signing: the updater trusts GitHub's
      HTTPS and the asset checksum GitHub publishes. A signature checked
      against a public key in the game would survive a compromised release
      upload.
- [ ] (Found along the way) History rewrite: about 440 MB of the 800 MB
      repository is music deleted in August 2026; a filter-repo pass
      measured 346 MB. It needs a force push and fresh clones, so it waits
      for the owner.

### October 27 All assists takes the closed lane and the scale (Found along the way)

The owner asked for All assists to do the driving jobs that lead to
violations (2026-10-27: "it should switch lanes and handle not crashing
into the barrels"). An audit of what full lane keeping still left to the
player found two: speed, following distance, bends, corners, exits, passing
and the ramp lights were already the truck's.

- [x] (Found along the way) **Full lane keeping leaves a lane a work zone
      closes.** It rode the closed lane into the barrels: damage, the
      barrel citation and a serious violation. `update_closure_merge`
      moves into the open lane from a mile (or 20 real seconds) before the
      taper, says "Changing to the left lane for the lane closure.", and
      eases the cruise under a vehicle holding the gap so it can drop in
      behind it, the way the co-driver already did. A pass, a move right
      for an exit, and the move back from a pass no longer go into a lane
      the zone ahead closes. A move left out of a right-lane closure counts
      as a pass, so the truck keeps right again once the right lane is open
      past the zone (the first agent drive rode the left lane on to the CB's
      keep-right grumbling). The taper and barrel warnings on full say
      "Waiting for a gap" instead of "Move to".
- [x] (Found along the way) **Full lane keeping takes open weigh
      stations.** It signals for an open scale that wants the truck
      (`lane_keeping_signal_for_scale`), as it takes the destination exit,
      and with facility stopping assistance on the truck brakes to the bar
      and the scale opens. A signal the player cancels stays cancelled.
- [x] (Found along the way) The same agent drive heard "Over the limit of
      35 miles per hour" and then "of 25" on adaptive cruise, coming off
      65 into Wausau on WI-29: the cruise eased for the drops but reached
      each one still over it. A limit-drop overspeed on All assists is a
      speeding observation the driver did nothing to earn.
      Fixed: the truck's physics runs on the real clock and only the road
      it covers is compressed, but the lookahead sized the braking
      distance and its quarter-mile margin at real time. Both now scale
      with the pace, as the setpoint walk already did; at ten and twenty
      times cruise reaches 35 and 25 at or under the cap
      (`transcript_driving_cruise_limit_drop_compressed`).
- [ ] (Found along the way) On full lane keeping with the cruise off, the
      closure merge cannot drop back behind traffic: the ease only works
      through the cruise. Rare on All assists, where the speed keeper arms
      the cruise.

### November 13 fatigue bands and the nod-off (Found along the way)

PR 1 of the fatigue redesign (`docs/fatigue-design.md`, approved by the
owner 2026-11-11) built the bands and the nod-off with no new costs. PR 2
(2026-11-13) added parts 2, 3 and 5, and PR 3 (2026-11-13) parts 4, 6
and 7.

- [x] (Found along the way) **Four fatigue bands.** Rested, worn, drowsy
      and severe, entered at 40, 60 and 80 and left only 5 points under
      the entry. Entering worn plays one quiet yawn and says nothing;
      drowsy and severe keep their sound and line. A jump over several
      bands gives only the cue of the band landed in. The Tab status
      screens name the band with the number from worn up.
- [x] (Found along the way) **The nod-off is one machine** (awake,
      nodding, recovering, and the misses toward the forced stop), and
      every other demand on the driver waits on it in one place. It and
      the band are saved with the trip, so a resume no longer resets the
      count and the misses or replays a band cue. The agent server's
      `status` reports `alertness`, `nod` and `nod_misses`; `scenario`
      takes `fatigue`, and a `nod` tool opens a nod on the live drive.
- [x] (Found along the way) The city terminal judged "slept before it got
      bad" at 70 and a rest stop at 80, for the same achievement. Both
      now use the severe band.
- [x] (Found along the way) The night-hours line on the job details and
      the departure line (design part 3): "About 4 hours of night
      driving.", leaving now and driving straight through on the local
      clock, nothing for a daytime run. Job details carry it with hours of
      service off too, where it is the one planning line left.
- [x] (Found along the way) On-duty time that is not driving builds
      fatigue at a third of the driving rate (part 2): stopped at the
      wheel, and every on-duty block at a stop, a dock, a scale, an
      inspection, a repair or chain work, on the road and in town. The
      third is assumed tuning.
- [x] (Found along the way) Rest by the hour, and stimulants as a loan
      that comes back when it wears off (part 5). Proper sleep and the
      co-driver's bunk take 8 points an hour, poor sleep 5 down to 30. The
      coffee break and the energy drink and five-cent coffee lend their
      lift for two hours (the drinks, their buff's time); a second one
      before then lifts nothing. The loan rides in the save's buff list,
      so cloud backups need no new field. Both rates are assumed tuning.
      A lift that wears off during a sleep comes back silently, since the
      rest result reads the fatigue; one that wears off in any other stop,
      or in the loop back after driving past the receiver, comes back on
      the first moment at the wheel with its line, which waits out a busy
      voice and is heard before the band cue it causes (agent playtest,
      2026-11-13).
- [ ] (Found along the way) Tune the on-duty rate and the sleep rates
      against real careers after the owner's listening pass (design
      "Tradeoffs").
- [x] (Found along the way) Tired work is slow work (part 4): fueling,
      the walk-around (on the road and at the terminal), chain install,
      removal, repair and tightening, and pulling into a stop, a pickup or
      a dock take 10, 25 or 50 percent longer at worn, drowsy and severe
      (5, 12 and 25 with relaxed pacing), rounded to the minute. Every row,
      help line and result line that reads those minutes reads the longer
      figure; the fuel row's help now reads its minutes. Docks, mechanics,
      shops, officers, scale wave-throughs and buying a chain set keep
      their times.
- [x] (Found along the way) Owner listening fixes: repeated energy drinks
      explain that there is no additional lift; terminal fueling uses the
      same fatigue slowdown as roadside fueling, including partial fills.
- [x] (Found along the way) An officer can see it (part 6): the scale's
      inspection lane, a roadside inspection or log check, and a traffic
      stop at severe end in the fatigue out-of-service order after the
      stop's own result, never on top of an order the stop already gave,
      and not with enforcement bypassed. With relaxed pacing the first one
      in a career is a warning, kept in the career's stats map so cloud
      backups need no new field.
- [x] (Found along the way) The dispatch rest call (part 7): "Too tired to
      drive safely" while drowsy or severe on a load, once per load and
      not on a team load whose co-driver has hours. The appointment moves
      by ten hours plus the drive to the nearest stop with parking (10.5
      hours when none is known), and the load pays its base rate. The
      third call inside seven days, and each after, costs the same trust
      as declining a load. The calls are kept in the career's stats map;
      the spent call rides in the trip save, and the agent server's
      `status` reports `rest_call`.
- [ ] (Found along the way) Tune the slow-work percentages, the rest
      call's fallback 10.5 hours and its two free calls a week against
      real careers; all are assumed.
- [ ] (Found along the way) Chain controls and the felony stop do not
      apply the severe-fatigue order: a chain control speaks on the road
      without a stop screen, and the felony stop ends the run. Decide
      whether a chain-control officer should.
- [ ] (Found along the way) Lane wander for manual steering at drowsy and
      severe, pending the owner's listening pass of the rest of the
      redesign (design "Considered and left out").

### October 26 the road to the 2.0 nightlies (Found along the way)

The plan from 1.9.5 to the first 2.0 nightly, agreed by the owner on
2026-10-26 (planning doc in the project; three agent-server street drives
behind the streets part). The 2.0 side is under
[2.0 planned](#20-in-progress-featcareer-20----the-working-week-and-home).

Rules set that day:

- **Stable on main, one nightly channel on dev.** Never a second tester
  channel: the dev snapshot is the alpha/beta channel for whatever dev
  is. When `feat/career-2.0` merges into dev, the same nightly starts
  building 2.0; the `1.9-tester-*` tag name stays (renaming it strands
  every tester already on one; see the workflow's note) and the workspace
  version goes to 2.0.0 in the merge commit so a snapshot reports itself
  truthfully.
- **The switch.** Dev is switched when 1.9.6 is tagged, no tier-1 report
  is older than a week, and the 2.0 branch has taken a dev sync that
  passes CI as a PR against dev. Then the branch merges into dev. A 1.9
  fix after that lands on main and ships as 1.9.7 from a tag on main.
  Amended 2026-11-14: 1.9.7 ships from dev first, then the switch; see
  [November 14](#november-14-the-road-to-197-and-the-20-beta-found-along-the-way).
- **PR #515 stays on dev** for 1.9.6: rebase after #514, an agent-server
  drive, merge. The same `osm-speed-limits` command runs again on 2.0
  with Canada in the bounding box.
- **The map stays in the game and is re-read monthly** (owner,
  2026-10-26, design note "Keeping the map current" in the project). No
  streaming: it would end the deterministic drive the transcript tests
  and the battery assert, and raw OpenStreetMap is not playable without
  the derivation and screens. No separate map pack: the baked
  `world.ffdata` is about 7 MB inside a 35 MB slim update, and its format
  version ties it to the binary anyway. Instead one `cargo tools
  osm-refresh` command runs every layer tool over a planet cut, and a
  monthly routine runs it and opens a pull request against dev; detail
  under the [map audit](#map-audit-seven-layers-one-planet-cut-rust-tools).

1.9.6, ship when the tier-1 list is empty:

- [x] Crashes on facility streets with assists on (issues #513, #516,
      #517; one tester, 1.9.5, Lynchburg and Staunton, Virginia). The
      2026-10-25 snapshot writes the native crash into the log, and #517's
      names it: an access violation inside Windows' own speech library
      (`sapi.dll` +0x15A44) while the separate SAPI event voice was
      speaking, about three seconds after a turn instruction, with no new
      speech call from the game in between. #516 died at the same moment
      on an older build with no crash handler. Every other SAPI player
      drives these streets without it, so it points at this tester's
      SAPI voice or Windows build. The crash line now also gives the
      thread and the call stack (PR to dev, 2026-10-26); asked the tester
      for their Windows version and SAPI voice, and to try the OneCore
      event voice. Fix once the stack names the caller. If the stack
      lands in SAPI's own audio output rather than a voice's engine,
      Prism's SAPI rewrite (master e7097c7, 2026-10-26, unreleased:
      synthesis on its own thread, played through XAudio2) avoids that
      path; it needs a prismer release or a patched fork, then a Hearken
      bump. Done 2026-11-15: prismer and prism-sys 0.1.6 (crates.io,
      2026-11-10) carry the rewrite, and the game moved to them with a
      lockfile change only. SAPI now renders each line into memory on its
      own worker and Prism plays it, so SAPI's own audio output, where the
      crash was, is no longer used. Not reproduced (one tester's machine),
      and the tester has not confirmed it; the issues are closed.
- [x] Co-driver crawls at 20 after planning a handover stop, then hands
      over out of hours (issue #518). The tester's log (not icy) showed
      the stop plan was sound: a work zone on a 5.8 percent downgrade
      handed cruise to the speed keeper while descent control held the
      grade, descent control stayed marked as holding with no cruise, and
      the co-driver braked to its floor of 20 every three seconds for the
      rest of the shift. Ending cruise now ends descent control, and the
      co-driver brakes for a grade only under cruise. The owner also ruled
      (2026-10-27) that the speed keeper is for streets and facility
      approaches only: cruise now holds highway work zones and heavy
      traffic at their limit, so that handoff no longer happens at all.
- [x] (Found along the way, #518) On ice the co-driver judged a stop's
      reach at 50 while the weather held the truck at 20, so a far lot could
      be planned and never reached. Reach now follows the weather's pace,
      and a plan the weather puts out of reach is dropped for a nearer lot.
- [ ] (Found along the way) A slept shift is passed at the posted pace
      whatever the weather, so on ice the truck covers miles in the jump
      that it could not drive live.
- [x] (Found along the way) The co-driver kept a cruise speed set under a
      higher limit: 70 into Indiana's 65 for trucks. They now tap it down.
- [ ] Co-driver damages the truck (issue #492).
- [x] Engine brake citation seconds after the zone warning (issue #531).
      Any pause in the bark (throttle, a gear change) cleared the grace
      window, and the next bark was cited at once. The pause now holds the
      grace clock; only switching the engine brake off ends it.
- [ ] Game stops responding when the player switches windows (report
      2026-10-21, answers asked for).
- [x] Speed limits re-read from October OpenStreetMap (PR #515).
- [ ] Tier 2: lane keeping moving to the open lane at a closure (issue
      #496); the Mall of America exit; the Arch Linux PipeWire build
      (issue #501).
- [ ] Hygiene: Hearken pinned to main; contributor PRs #512 and #334
      merged or closed with a reason; the owner's listening pass; release
      signing before the tester pool widens.

Not in 1.9.x: map changes beyond the speed-limit re-read, street lights
and signs, road stops' streets, Canada, every 2.0 feature. Translations
keep landing on dev one language per PR.

What the street drives found (Dallas into the Abilene yard with all
assists; the Abilene yard to the I-20 ramp with the realistic preset and
with everything off):

- With assists, five to ten street miles hold no traffic, no light, no
  sign, no pedestrian and no cross street with anyone on it; the on-ramp
  is the first place anything else exists.
- Turn commitment is speed only: a driver who never steers makes every
  corner if slow enough, and a missed one costs a silent lap of the block.
- The departure stage forces the speed keeper on, so a true no-assists
  departure cannot be staged through `start_at` today.
- Three "Found along the way" items above: the keeper trailing a posted
  drop, silent damage, the rural 70 posted on a boulevard.

### November 21 the co-driver past their hours (Release gate)

A tester's problem report (2026-11-19, a dev snapshot, a 1,256-mile team
load): handed the wheel with 85 minutes of his own driving left, Dan chose a
lot 21 miles on by a flat 40-mile look that never read his hours, ran out
five miles short, and a trooper's log check during the braking fined the
player 400 dollars and put the load out of service for ten hours, which made
it late. The note said "You had driven past the 11-hour driving limit". After
the order a stale flag handed the sleeping player the wheel at 43 miles per
hour with "Their hours are up", which the order had made untrue.

Fixed 2026-11-21:

- The shift is one state machine, `ff_core::sim::team_shift`, in place of
  three flags; a reset of the co-driver's clock opens the shift again. The
  agent server's `status` reports it with the co-driver's minutes left, and
  `scenario` stages the co-driver's own counters.
- One function chooses the lot that ends a shift the hours limit, for the
  live drive and the slept-through one: only a lot the time left, less the
  15-minute lead, reaches at the co-driver's pace. The lot is judged again
  every frame. With five minutes left and the truck not on the lot's ramp
  they brake to a stop on the shoulder (the stop from 75 takes 2.3 minutes
  of clock at the Standard pacing). The co-driver map sweeps assert the
  logbook at the wheel is never in violation while the co-driver holds it.
- `start_at` takes `lead_mi`, and after a scenario that staged the
  co-driver's counters it stages a team load, so the agent server can drive
  a hand-over near the receiver.
- Every hand-back for the hours or a break due is made stopped, at a lot or
  on the shoulder.
- When the hours end the shift before the player's rest is in and the
  player's own hours reach the receiver, the co-driver hands back awake
  instead of the player sleeping out the rest. This narrows the 2026-10-21
  rule; Orinks can overrule it.
- The hand-over rows give the time when the co-driver's hours end the shift
  ("Hand the wheel to Dan for 1.2 hours and sleep"), and the Driver screen
  gives the co-driver's rest and driving left while they are in the sleeper.

### November 20 speech on the wrong sound device (Release gate)

A player's problem report (2026-11-20, a tester snapshot, Windows 11 with
several sound devices): SAPI and Windows OneCore voices came out of their TV,
while game sound, NVDA and the built-in voice played on the default device.
Prism 0.1.6, on dev since 2026-11-18 and not in 1.9.6, plays those two voices
itself, SAPI through XAudio2 and OneCore through an AudioGraph, and opens
"the default" with no device named. Game sound and the built-in voice open
the console default by name.

Fix on review (2026-11-20): the game carries a patched copy of prism-sys
0.1.6 under `vendor/prism-sys` that names the console default device for both
voices, falling back to the old call if the device cannot be named. When the
named device is unplugged, or the default changes, the next line opens the
new default. The copy goes when a prism-sys release names the device itself.
Proven on the owner's PC (2026-11-20) with a probe that lists which device
holds the program's sound while it speaks. With the default device and the
default communications device set to different devices, both voices played
on the communications device before the patch and on the default device after
it.

### November 29 duty status as a state machine (Found along the way)

A driver on the public list kept going off duty and back on, and it looked
tied to pausing. Pausing had kept drivers on since September 14; the churn
came from four other places. The terminal after a delivery reported nothing,
so a driver was signed off 20 seconds into choosing the next load. The pickup
dock reported nothing either, so a driver dropped off between the deadhead
and the loaded leg. The half-hour idle rule read only the list line's text,
which changes every 5 percent of the run: at real-time pacing that is over an
hour on a long haul, so a rolling truck was signed off and listed again at
the next pause. And on a phone the Paused post waited out the 15-second
change throttle while the system suspended the app.

Fixed 2026-11-29: duty is one enum, `ff_core::online_duty` (Off, On,
PauseHeld, Paused, AtTerminal, Leaving, Away), with one `next` function and
a transition table test; the presence service only syncs what it says. You
are on duty from the start of a drive until you quit to the main menu, close
the game, or nothing happens for half an hour. The truck covering ground is a
sign of life, so a real-time haul stays listed; beats after one carry
`alive: true` for the site's own idle filter. A pause under a minute tells
the site nothing. The terminal lists "At the terminal" after a drive this
session, and the pickup dock its own three lines. The app reaching the
background posts Paused at once on the worker. The agent server's `status`
has a DUTY line (state and clocks), and `duty_clocks` sets the clocks.

- [ ] Whether the terminal counts as on duty is open with the owner; if it
      does not, the terminal's report is the only part that changes.
- [ ] The site half (`alive` keeping a rolling row inside the 30-minute
      filter) takes effect when orinks-net's dev reaches main.

### November 22 a verified restore clears its own cloud status (Found along the way)

A native Nov 21 tester restored the newer cloud career successfully, then
returned to the Cloud backup menu, which still said that a newer copy was
pending. The stale status belonged to the cloud service rather than the
individual slot screen.

Fixed 2026-11-22: slot-specific statuses now retain their career name, and a
verified restore clears only that career's status. A failed restore keeps its
warning, and restoring another career does not erase an active conflict.

### November 21 a chain law follows the road (Found along the way)

A player in a chain-law state was told to chain up while the weather read
cloudy; the chains then broke on dry ground and damaged the truck. All-season
tires were not the cause: winter tires count only at Wyoming Level 1.

- [x] The law follows the road. Snow on the road at the truck posts Level 1,
      ice posts Level 2, and a bare road (dry or wet) posts nothing whatever
      the alerts say; a blizzard, ice storm or freezing rain warning only
      raises a posted Level 1 to 2, and a watch raises nothing. Real chain
      controls are posted on road conditions (Caltrans R-1 to R-3; CDOT
      posts Level 1 "when snow is covering any part of the traveled portion
      of pavement on an ascending grade"). This retires the 2026-10-17 rule
      that chains wore as on snow inside a posted control, since a posted
      control now means snow or ice underfoot. The board's pre-acceptance
      reminder reads the same rule.
- [x] Two explicit state machines in `ff_core::sim::chain_control`:
      `ChainControl` (the law: clear or posted at a level, moved only by
      `Trip::refresh_chain_control`, which the frame, every stop that moves
      the clock and every fresh read of the alerts call) and `ChainSet` (the
      chains against the road: stowed, on snow, on bare road, broken; it owns
      the half-mile bare-road run). `truck.chains_on` and the snap flag stay
      the physics' inputs. The agent server's `status` reports both
      (`chain_control`, `chains`), and `scenario`, `start_at` and a new
      `weather` tool force the simulated sky.
- [x] New lines: "Chain law lifted." when the law lifts for an area whose
      sign was called (a truck held at the chain control hears the officer
      instead), and "Bare road. Stop and take the chains off." after half a
      mile of bare road with chains on, at quiet verbosity too. With Facility
      stopping assistance on, "Bare road. Taking chains off, about N minutes
      on duty." replaces the old chain-off line, inside a chain-law area or
      out of one; "Leaving chains on. Another chain area in ..." is gone.
- [x] Putting chains on holds the simulated sky's change timer (the timer
      counts wall minutes while driving, and the install takes none); live
      weather still polls. Before the fix, 500 seeded chain-ups starting ten
      minutes into a snow segment ended the snow 92 times in a 30-minute
      install and 187 times in a 48-minute one, most often to cloudy.
- [x] The manual's "Level 1 chain law accepts winter tires or chains" was
      wrong for every state but Wyoming; Winter driving now says which states
      chain a truck at Level 1.

### November 20 pavement and structures from HPMS (Found along the way)

The road seams planned for the outside ambience made up their jointed and
smooth stretches and put bridge joints at river crossings, because the map
had no pavement or bridge data. `cargo tools hpms-pavement` now writes
`corridor.pavement` on each leg from FHWA HPMS (the same national layer as
`hpms-traffic` and `hpms-terrain`): runs of like surface (`asphalt`,
`jointed_plain_concrete`, `asphalt_over_jointed_concrete` and the rest of
the Field Manual's Item 49 codes, by name), mean roughness and faulting where
HPMS has them, and bridges, tunnels and causeways (Item 4), each marked for
the directions it holds. ff-core parses it (`data::pavement`), bakes it
(container format 11), and `Leg::pavement` resolves a spot by direction.

How it reads a leg: every mainline row near the archived road (functional
systems 1 to 5) is projected onto it and must run along it, so crossing roads
drop out; where rows overlap, the highest class nearest the road wins, which
keeps Texas frontage roads off I-35. Bins of 0.005 mile, each way, merge into
runs. Nothing caps how many rows a leg reads.

Provenance: the class and the structure are read; the mileage is derived (the
projection), and so are roughness and faulting means. Where the leg drives
the non-inventory side of a divided road that HPMS reads nothing of, the
inventory side's reading within 250 m is applied to it and marked
`inventory_side`: that is an assumption, and the layer's meta and the
builder's printout count it apart. Each structure keeps HPMS's own length
(`hpms_mi`, read) beside its derived ends, and the load flags one whose span
disagrees by more than 0.05 mile, without changing it. Load screens drop a
run off its leg or ending before it starts, a structure longer than any of
its kind on the map (bridge 25 mi, tunnel 3, causeway 25), and two miles of
runs each under 0.2 mile (two carriageways interleaved).

Coverage (whole map, 2026-11-20): all 1,285 legs carry the layer. The
surface is read on 91.3% of 140,698 leg miles (mean of the two directions),
0.9% of those assumed from the inventory carriageway; the rest is left
empty. 58,930 surface runs and 81,066 structures (80,942 bridges, 113
tunnels, 11 causeways). The load screens drop none; 2,275 structures (2.8%)
are flagged for a span off their HPMS length. Each tree grew about 10 MB.

Five-leg dry run, gaps and oddities:
`/mnt/project-files/ambience/pavement-dry-run.md` in the project files. After
a `reroute-leg`, re-read the leg with `hpms-pavement --only from:to --write`;
the reroute drops the layer and says so.

### November 20 seams and joints from the pavement layer (Found along the way)

The road seams made up their jointed stretches and put bridge joints at river
points. They now follow the pavement layer (`Leg::pavement`), and the surface
state says which it is following: `RoadSurface::Read` (the layer's class and
faulting under the truck), `Invented` (only where the layer reads nothing), or
`Held` (a staged scenario, which wins over the layer). The agent server's
`status` reports it as, for example, `road_surface jointed, read
jointed_plain_concrete; structure bridge 0.28 mi`.

Which surfaces have seams follows the Field Manual's groups: jointed concrete
(codes 3, 4, 9, 10) has full seams, asphalt over jointed concrete (7) has
softer ones (its joints reflect through as cracks; the 0.5 factor is assumed),
and asphalt, continuous concrete and unpaved have none.

Faulting on the whole map (2026-11-20). Jointed concrete: 14,729 runs, 22,305
miles; 13,145 runs (21,237 miles, 95%) carry a faulting value and 1,584 runs
(1,068 miles) have none. Over the runs with one, in inches: 10th percentile
0.00, 25th 0.01, median 0.03, 75th 0.05, 90th 0.10, maximum 0.8. By the 23 CFR
490.313 classes: good (under 0.10) 11,779 runs and 19,835 miles, fair (0.10 to
0.15) 867 runs and 1,159 miles, poor (over 0.15) 499 runs and 244 miles. Asphalt
over jointed concrete: 10,547 runs, 21,404 miles, only 1,949 runs (7,351 miles,
34%) with a value, nearly all 0.00 (median 0.00, 90th percentile 0.02; 8 runs
fair, 9 poor): HPMS barely measures faulting through an overlay. So jointed
concrete scales its seam by class (good 1.0, fair 1.25, poor 1.5; the class
boundaries read, the factors assumed, no value counted as good), and the
overlay keeps its one level. No hit asks the sound engine for more than 1.0
after the drive axle gain, the faulting factor and the bank's own level
variation (`HIT_CEILING`).

Bridge joints come from the layer's bridges and causeways each way
(`Trip::bridge_joint_spans`); a tunnel has none. Route miles pass 10 or 20 times
faster than the wheels, so two rules thin them, both assumed for the ear: no
joint on a structure under 0.05 mile (`MIN_SPAN_MI`; that drops 67,366 of the
81,066 structures, nearly all culverts and single overpasses), and none within
1.5 real seconds of the last one heard (`MIN_JOINT_GAP_S`), which also decides
whether the far end is heard: at 65 mph a bridge is heard at both ends from
about 0.55 mile at standard pacing and 0.27 mile at relaxed. A river point with no structure within
0.15 mile keeps an assumed joint at each edge of its span, outside the gap rule,
as before; one with a structure takes the structure's ends only. The water under
the truck still follows the river points (`sim::outside::Water`).

Seam spacing: 4.4 to 4.8 m, centred on the 15-foot (4.6 m) panel of US
jointed plain concrete (FHWA Technical Advisory T 5040.30, January 2019), with
the spread assumed. Orinks chose it by ear from a recording on 2026-11-20 over
the first 14 to 18 m. At highway speed that is about six seams and twelve axle
hits a second, so a seam's drive hit now lands after the next seam's steer
hit, and the controller pulses for a seam at most every 0.25 s
(`SEAM_RUMBLE_GAP_S`, assumed) so the pulses stay separate. The game-mix
recording at this spacing peaked at -1.6 dBFS, so `SEAM_LEVEL` stays at 0.5.

What stays invented: the spread of the spacing, every level and factor, the
thinning numbers, and the stretches where the layer reads nothing. `start_at` stages `bridge` and `jointed` from
the layer.

### November 22 bridge decks and concrete build years (Found along the way)

The tire whine on concrete grooved across the lane and the hum of steel
grate decks need to know, for any mile, what the tire is on. Neither HPMS
nor the National Bridge Inventory records a surface's texture, so the
answer is labelled by how it is known.

- **Decks: READ.** `cargo tools nbi-decks` (run after `hpms-pavement`)
  puts each National Bridge Inventory record carried on a structure onto
  the pavement layer's structure when its point lies within 60 m of the
  archived road, inside the structure or within 0.02 mi of its ends, and
  its length within 0.05 mi of the structure's span; the best length fit
  wins. Each tolerance is calibrated in `nbi/decks.rs`. Whole map:
  21,611 of 26,770 structure crossings of 0.05 mi or more, counted each
  way, have a deck (80.7 percent): concrete 15,595, asphalt 3,391, other
  2,604, open grating 21. Seven open gratings are kept, each checked by
  hand: the Main Street Bridge in Jacksonville, Brickell Avenue in Miami,
  US-31 at Manistee and Charlevoix, Cape Fear Memorial, Bridge Street in
  Newark and US 40 in Zanesville. On a movable bridge the grating is the
  movable span, derived from the record's span count and longest span and
  centred on the structure. The Mackinac Bridge stays as NBI codes it.
- **Concrete build years: READ; grooves on pavement: DERIVED.** Exposed
  concrete runs carry HPMS Year_Last_Construction and YEAR_LAST_IMPROVEMENT.
  The rule (`data/pavement/grooves.rs`): built 1980 to 2005 (FHWA
  T 5140.10 of 1979 to T 5040.36 of 2005), not improved since, never in
  California; Michigan from 1975, Wisconsin from 1978. Whole map: 12,385
  of 25,279 concrete miles carry a build year (49 percent) and 3,380 are
  grooved by the rule (13.4 percent). Of the dated miles, 3,492 were built
  after 2005, 668 before the start year and 4,645 improved since.
- **Grooves on concrete decks: ASSUMED.** A concrete deck of 0.05 mi or
  more is taken as grooved across the lane, except in Iowa, which cuts its
  decks along the lane. That comes round about 5.5 times per 100 route
  miles. A shorter deck, or a bridge no record matched, defers to the
  pavement around it.
- Load screens drop a grating span outside its bridge, a deck on a tunnel
  and a year outside 1900 to the HPMS year; none fired on this write.
- **Texas placement (Found along the way).** On Austin to San Antonio the
  layer's bridges sit 0.1 to 0.35 mi before NBI records of the same length,
  the gap growing along the leg (16 bridges, median 0.28 mi). The other
  dry-run legs agree to within 0.01 mi. NBI's points sit on the archived
  road, so the Texas HPMS section geometry is what is off. The match was
  not widened to cover it; that leg's bridges mostly have no deck, and its
  joints play early.
- Dry run notes: `/mnt/project-files/ambience/whine/data-dry-run.md`. After
  a `reroute-leg`, run `hpms-pavement --only from:to --write`, then
  `nbi-decks --only from:to --write`.

### November 21 the dispatch board in posted order (Found along the way)

The owner reported on 2026-11-21 that from about level 8 the last load
on the board was always the best one to take. The board was sorted
shortest first and pay follows miles, so the last row paid the most on
80 to 84 percent of boards from level 6 (99 percent at level 3). The
recommendation marked the shortest load not on a lane just run, with a
label from the career stage that said nothing about the load. Design:
`docs/dispatch-realism-design.md`, November 21.

- [x] The board lists loads in the order dispatch posted them, a
      shuffle from the board's own seed, saved with the board. A relayed
      load and a load held for a rest take the farthest load's row; the
      playtest lever's forced load is the last row.
- [x] Dispatch recommends by take-home per hour of the whole trip on
      the driver's current clock, sleeps included, and the row says why:
      best pay for the hours, best net for the hours (owner-operators),
      or most room on the deadline (standing slipped). Training is
      unchanged. Two loads within 5 percent of each other recommend
      nothing. Assigned dispatch uses the same score for its queue.
- [x] The board's mode, accept gate and recommendation are one state
      machine in ff-core (`dispatch_board`), and the agent server's
      `status` reports them on the board.
- [x] Hot loads and flexible deliveries (2026-11-21): 15 percent of loads
      are hot (25 percent more pay, the tightest deadline the board
      already allowed), 30 percent are flexible (10 percent less, a wide
      deadline), drawn from the load itself. Average pay moves under 1
      percent. No published expedited premium was citable, so the numbers
      are labelled assumed. A feature landing during the 1.9.7 fixes-only
      stretch: the owner put it in 1.9.7 on 2026-11-21 as the last feature
      before stable.

### November 24 calendar month in full Vietnamese dates (Found along the way)

In Vietnamese, `Date: June 29, summer` renders as `Ngày: June 29, mùa hè`,
while standalone `June` translates as `Tháng Sáu`. The full-date line still
keeps the month in English.

### November 16 exits inside a work zone (Release gate)

A player's problem report (2026-11-16, a tester snapshot): they signaled for
a truck stop inside a work zone, the right lane was closed, the truck could
not get back into it, and it drove past the only stop before their break was
due. Every exit is taken from the right lane, and the zone's side was drawn
without looking at the stops, so a right closure over a stop's exit made that
stop unreachable. On dev's data a sample of 210 trips (42 routes, 5 seeds)
placed 605 lane closures, and 86 of them closed the right lane over an exit.

Fixed 2026-11-16: once a run's work zones are placed, simulated and reported
alike, a right closure whose taper or zone covers an exit (from 2 miles before
it to 0.4 past) closes the left lane instead. Every stop counts, scales and
rest areas included, and so does the destination exit. Only the side changes,
after every seeded draw, so nothing else on the route moves, and a resumed
drive gets the same answer because it rebuilds the trip from its seed. The
same sample now has no right closure over an exit
(`sim_work_zone_exits_stay_open`).

- [x] (Found along the way) A truck stop's 5-mile call could go unheard
      when the voice was busy: on Cleveland to Dothan (seed 4), three agent
      drives never heard "Pilot Travel Center Seville at exit 209A-B in 5
      miles", one of them with no exit signaled, so a driver could not plan
      the stop. Fixed 2026-11-16, and driven again: the call now plays after
      the billboard that was being read, before the construction call. The
      mechanism: a stop notice waits for the spacing between roadside lines,
      and that path dropped the notice's priority, so it reached the voice as
      chatter and was thrown away as stale. It now keeps its priority, and,
      like a stop notice that never waited, it is spoken only while the exit
      is ahead and, when it asks for the signal, only while the signal is off.

### November 14 the road to 1.9.7 and the 2.0 beta (Found along the way)

The owner asked on 2026-11-14 for a clear path to 1.9.7, with
`feat/career-2.0` going to the beta channel once it is out. That changes
the switch rule of October 26: 1.9.7 is cut from dev the way 1.9.6 was,
and the 2.0 branch merges into dev only after the 1.9.7 tag. A 1.9 fix
after the merge lands on main and ships as 1.9.8 from a tag on main.

Rules on dev until the 1.9.7 tag:

- **Fixes and translations only.** No new feature starts on dev.
- **No map data edits.** A trial merge of dev into `feat/career-2.0` on
  2026-11-14 conflicts in 81 files, 26 of them map shards, so a leg
  edited on dev now is edited again in the sync. The open map items
  above (the straight-line legs, the legs beside their interstate, the
  Tri-State tolls, the Chicago fuel stop, the whole-map layer run) wait
  for 2.0.

On dev since 1.9.6:

- [x] Fatigue redesign parts 2 to 7 (PR 624): on-duty time, sleep by the
      hour, stimulants as a loan, the night-hours line, slow work, the
      officer's order and the dispatch rest call.
- [x] Enter accepts a facility arrival from a full stop, and the gate
      names the parking brake (PRs 627 and 628).
- [x] Five-by-Two takes a full 10 hours asleep (PR 630).
- [x] No damage goes unspoken (issue 533): leaving the pavement always
      plays the rumble strip and says the damage on the way off and, if it
      rose, on the way back, whatever the lane-departure warning; the chain snap and the forced stop asleep
      say it too; runaway damage starts above 90, clear of cruise's top
      set point of 85, and a runaway speaks when it starts and ends.
- [x] The Tab radio screen lists every Freight Fate station, Channel 3000
      included, and the stations in range (owner, 2026-11-17). It read the
      first 16 receivable stations, and the Freight Fate group is 20, so it
      never reached a local station. The streams that play everywhere are
      one count line pointing to the Radio app.

Release gate for 1.9.7:

- [x] A work zone's closed right lane no longer covers an exit
      (player problem report, 2026-11-16;
      [November 16](#november-16-exits-inside-a-work-zone-release-gate)).
- [x] Sound comes back after the sound device drops (Hearken PR 69, then
      game PR 626, both merged 2026-11-14). A player reported 1.9.6 going
      silent with a Bluetooth headset. Driven in the cloud with the sound
      service killed twice. No one has run it with a real headset on
      Windows; the owner has none to test with and merged it for players
      to confirm.
- [x] A co-driver never drives past their hours, and hands back stopped
      (tester problem report, 2026-11-19: a fine and a late load;
      [November 21](#november-21-the-co-driver-past-their-hours-release-gate)).
- [x] SAPI and OneCore speech play on the default sound device again
      (player problem report, 2026-11-20;
      [November 20](#november-20-speech-on-the-wrong-sound-device-release-gate)).
- [x] The Windows Defender detection a player reported on 2026-11-14.
      The Windows build is not code signed. Before the tag, the release
      candidate's Windows files are scanned and come back clean, or the
      detection is reported to Microsoft as a false positive and the
      downloads page says so. A code-signing certificate costs money and
      is the owner's decision. Scanned on 2026-11-22, after the tag: the
      published 1.9.7 Windows zip (hash matching `checksums.txt`) and
      its 24 extracted files came back with no threats on the owner's
      PC, Defender signatures 1.463.411.0, real-time protection on. One
      PC's scan does not rule out the cloud detection another player
      saw; signing is still open.
- [x] Cloud backup and restore of a sealed career. 1.9.6 was the first
      stable to seal saves, and nobody had restored one from the cloud
      since. An agent ran it on production with the desktop tester build
      and two saves folders on 2026-11-18. It found a stale computer's
      manual backup saying the cloud copy matched (PR 690) and a first
      restore warning about a save that was not there (PR 682). The
      re-check after those fixes is the tests; the owner's own check on
      their account is not recorded.
- [x] A week of tester play on the fatigue changes, which reached the
      snapshot on 2026-11-13: tag no earlier than 2026-11-20 unless the
      owner's listening pass (the yawn at worn, whether the numbers feel
      fair) clears them sooner. A tier-1 report against them restarts the
      week. The week passed with no such report.
- [x] Vietnamese fixes for English leaking into turn, speed limit and
      resume lines (PR 625, Đào Đức Trung): merged, credited in the
      notes.
- [x] Pin the dispatch test that failed the scheduled snapshot of
      2026-11-09 (bullet under "1.9 in flight"; PR 631). The release build
      runs the tests, so a test that fails one run in some can fail the
      tag.
- [x] Release steps as for 1.9.6: the `## 1.9.7` notes with Highlights,
      dev synced to main by PR, the final dev snapshot as the release
      candidate, the packaged save check from 1.9.6, orinks-net dev
      merged to main (it carries the reworded Five-by-Two badge), and the
      tag pushed from the owner's PC on the owner's word. Done
      2026-11-21: sync PR 712, tag `v1.9.7` on its merge commit. The
      packaged 1.9.6 Linux build made a career and saved it mid-drive;
      the packaged release candidate resumed that drive, saved the
      career and opened it again.

In 1.9.7 if they are ready, never holding it:

- [ ] PR 603 (prismer 0.1.5, a build script change with the same speech
      sources): merge after a green dry run, or leave it for 2.0.
- [x] The cruise dial speaking every step while held (bullet under "1.9
      in flight"): won't do, the dial stays as it is (owner, 2026-11-14).
- [ ] Issue upkeep: close 590, 496 and 501 (fixed in 1.9.6) and 605
      (fixed on the site); close PR 629, which PR 630 replaced; ask the
      reporters of 519 and 492 to try 1.9.6, which redid controller
      detection and logs the cause of every damage.
- [x] The Tab radio screen folded into the Radio app (owner, 2026-11-21):
      a Local stations list (Freight Fate stations, playlists, favorites
      and terrestrial stations in range, with distance) tunes on Enter or a
      double tap, and the app front page names the streamer-safe state.

Not in 1.9.7: guest drivers (PR 577, a draft waiting on the site), the
ramp-end dock moving onto the gate's state enum, lane wander at drowsy,
the fatigue tuning passes (after testers have played a few weeks), the
over-rev on a heavy cruise resume, and every map item.

What stands between the 1.9.7 tag and 2.0 on the beta channel, on top of
[The first 2.0 nightly](#the-first-20-nightly):

- [x] Sync dev into `feat/career-2.0` through a PR against the branch.
      The first sync (PR 632, merged 2026-11-14) took dev through PR 625
      and carried the November text rewrite to the 2.0 lines. The second
      (2026-11-21, after the 1.9.7 tag) took dev at 1.9.7 and moved the
      branch to version 2.0.0 (`2.0.0.dev0`), so an alpha build reads as
      newer than 1.9.7. Left over from them:
  - [x] About 620 spoken lines per language have no translation on the
        branch (598 in Spanish), nearly all 2.0's own lines (Alaska,
        Canada, cattle, the home terminal). Translate before the beta.
        Done 2026-12-11 with the release gate.
  - [x] 58 of 1,349 legs carry no county lines: the Alaska, British
        Columbia and Yukon legs, and Bellingham to Blaine both ways. The
        county layer reads only the archived U.S. route shapes, which these
        2.0 legs do not have (the Alaska legs keep their route points in
        the corridor instead), and Canada needs its census divisions. The
        sync filled the six 2.0 legs that do have an archived route.
        Done 2026-12-23: every leg that touches Canada carries runs from
        the archived routes, Canada's at each province's own level
        ([Canadian regions](#december-22-canadian-regions-on-alt5)).
  - [ ] Four toll legs keep 2.0's researched fares with dev's re-placed
        toll points (Indiana Toll Road legs 8 and 25, Pennsylvania
        Turnpike legs 13 and 19). Check the Pennsylvania entry plaza 2.0
        cited (Carlisle, exit 226) still fits dev's re-routed leg 13.
  - [x] Branch protection on `feat/career-2.0` requires only the
        changelog check, matching dev (changed 2026-11-14).
- [x] Sealed saves: 2.0 opens a sealed 1.9.7 career and copies it forward
      into `2.0/profiles`, leaving the 1.9 original playable and unchanged.
  - [x] 1.9.7 refuses a career from a newer release line, local or cloud,
        without changing it or setting it aside. The career stays listed.
- [ ] One alpha build from the synced branch before the merge. The
      snapshot workflow already builds `feat/career-2.0` on the alpha
      channel by hand, and no alpha has been published yet, so nobody
      outside an agent drive has played 2.0. The owner plays it first;
      the merge into dev follows.
- [ ] Live cattle ships to beta with its sounds unrecorded; recording
      them spends ElevenLabs credits and waits for the owner's approval.

### November 4 traffic at the road's own pace (Found along the way)

The owner's US-219 drive, Buffalo to Jamestown (2026-11-04): "Slow box
truck 0.5 miles ahead, at 48" and, forty seconds later, "Slow box truck
0.4 miles ahead, at 42" while they crawled to the exit. The log showed the
second call going out with the truck already slower than the box truck
(39.9 against 41.5, cruise easing for a limit drop), and the crawl itself
was the 30 limit. Underneath: a third of all traffic ahead was born into a
"slow" role that ran 3 to 10 under the posting, with a flat 4 to 10 more
off every vehicle born in rush hour, as fixed miles per hour kept into
every town -- 15 to 23 in a 30 zone. The census sweep
(`states_driving_traffic_rate.rs`, 2,082 miles, 5,670 sightings) measured
15 percent of traffic under 80 percent of its limit, and seven of the eight
times traffic forced the truck to brake were that role, four of them in a
town at 15 to 23 mph. Design: the doc "Realistic traffic pass: design"
(project thread, 2026-11-04).

- [x] Speeds are a share of the posting: 88 to 108 percent for ordinary
      traffic, 105 to 115 for passers, re-read under the wheels as before;
      governors and the climb model unchanged. The slow role is no longer
      drawn, the flat rush draw is gone (rush hour is denser, not slower;
      jams pace from their zone), and the floor is 85 percent of the limit.
- [x] A slow call means the truck is gaining on the vehicle by 5 mph or
      more, judged when the call is spoken, whatever the vehicle was born
      as; a cruising semi at 62 caught at 70 is called like any other. A
      vehicle not called is not marked announced.
- [x] Cruise's "Traffic ahead, slowing" stays quiet for a vehicle the slow
      call named within the last mile; the notify tone still plays.
- [x] Freeway turn-offs move to the first interchange at or past the drawn
      mile (within 15 miles); off a freeway the drawn mile stands.
- [x] The hazard call names the vehicle's class ("Slow semi right ahead");
      it said "Slow car" for every slow vehicle and "Steady truck traffic"
      for every cruiser, whatever they were.
- [x] Census sweep after the first three slices (same 2,082 miles, 5,546
      sightings): traffic under 80 percent of its limit fell from 15
      percent to 2 percent, forced brakes from 8 to 2 (both a car at 88
      percent of a 25 zone with the sweep's truck still at 58), with the
      bubble as full as before (0.56 against 0.58 vehicles per mile).
- [x] Slice 4, vehicles that see each other (`platoon.rs`): a faster vehicle
      moves over to pass a slower one where the road has a lane with room
      in it, by the same clearance the L key reads, and comes back once
      clear; where there is no lane, or no room, it drops in two seconds
      behind and holds that gap, so a platoon forms behind a slow truck on
      a two-lane road and a freeway pass is heard. The truck is an occupant
      like any other: traffic behind it passes it or waits, and nothing
      moves into its lane inside the sideswipe window.
- [x] Census sweep after slice 4 (same miles, 5,605 sightings): forced
      brakes still 2, the bubble as full (0.57 vehicles per mile), 5 percent
      of sightings out of their lane passing something slower and 16 percent
      holding a gap behind what is ahead; traffic under 80 percent of its
      limit 3 percent (vehicles queued behind a slower one count here now).

<a id="20-planned-featcareer-20----the-working-week-and-home"></a>

## 2.0 in progress (`feat/career-2.0`) -- the working week and home

### 2.0 at a glance (trimmed 2026-12-07)

The owner trimmed 2.0 on 2026-12-07. This list is what 2.0 still owes;
each line links to the section that keeps the detail. Landing a gate
item ticks it here and in its section. Open "Found along the way" items
in the sections below stay open and do not block 2.0.

**Release gates**

- [x] orinks.net takes the 2.0 profile fields in production and one live
      2.0 backup goes through
      ([blocker](#working-week-and-home-terminal),
      [first nightly](#the-first-20-nightly)). Checked 2026-12-11: a public
      profile backed up on 2026-12-10 names a 2.0 carrier and a 2.0-only
      Quebec city.
- [ ] An alpha from the synced branch that the owner plays before the
      merge into dev
      ([November 14](#november-14-the-road-to-197-and-the-20-beta-found-along-the-way)).
- [x] The roughly 620 untranslated 2.0 lines per language, before the beta
      ([November 14](#november-14-the-road-to-197-and-the-20-beta-found-along-the-way)).
      Done 2026-12-11. The count had grown to 1,034 to 1,049 empty lines
      per language. About 800 a language are now translated. 252 lines the
      game never speaks are marked to stay empty: agent status words, data
      check messages, source notes and weather feed keywords. No language
      has an empty spoken line left.
      Reopened 2026-12-24: 658 lines per language were empty again, about
      260 of them phone gesture lines, and a Spanish Canadian start spoke
      six English lines. Refilled the same day: about 600 a language
      translated, the carrier lane areas and the garage, weather change,
      hours and radio source lines made whole, and 84 never-matched lines
      marked to stay empty.
- [ ] Workspace version 2.0.0 in the merge commit, with the 2.0 preview
      heading in the release notes ([first nightly](#the-first-20-nightly)).
- [x] The branch's unreleased changelog lines curated, and the manual's
      hours-of-service and home-terminal pages
      ([first nightly](#the-first-20-nightly)). Done 2026-12-11: 374
      Unreleased bullets folded to 281; later PRs fold their own before the
      alpha. Condensed for the stable notes 2026-12-24: 339 bullets to 238
      under a Highlights block, checked against 1.9.9 so nothing a stable
      player already has is listed as new. The section stays under
      Unreleased until the release.
- [x] A loaded truck that stops on an icy uphill ramp can pull away again,
      or the game says why it cannot (2026-12-11). In the Seattle yard a
      tap on ice left the truck at about 1 mph, under the 2 mph where speed
      control picks it up; it now picks up at 0.3 mph where a press spins
      the wheels. Exit 135's deceleration lane climbs at I-5's 4.1 percent,
      more than a loaded rig's tires hold on glaze (derived drive-axle
      friction 0.116; published ice 0.10 peak). The assists now hold the
      truck's speed up a slick lane, and a truck stopped where it cannot
      climb hears "Too icy to climb this grade." with its chains, or
      dispatch for a set (`ClimbState`). No assist throttle passes what the
      tires hold.
- [ ] Gates before the first tag: the full test pair and the battery green
      on the merged dev, one whole-map sweep, agent-server drives of a
      carrier-terminal start, one Alcan leg and one street arrival, and the
      owner's listening pass ([first nightly](#the-first-20-nightly)).
- [ ] At the 2.0 release, re-pin the orinks.net manual page from beac4c22
      to the 2.0 manual, and point its GitHub button at the same commit.
- [x] (Release gate) Vancouver Island boards are never empty for a driver
      the mainland can send there. Costco Nanaimo and Walmart Port Alberni
      ship general freight back to the mainland (assumed: store returns and
      empties), which any driver may haul, so a level 1 driver sent over
      has a load back. 2026-12-10, 50 seeds each: no empty board at levels
      1 and 8, with or without credentials, for Annacis Island Cartage,
      Longspur or own authority; at level 10 with flatbed securement the
      mills still post 43 to 65 percent of island loads. A British Columbia
      carrier's truck on Vancouver Island counts as at home, so dispatch
      does not steer it off the island.

**Where 2.0 ends** (owner, 2026-12-09). 2.0 is the work below. Then
features freeze: the alphas become betas, and betas take bug fixes only.
Each release after 2.0 carries one feature.

**In 2.0**

- The map work already running: speed limits, the map cleanup, legs back
  on their named roads, water names, Newfoundland, Vancouver Island (Delta,
  Nanaimo and Port Alberni), the four border crossings, northern Ontario
  and Manitoba, Canadian grades, Canadian exit names and traffic counts,
  and lumber and paper loads reaching a board (done 2026-12-09).
- Home time: the truck parks at the terminal, or at home where the
  carrier allows it, while the driver goes home and comes back to work;
  local carriers paid by the hour or the move, with their own short-haul
  board and run-band minimum ([career carriers](#career-carriers-slices-24)).
- Canadian words for a Canadian career: the provincial licence,
  dangerous goods, port and police terms (money stays in US dollars).
  Built 2026-12-09
  ([ALCAN and Alaska](#alcan-and-alaska-b3-road-graph-international-systems-partial)).
- Plain hours of service readouts: one sentence for the limit that comes
  first, "work day" and "weekly hours" in place of duty window and cycle,
  and none of either under Relaxed (owner, 2026-12-09).
- Alt+5 names the local area in Canada at each province's own level
  (owner, 2026-12-22, from Liam Erven's stream; built 2026-12-23,
  [Canadian regions](#december-22-canadian-regions-on-alt5)).
- Real bends on the Alaska legs, as the BC and Yukon legs have
  ([map audit](#map-audit-seven-layers-one-planet-cut-rust-tools)). Done:
  they came with the Alaska rebuild of 2026-11-22 (checked 2026-12-09).
- Fixes: the container load card stops naming a chassis the truck does
  not pull (done 2026-12-09; [Canada](#canada-all-routes-in-and-baked)); cattle loads stay
  short enough that the 28-hour limit cannot be reached (done 2026-12-09)
  ([freight review](#november-22-freight-review-doubles-laredo-cattle-reefer-hazmat));
  a lane change is a sideswipe only when a vehicle is alongside (done
  2026-12-09, [moved to 2.0](#found-along-the-way-in-19-moved-to-20)).
- The truck keeps driving while the Tab status menu is open (owner,
  2026-12-23). Built 2026-12-23: the status screens, Driver apps and the
  newspaper leave the drive running on the assists, and the keys there
  move only the menu. A screen the road puts up (a planned stop, a
  border booth, the delivery), a hazard that needs the brakes and a nod
  at the wheel close the status screens first; a bend call or a new limit
  is heard over them. The Escape
  pause menu and the F2 command list still stop the drive.
  The Radio app keeps it running too, however it is opened (owner,
  2026-12-23).
- [ ] Found along the way (2026-12-23): a status screen's lines are read
      when it opens, so miles to go and the clock on an open screen fall
      behind while the truck drives. Reopening it reads them again.
- [x] Three routes turned off their road and back (tester reports, fixed
      2027-01-01). Topeka to Lawrence drove 2.7 miles into Lecompton and
      back, Madawaska to Bangor looped a Presque Isle block on Riverside
      Drive, and Norfolk to Petersburg crossed the Waverly tracks twice on
      a side street. Each was a route pin off the road; the pins now sit
      on US 24, US 1 and US 460. New Orleans to Houston was checked too:
      it already takes the I-10 bridge, and the South Boulevard crossing
      record beside it never stops the truck.
- [ ] Found along the way (2027-01-01): other legs come back to a point
      they already passed. The longest are Edmonton to Red Deer (16.7
      miles), Green Bay to Grand Rapids (3.3), Regina to Saskatoon (3.1)
      and Iowa City to Quincy (2.6). Check each against the road before
      moving a pin; many shorter ones are interchange loops.
- Where you are between drives (owner, 2026-12-22): the Continue row
  names the state or province ("in Halifax, Nova Scotia"), and Career
  stats opens on a Location line. Done 2026-12-22.

**After 2.0** (owner, 2026-12-09)

- 2.1: the local short-haul board
  ([working week](#working-week-and-home-terminal)).
- 2.2: each truck's own engine sound, gearing, power curve and top speed
  ([trucks](#trucks-that-drive-differently)).
- 2.3: seasonal roads and stops first, then ice roads and more winter
  roads, resting in the cold, and the two northern catalog trucks
  ([winter cab](#winter-cab-wipers-and-ice-roads-designed-november-22);
  ice roads are in the [detailed roadmap](docs/roadmap-details.md#not-for-20-owner-2026-12-09)).
  Seasonal roads (owner, 2026-12-25) are the Dempster to Inuvik, the
  Taylor Highway to Eagle and the Top of the World Highway to Dawson City.
  River ferries run in summer and ice crossings in winter, and lodges and
  rest areas close for their season. They come before the ice roads
  because both read the same open and closed dates. What was built before
  the work was paused on 2026-12-09 is in the
  [detailed roadmap](docs/roadmap-details.md#seasonal-roads-and-stops-planned-for-23-owner-2026-12-25).
- 2.4: hours of service, Canadian cycle 2 and the US 7-day cycles
  ([ALCAN and Alaska](#alcan-and-alaska-b3-road-graph-international-systems-partial)).
  Cycle 1 and 70 hours in 8 days are legal on their own.
- 2.5: home time. Dispatch plans a load for the driver's return from home,
  and a company truck is serviced while the driver is home (owner,
  2026-12-12).
- Not assigned to a release (owner, 2026-12-29: not part of 2.0 and not a
  blocker for it): trains along the road. Real grade crossings, track
  beside the road and bridges over and under it, with simulated trains
  heard from where they are. It reads the rail map that Freight Fate:
  Locomotive builds. Design: [docs/train-activity-design.md](docs/train-activity-design.md).
  Train sound is Codex Cloud's work (owner, 2026-12-29), built against
  [docs/train-sound-handoff.md](docs/train-sound-handoff.md).
  The work is on its own branch and merges only on the owner's word.
  - [x] Map data, first slices (2026-12-30): `cargo tools rail-layer` reads
    a rail export and writes `corridor.rail`; Nebraska and Kansas come from
    the federal rail layers (`data/rail_export/`); Locomotive's
    `ff-rail-export` 1.x reads too, with the federal layers on top in the
    United States (tested on its New Jersey and Philadelphia sample, not
    written).
  - [ ] (Found along the way) The rail layer is not a row of
    `cargo tools osm-refresh`: it reads the federal layers and Locomotive's
    export, not the planet cut. Re-run it by hand when either publishes,
    until the world export has a home and a schedule.
  - [ ] (Found along the way) 53 places in Nebraska and Kansas where a
    track crosses a leg and no record says how; OpenStreetMap shows a
    bridge at 37. Nothing is attached at any of them.
  - [ ] (Found along the way) Street chains: crossings on a facility's
    street chain are not read yet.
  - [x] (Release gate for trains, 2026-12-30) The warning is never
        silent. "Train at the crossing." is spoken in Standard speech, and
        at every speech level when the crossing's own sounds cannot carry
        it: no train sounds in the build, Trains volume or the master
        volume at zero, no sound device, or a crossing with neither a bell
        nor a sounded horn. A truck already on the crossing when its signal
        comes on hears "Train coming. Clear the crossing." under the same
        rule, and no train reaches it sooner than 20 seconds after the
        signal came on.
  - [x] (2026-12-30) There is no Trains setting (owner, 2026-12-29): a
        truck waits at an occupied crossing, and track over or under the
        road is heard only. Trains volume stays.
  - [ ] (Found along the way, 2026-12-30) Traffic is not held at a
        crossing. A train stops the truck only when no vehicle is between
        the truck and the crossing. Otherwise the train passes after the
        truck has crossed. Holding the vehicles ahead would let a train stop
        the truck behind a queue.
- Later: Driving School finished, headlights as a control, realistic
  hiring and probation (the 11 decisions in its plan wait until then),
  each carrier's own home-time promise (it ships with realistic hiring),
  city streets slices 2 to 4, and a chassis trailer. 3.0 holds nothing yet.

**Owner decisions** (2026-12-09)

- Cruise and the speed keeper do not brake for a bend when Curve
  assistance is off; they let go and the driver brakes.
- A Canadian route number reads "Route 138" in Quebec and "Highway 138"
  elsewhere.
- A handover from a parked truck with the engine off keeps the off-duty
  count, so "Your cycle restarted." can be true.
- Alaska pays the driven miles, not the mileposts.
- Loads into Canada from Seattle and Bellingham stay as they are.
- The refusal of a career made by 1.9.5 or earlier says why, in one line.
- No personal road trips for company drivers.
- The winter cab questions of 2026-11-22 are closed on what was built.

**Deferred past 2.0** (owner, 2026-12-07). The full text of each cut item
is in the [detailed roadmap](docs/roadmap-details.md#deferred-past-20-owner-2026-12-07).

- CDL revocation and towing: a felony's lifetime disqualification and the
  carrier's termination, real tow and impound yards, tow and storage fees.
- Company-driver personal conveyance.
- The adverse-conditions +2-hour driving exception.
- LCV turnpike doubles rules and staging: Florida and Western LCV
  corridors, curated staging lots, 49 CFR 380 certification, the 90-foot
  drive-axle provision, and the Ohio, Kansas and New York turnpike map
  gaps.
- Bulk fuel deliveries to travel centers.
- The reefer's frozen setpoint.
- Red-light, stop-sign and truck-route citations on city streets.
- More Mexico border yards: El Paso, Pharr, Otay Mesa and Averitt Laredo.
- Minor US map data: tolls, billboard sheets, truck-stop and rest-area
  gaps, unsplit legs, and the world-data leftovers from 1.9.

**Not for 2.0** (owner, 2026-12-09, feature creep review). None opens real
roads or freight or fixes something players notice. The full text of each
is in the [detailed roadmap](docs/roadmap-details.md#not-for-20-owner-2026-12-09).

- Ice roads and more winter roads (winter cab steps 5 and 6), and the two
  northern catalog trucks.
- City streets: other road users, the turn and the yard, curb damage,
  signal progression, coast to green and pedestrian signals.
- Ferry extras: weather cancellations, a full ship, cabins, a driven ramp,
  and Whitehorse to Juneau through Skagway.
- Everything about Whittier: it has no freight and no career reaches it.
- The deferred Laredo and reefer lists, and the twin-trailer honesty debts
  on designated routes, access distance, Canada and Alaska, hazmat and
  scale tickets.
- Radio: genny's instruments, Canadian rebroadcasters and carrier spots.
- Weather app extras: forecasts and French alert text.
- Career systems not yet built: the local short-haul board, terminal
  transfers, a remote dispatcher, Canadian dollars, player-run carrier
  rosters, the Texas to Prudhoe heavy haul, Port of Alaska ship days,
  TWIC drayage and a retail store facility type.
- Old 1.9 ideas: layered readout keys, a clutchless manual, tracker
  modules, billboards that react to cargo and weather, and Big Buck's.
- The skipped Canadian billboards (Brock's Monument and the West sheet
  lines). Census divisions as Canadian county lines were cut here on
  2026-12-09; the owner's ask of 2026-12-22 replaces that cut, and the
  [Canadian regions on Alt+5](#december-22-canadian-regions-on-alt5)
  are in 2.0.
- Town limits from land use: judge a business district from the map,
  where a state's town figure needs one (Iowa, Oregon and Alaska assume
  one today; brief C ruling, 2026-12-11).

- [x] Driving assistance improvements (`ff_core::sim::predictive_cruise`, `lane_change_assist`, `lane_keep_status`, `keeper_follow`, `settings::assists`, `driving_core::assist_cues`): explicit `PredictiveCruiseState` with jake-first crest/downgrade anticipation for cruise and speed keeper plus smooth resume out of work zones and green lights; explicit `AssistedLaneChange` with directional blind-spot chirps on Balanced/All and signal-wait-glide lane changes on All wired to PR #789 courtesy yielding; independent Steering assist and Speed assist settings rows with preset sync and clean save migration; and non-verbal assist handoff earcons for keeper lock-on and curve servo engagement, all exposed in `DrivingObservation`, Agent MCP `status`, and `scenario`. Lane keeping, full or partial, keeps steering in snow and freezing rain (2.0 alpha report and Orinks's ruling, 2026-11-27): the snow/ice dropout handed the wheel back with only a tone, and under All assists (drift cues off) the truck left the road within seconds. Nothing raises `LaneKeepAvailability::DroppedOut` in play today; the machine, its `dropped_out_snow` scenario tag and status key, and the `assist/lane_keep_dropout` tone stay, and a staged dropout still runs as lane keeping off. Fixed pedals an assist writes (cruise's snub and closing trim, the speed keeper's snub ceiling, curve assistance, descent control, the exit gore brake) are carried to the road's grip by `TruckState::assist_brake_pedal` (capped at 0.90, under the ABS threshold), and cruise and the keeper cap their throttle under the drive-wheel traction limit (`assist_throttle_cap`).
- [ ] (Found along the way) Every highway traffic vehicle is a quarter mile
      long (`TrafficVehicle::length_mi` defaults to 0.25, carried over from
      the Python game, and nothing sets a real length). The lead-vehicle
      gap, the platoon's spacing and passing, the mirror check and the
      work-zone merge all read it, so a car is still the lead vehicle until
      its rear is a quarter mile behind the truck's front. Left as it is
      for 2.0 (2026-12-09): a real length moves following gaps and passing
      everywhere and needs its own tuning and drives. The sideswipe test
      alone reads a body length per class (`body_length_ft`), and so does
      the lead-vehicle rule since the same day: a car landing behind the
      truck was its lead, and cruise slowed for a car it was pulling away
      from. On a one-lane bench a faster car coming up behind is snapped
      back to about 1,400 feet, the quarter mile plus its following gap.
- [x] (Found along the way) The speed keeper sheds about 2 mph a second
      for a stopped vehicle in its lane, so from 45 it needs a fifth of a
      mile. One staged a hundred feet ahead is run through at about 26 mph
      (harness bench, 2026-12-09); the queue rule's test had passed only
      because a quarter-mile vehicle still counted as ahead of a truck
      already past it. Measured 2026-12-11 at 45 on a street, with default
      assists: a car stopped 100, 200, 300 and 500 feet ahead was run
      through at 42, 39, 36 and 29 mph, with automatic braking on or off
      alike, because a street raises no hazard call for automatic braking to
      act on. Fixed the same day: behind a slower vehicle with too little
      road for its comfort brake, the keeper brakes as the other stopping
      assists do, the deceleration that stops it a queue gap short, on one
      held application. It now stops 72 feet short from 300 feet, 111 from
      500 and 239 from 1,000, air never under 119 psi; from 200 feet it
      reaches the car at 9 mph and from 100 at 32, inside any service brake's
      stopping distance from 45.
- [x] (Found along the way) The mirror glance says "Suv ahead left": its
      capitalize lowers every letter after the first, so a screen reader
      reads the class as a word (agent drive, 2026-12-09). Fixed 2026-12-09:
      the helper keeps the letters after the first as written.
- [x] (Found along the way) After a held-wheel lane change that lands 100
      feet behind a 50 mph car, cruise slowing for it says "Engine at
      redline." six times in 30 seconds; the same car met without a lane
      change says none (harness bench, 2026-12-09). Looked into 2026-12-11:
      the bench left the truck in first gear at 65 mph, so the automatic
      spent fifteen seconds upshifting out of an engine far past redline;
      cruise and the engine brake had no part in it. Staged in the gear a
      truck at 65 is in, the bench says no redline line. Each upshift's
      torque break had also ended the redline event, so the line came once
      a gear; a shift no longer counts as leaving redline, and the warning
      is said once.
- [ ] (Found along the way) Adaptive cruise at 45 on a one-lane highway
      does not stop for a car stopped in its lane: from 1,000 feet and from
      half a mile it slows to about 6 mph and creeps through it with no
      call. Closer, from 100 to 500 feet, "Brake! Slow car. No lane open."
      and automatic braking come, but the truck reaches the car at 36, 30,
      21 and 10 mph and hears "Clear of the slow car."; with automatic
      braking off the same cases are collisions. The traffic call fires
      when the gap is 2.2 seconds at the lead's own speed, which for a
      stopped car is a few feet (harness bench, 2026-12-11). The bench
      places the stopped car by hand; traffic the game draws itself is not
      known to stop in the truck's lane.
- [ ] (Found along the way) On Light speed assists (speed keeper on,
      destination approach assistance off), the keeper holds a yard's 15
      mph right up to the delivery gate and hands the pedals back only
      there ("Stop at the gate. Cruise off."), so the driver has no road
      left to stop in. The truck rolls past the gate and hears "Still at
      ... Stop to dock." every ten seconds until it stops (agent drive into
      Virginia Beach Company Yard, 2026-12-10). Left as it is for 2.0: a
      handback a stopping distance before the gate would be its own change.
- [ ] (Found along the way) Spinning drive tires on ice keep 88 percent of
      their grip in Realistic and 96 percent in Chill, a sliding friction
      of about 0.10 and 0.11 against the published 0.07 for ice (Wong,
      Theory of Ground Vehicles). A spun launch on ice is easier than a real
      one. Left as it is for 2.0 (icy ramp drives, 2026-12-11).
- [ ] (Found along the way) A playtest on Linux (2026-12-11) saw a loaded
      truck brake to a stop on level ice and then sit at 0 mph through a
      15-second throttle hold, once, cause not isolated and no log kept.
      It did not come back in twelve agent drives: the Seattle yard and a
      level I-5 mile, Chill and Realistic, all assists, assists off, and
      cruise set. Each braked to a stop with the brake key and then held
      the throttle key. Every truck pulled away to 5.5 to 14 mph with the
      parking brake off. Ask for the session log if it is seen again.
- [ ] (Found along the way) Lane keeping handback: Orinks wants a spoken handoff the day something raises `LaneKeepAvailability::DroppedOut` again (tone plus one short line at standard speech). A candidate trigger is the winter cab work, where a frosted or blocked windshield could blind the lane camera; where it belongs is not ruled yet.
- [ ] (Found along the way) The destination exit approach is heard half
      in English in every language, the same on the branch before the
      2026-12-11 translation pass. A Spanish drive into Abbotsford heard
      "Destino exit in 3 kilometers.", "700 La rampa mide metros, stop al
      final." and "En the Abbotsford metro freight market. Detente." The
      countdown and the ramp line are built from pieces with no whole
      template, and the place name keeps its English "the".
- [ ] (Found along the way) On a phone with a menu gesture moved, the
      menu and How to play lines that name it stay English in every
      language (2026-12-24). The game fills the gesture into an English
      template before the line is spoken, so no translation matches the
      filled line; the 73 templates are marked to stay empty. Translating
      them needs the template translated first and the gesture words
      filled in the player's language.
- [ ] (Found along the way) A few lines built around a gesture list stay
      half English (2026-12-24): "the two-finger double tap list" inside
      "Everything else is on ...", the lane-change gesture clause after
      "Lane keeping is on full.", and the short curve calls without a
      period ("Sharp left, half a mile") on the visual display.
- [ ] (Found along the way) The deadline plan's sleep count stays English
      in every language (2026-12-11). ", 2 8-hour sleeps" puts the English
      plural "s" in a hole of its own, so a translation would end in an
      English "s". Both entries are left empty until the code names that
      hole `{s_ending}`, which a translation can drop.
- [x] (Found along the way) The Coming up readout said "facility gate in
      0.0 miles" a few hundred feet from a gate (alpha 14 sweep, I-55 into
      St. Louis, 2026-12-11). Its distances were read to the tenth, and
      under a twentieth of a mile the tenth is zero. Under a tenth of the
      player's unit every clause now says feet or meters, as the gate
      warning and the stop bar already did: "facility gate in 150 feet".
      The same holds for the signal line on the status key, the exit and
      planned-stop lines, the weigh station line, the stop menu rows and
      dispatch's "remain" answer. Fixed 2026-12-11.
- [x] (Found along the way) "Low traction limits descent control." came
      back about every 40 seconds on one icy road (alpha 14 sweep, Tacoma
      to Seattle in freezing rain, 2026-12-11). Grip stayed at 0.15 the
      whole drive; each line came on a new downgrade after a level or
      uphill piece (at about miles 2.7, 18.8, 20, 21.4 and 23.6, from 1.2
      to 10.6 minutes into the drive), because descent control lets go between grades
      and forgot what it had said. It is now said once a slick stretch
      (`ff_core::sim::slick_stretch`): again only after the road has had
      grip for half a mile, the bare road the chain cue already takes.
      Fixed 2026-12-11.
- [x] (Found along the way) Two more readouts could say zero point zero.
      Close traffic was read to the tenth with no floor: the traffic readout,
      the traffic calls and the phone's traffic line could say "car, 0.0
      miles ahead" for a vehicle under 250 feet away (`gap_text`, seen in
      code on 2026-12-11). At the gate the clock key said "Arrival 0.0 hours
      at a typical street pace" (heard on the same sweep drive). A gap under
      a tenth is now round feet or meters, like the precise distance text,
      and an arrival under an hour is minutes in the hours readouts' wording
      ("Arrival in 1 minute"); an hour or more keeps the tenths.
- [ ] (Found along the way) Translated lines cut a city name at "St.". The
      sentence splitter takes the abbreviation's period for a sentence end,
      so in Spanish "Pulling into the St. Louis metro freight market." came
      out as "Entrando en St. Mercado de carga metropolitano de Louis."
      (Spanish gate drive, 2026-12-11).
- [ ] (Found along the way) Three spoken lines have no translation in
      Spanish: the date "March 21" in the clock key, "Cruise set at 40 miles
      per hour for the exit." and "A quarter mile of ramp, stop at the end."
      (misses file from the Spanish gate drive, 2026-12-11).
- [x] Player truck behavior improvements (`ff_core::sim::vehicle::traction`, `shifting`, `mirror_glance`, `driving_lane_gap`, `driving_updates`): explicit `AbsState` braking modulation and `DriveTractionState` wheelspin on snow/ice with edge-triggered safety alerts (since 2026-11-27 ABS modulates only on a real full application, the pedal compared against a full application on the same road rather than an unscaled demand against the grip, and the two lines speak only while the driver's own foot is on that pedal); single-trailer `TrailerSwayState` for crosswind sway and tight-ramp off-tracking (leaving doubles to `trailer_set`); sustained-descent automatic gear-hold protection against shift hunting; and configurable `Action::MirrorLeft` / `Action::MirrorRight` (`Alt+Left` / `Alt+Right`) mirror glances that temporarily bias positional traffic audio to the checked side and speak terse lane/blind-spot status.
- [x] Chill driving physics default (`ff_core::settings::DrivingPhysicsMode`, `ff_core::sim::vehicle::physics_tuning`, `sim::livestock`, `driving_updates::fatigue`, `lanes`): added a `Driving physics` setting (`Chill` default, `Realistic` optional) under Settings, Gameplay, Difficulty and hours of service, backed by `PhysicsTuning` (`CHILL_TUNING` vs `REALISTIC_TUNING`). `Chill` raises hard-braking and cornering cargo-shift margins, caps fragility multipliers, raises static rollover thresholds, softens tanker surge shove and lateral wave penalty, eases doubles wind/whip and single-trailer sway thresholds, reduces snow/ice wheelspin and ABS intrusion, cuts brake fade heating and abuse wear, replaces severe-fatigue microsleep forced stops with drowsy warnings, raises cattle footing/scramble thresholds while keeping the 28-hour law, and tightens reactive `curve_speed_assist` onto `curve_hold_mph` so assisted bends do not shift freight. Exposed in `DrivingObservation`, Agent MCP `status`, and `scenario`.
- [x] Traffic behavior improvements (`ff_core::sim::traffic_manager`, `cross_traffic`, `driving_traffic_sounds`): continuous `visual_lane` slewing (~2.5s per lane) so lane-changing vehicles glide laterally in stereo; deterministic oncoming traffic on undivided two-lane highways (`oncoming.rs`) moving opposite the player with combined closing-speed Doppler; signal-aware courtesy yielding and merge-lane opening when the player signals (`player_signal_lane`); and staggered startup wave + class-based acceleration for queued cross traffic releasing from red lights.
- [x] Stereo truck engine. Five cab loops use their measured RPMs, with shorter pitch slides through shifts and two in-cab shift cues. Automatic shifts start with a quieter clunk so the rev drop and engagement come through. The cab starter hands off to idle in the mixer, and the sound rises to fast idle while the tanks fill. The licensed overlay supplies the cab start and air-ready purge for the sound pack.
- [x] Road hazard braking (2026-12-27). Automatic braking builds pressure over a second when there’s room. The assist checks the gap and closing speed before waiting for a lane change. A close obstacle can trigger full service pressure immediately. The braking confirmation queues behind the hazard warning.
- [ ] Review very late traffic warnings separately from the braking change. In `assist_response_paired_bench`, a 65 mph truck first sees a 10 mph car 25 feet ahead. Even immediate full service braking leaves the truck overlapping the car and the game reports it clear. Check how much warning players get before assigning fault for an unavoidable encounter.
- [ ] (Found along the way) Manual shifting by ear. In the loaded Mountain Spec Hauler test, a normal engagement sound preceded a jump from 1,046 to 2,530 RPM on clutch release. Give earlier feedback for an unsuitable gear and make sustained lugging easier to hear. Verify with a live manual drive.
- [ ] (Found along the way) On Windows, a second launch exits silently while a game or playtest is running. Tell the player which session is open without interrupting that drive.
- [ ] (Found along the way) Quitting during the startup newspaper fetch can still take up to two seconds. Check cancellation without cutting off a career save or cloud backup.
- [x] Traffic and menu ambience (2026-12-27). Replaced the 21 moving vehicle sounds, the two pass cues, seven crossing cues, both freeway backgrounds and both listening mode examples. New dispatch office, daytime yard and night lot backgrounds follow the career selected by the menu.
- [x] Quitting (2026-12-27). The game wakes the loop monitor on exit. The quit log includes the time spent waiting for it to stop.
- [x] Cab audio review (2026-12-28). Recorded diesel starts, shutdowns, load and coast layers support the eight engine families. Automatic shifts unload the engine. Under braking, the automatic matches revs to the wheel speed expected when the clutch closes. Bridge joints finish before slab seams resume. Passing engines, rain, roadside wildlife, menu controls and dashboard alerts have revised recordings or mixes.
- [x] Driving and surroundings (2026-12-27). Air around the cab follows road speed through shifts. Automatic shifts match engine speed over the remaining shift time. After a climb, the transmission checks whether top gear can carry the load. Highway passes move more quickly on headphones. The enforcement warning plays once before a staffed post. Birds and insects recede in town. During pickup and delivery, the weather determines whether rain hits a canopy or the pavement.
- [x] Cruise and passing (2026-12-27). The co-driver uses fine cruise adjustments when the two nearest large steps would alternate. The co-driver looks for an early pass at any pace. At faster pacing, full lane keeping and cruise do the same for the player. At 1× the player can still engage cruise to follow. An open lane alone no longer suspends following protection. If a full lot prevents a planned driver change, the co-driver explains why they drove on.
- [x] Soundscape alpha updates (2026-12-27). Alpha checks only for newer alphas. A player who installed a beta with Alpha still selected can return on the next newer alpha. The owner-operator detention pay fix is in both builds.
- [x] Soundscape alpha branch (2026-12-26). At fixed speed and RPM, the truck-specific diesel blends in its working recordings as torque rises. The turbo compares delivered torque with level-road demand so it stays audible on a sustained climb. The axle eases between coast and drive as power returns.
- [x] Soundscape alpha, roads and cab cues (2026-12-26). Known concrete and unpaved sections blend into the rolling tires. The brighter tire texture follows estimated transverse grooving on exposed concrete. The concrete deck loop leaves the joint timing to the wheels. Both river loops share a clock and follow the mapped banks and glass. The flasher, CB receiver, FM reception and driver alerts have new takes. Older packs retain their cue fallbacks.
- [x] No more low bridge and weight limit calls (owner, 2026-11-22: they spammed the player about bridges a truck never meets). Routing already avoids anything a legal truck cannot pass, so every call ended "Your route clears it"; Joplin to Tulsa spoke up to 122 of them, and Detroit to Windsor six in the eight miles before customs. The `corridor.restrictions` layer, its parser and the bake stay for a route that weighs the truck's own height and weight. The dispatch board help no longer promises restrictions in Route planning, which never listed them.
- [x] Opt-in cloud resume: main-menu checks pick up clean, tracked careers from this release line's cloud slots; changed local copies use Cloud backup's conflict choice. Off by default; 1.9 backups stay separate.
- [x] (Found along the way) CI builds of 2.0 stopped at packaging because the licensed stereo engine recordings were only in the owner's `assets/sounds-licensed/` folder (2026-11-25). They now ride in the committed `assets/sounds.pak` with the other sounds (owner, 2026-11-25). To change them, run `cargo tools pack-sounds --require-licensed` on the machine that has the folder and commit the pack it writes.
- [x] (Found along the way) Restart rows for the motel and a full lot (2026-11-28). Where a stop has no sleeper spot, and at a full lot, the motel offers the restart under the night's row ("Take a 34-hour restart in a motel room for 190 dollars", 36 hours off under Canadian rules, or "Rest ... more to finish"), from the same `RestartOffer` (`RestartPlace::Motel`). The room is a night's price for each day the rest spans (`RestartOffer::motel_nights`: 34 or 36 hours is two nights), a starting value for the owner. The rest stop forecasts first as its other rows do; the full lot rests in one pick, as its motel night does. Regression: `states_driving_restart`.
- [x] (Found along the way) Team restart (owner ruling 2026-11-28). Berth time while the co-driver drives is off duty and counts toward the cycle restart under the rules of the place the truck is in: 34 hours off in the US and Alaska (49 CFR 395.3(c)), 36 hours off for Canadian cycle 1 (SOR/2005-313 s. 28 and 53). Both logbooks take the jurisdiction's rules, so a rest that crosses the line finishes under the new country's threshold. When the cycle had hours at the handover and is clear at the handback, the handback and the wake summary end with "Your cycle restarted." The handback stop's restart row counts the berth time. Canadian cycle 2 is not modeled (its own bullet below); the co-driver's own cycle does not shape the offer.
- [x] (Found along the way) A slept shift skips the customs booth (agent drive, 2026-11-28: a team load out of Seattle handed over 5 miles before Abbotsford-Huntingdon woke 531 miles into British Columbia with no stop, no clearance and no police). Owner ruling changed 2026-11-28 13:00 UTC, replacing that morning's hand-back short of the border: the co-driver clears customs alone. On All assists the truck stops at the booth as it does for a solo driver, and the clearance's effects follow with no menu (one shared function with the officer's menu: the primary minutes, plus 45 on a secondary referral, on duty on the co-driver's logbook with the player's berth time running). One note says it, heard riding along and in the wake summary: "Dan cleared customs into Canada at Abbotsford-Huntingdon Port of Entry.", or "... after a 45-minute secondary inspection." The officer's lines and the booth's notice are not said for the co-driver's crossing, and `first_customs` is not earned by it. A co-driver who reaches a booth moving is stopped there and cleared, never charged with running it. A slept shift's jump ends short of the booth's stop and of any line where the hours rules change (60 north has no booth), so both are driven live and jumped time is always counted under one rule set; once the booth is cleared the next jump starts (Beaver Creek, Fraser and Skagway, miles past their lines, included). The units and hours rules lines wait for the player to have the wheel. `driving_team::customs`; the agent server's `status` reports `off_wheel_rules` and `hos_rules`. Regression: `states_driving_team_customs`. Fixed 2026-11-28.
- [x] (Found along the way) A player who wakes themselves from a slept shift (pause, Take the wheel back) heard only "You have the wheel.": the shift's wake notes, including a customs clearance, were in the message review but not read. Owner's call 2026-12-07, on the recommendation: the same wake summary a hand-back gives comes first, then "You have the wheel.", the rest still owed and a finished restart (`DrivingState::wake_and_take_wheel_back`). Regression: `taking_the_wheel_back_from_a_slept_shift_reads_the_wake_summary`.
- [x] (Found along the way) A co-driver driving across a line that changes only the hours rules (British Columbia into the Yukon or the Northwest Territories) said the new rules to nobody, and a player who cleared customs at a booth on the line and handed the wheel straight back lost the units and hours rules lines the same way (agent drive, 2026-11-28, Abbotsford-Huntingdon). The units and hours rules lines now wait while a co-driver has the wheel and are said once the player is driving again; the crossing call and the clock change pass with the shift (`driving_updates::after_crossing`). Regression: `what_changed_at_a_line_waits_for_the_player_to_have_the_wheel`. Fixed 2026-11-28.
- [x] (Found along the way) "Your cycle restarted." is reachable in play (built 2026-12-09, owner ruling that day). A handover from a parked truck with the engine off, made before the truck moves or the engine starts after a rest, joins that rest to the berth time after it: one off-duty stretch on the clock and in the logbook. Driving, starting the engine or work at the truck in between break it, as before. Found 2026-11-28 on an agent drive: every handover is made from the wheel, and the parked frames before it put the driver on duty, so only one shift of berth time reached the handback.
- [ ] (Found along the way) The committed pack carries the recut idle, low, mid and upper-mid loops, the trimmed cab shutdown, the 2.75 second starter, and the high pull (52,848 frames) and high coast (16,372 frames) loops (owner, 2026-11-25). With pull and coast in the pack the game no longer plays the earlier high loop: it carries a steady 596 Hz tone, heard as a dirt-bike whine on every run-up to a shift in the first full drive recording. The newer high on the owner's PC (52,648 frames) is a piece of the same recording with the same tone. The earlier high stays in the pack only because packaging requires the entry. Still owed: a clean high loop for a pack without pull and coast, the owner's ear on the pull loop (its firing line at 2,160 RPM is weak next to a 139 Hz tone, and its right channel is 5.6 dB louder), and a ruling on the 6.7 second starter in the owner's copy.
- [x] Career level cap 40 (owner, 2026-11-27; plan in the project files, `career-level-cap/plan.md`). Levels 31 to 40 cost 25,000 experience each (412,000 to 637,000; 1 to 30 unchanged), with new titles on both ladders. A level that opens nothing speaks its level and title only. The board grows to nine offers at 31; company drivers get experience pay (1, 2, 3 percent of the load at 33, 36, 39, `business::experience_pay`); owner-operator settlement service and billing fees drop half a point at the same levels (`business::owner_fee_discount_share`). Experience already past level 30 counts, with one terminal line (`Career::banked_levels_heard`). Seven achievements for levels 35 and 40, 300 and 500 deliveries, and 250,000, 500,000 and 1,000,000 miles. The pay and fee steps are starting values for the owner's ear.
- [x] (Found along the way) Levels 19 to 30 still speak unlock lines that open nothing, such as "Owner-operator settlements are now routine." Each now keeps a line only for what opens there: LCV training at 20, liquid food loads (and authority prep on the owner-operator ladder) at 21, own authority at 25; the rest say their level and title (2026-11-28). The LCV line is untrue for a Canadian-based driver, who cannot take doubles or LCV; still open, below.
- [ ] (Found along the way) The company ladder from 31 to 40 has titles, the larger board and experience pay only.
- [x] (Found along the way) The level 20 line said LCV training opens, but a Canadian-based driver can take neither doubles nor LCV. A Canadian career now hears the level and title only (`career_ladder::drop_unoffered_unlocks`), and the level 18 career plan leaves LCV out. Fixed 2026-12-07.
- [x] (Found along the way) River water with no river name (owner report, 2026-11-27, Springfield MA to Fort Frances ON: 11 of 18 crossings he drove played the water silently). The name was thinned like scenery, by the 90-second chatter budget and the 2-mile town spacing. One water sound, one name: the name now comes from the water's own onset (`ff_core::sim::river_crossing::RiverCrossing`), never waits on the budget and still spends it; a named bridge's line covers its crossing, and two rivers whose water runs together get the first name. A withheld name is logged with the reason; the agent server's `status` reports the water and the last river named. Regression: `sim_river_crossings`. Fixed 2026-11-27.
- [x] (Found along the way) Water named by its kind (owner, 2026-12-09: "Is every body of water named a river? ... It should say lake/bay/etc"). Only rivers were landmarks, and only names ending in "River", so a lake or bay crossing was silent or took the name of the river line under it. `cargo tools osm-water` now places every crossing of a river, lake, reservoir, bay, sound, strait, harbour or inlet from OpenStreetMap water areas and lines: a run over an area counts when the way round the shore is at least twice the road's length over it, or when water lies 60 m to both sides for half a run of 0.05 mile or more; a river line inside a named lake gives way to the lake; creeks, canals, bayous and unnamed water count at 0.10 mile wide or more. A long crossing is a span (`to_mi`): the water plays its whole length and the name is said once at the near shore, "Crossing" plus the name, with "the" where a kind word anywhere in the name takes it, else by the map's kind ("Crossing the Rivière Blanche", "Crossing Kenduskeag Stream", "Crossing the Clark Fork"). A name not in English says its English name where the map has one. A second crossing of water already named on the leg, and unnamed water (a numbered or misspelt map label counts as unnamed), play the water and stay unspoken (`Landmark::silent`). Water named for works (a culvert, conduit, basin) is no crossing, and a landform's name (a canyon, hollow or gulch) is one only where water is mapped under the road. Misspelt names are corrected through `data/world_source/corrections/landmark_names.jsonl`. Regression: `data_water_crossings` (slow) and `sim_river_crossings`.
- [ ] (Found along the way) A dry riverbed still plays the water sound: 196 named river crossings are tagged intermittent in OpenStreetMap and have no water area under the road. Whether they keep the sound, or keep it only in a wet season, is open.
- [ ] (Found along the way) The open sea has no water area in the OpenStreetMap cut, only the coastline, so a strait or a sea causeway can be missed from one side: the Strait of Canso is found eastbound only. Building sea areas from the coastline would cover it.
- [x] The game opens orinks.net pages in the player's language (2026-12-11): the activation and problem report requests send the language, and the setup page takes its prefix (`ff_core::l10n::site_prefix`, which must match the site's language list). The translation issue form lists Turkish and Vietnamese and asks whether the mistake is in the game or on the site. German says Fahrtenbuch for the road journal, as the site does.
- [x] (Found along the way) "Parked in the Chicago service area" came out garbled in every translation (2026-12-11): the frame "{the_city} service area" opened on its hole and matched the whole sentence, so Spanish said "Zona de servicio de Parked in the Chicago." The parked phrase is now two whole lines that open on a word, the Discord status frame "{city} service area" is left empty, and Japanese, Chinese, Italian and Portuguese say the area around the city, not a motorway rest area. Regression: `shipped_parked_lines_translate_the_service_area_whole`.
- [x] Six city approaches have three local signs each. Six bookish ads can appear in either country. Cold on the Mountain, Set the Table and Prairie Triangle reward solo deliveries. Share the Wheel rewards a clean, on-time delivery with a paid co-driver.

There is no separate 1.10 release: the working-week-and-home slate that
was planned under that number is the opening slice of 2.0, on the
`feat/career-2.0` branch. The ELD and home-terminal foundations are built;
the restart choice, carrier home-time parking, and local per-move dispatch
are built. `docs/eld-home-terminal-design.md` remains a design reference,
but its Python paths, missing-home-field description, and old migration
proposal predate the current Rust implementation. Use the status below
for what is actually on this branch.

### December 22 Canadian regions on Alt+5

Liam Erven's stream of 2026-12-20 pressed Alt+5 in Canada and heard
nothing useful. The owner asked on 2026-12-22 for proper Canadian
regional information. That ask replaces his 2026-12-09 cut of Canadian
county lines.

- [x] Alt+5 names the area at the level people there use where a US driver
      would say county (director's rulings, 2026-12-22; built 2026-12-23).
      British Columbia speaks its regional districts by the names the
      Province gives them. Alberta, Saskatchewan and Manitoba speak their
      municipalities: counties, municipal districts, rural municipalities,
      cities, towns and villages, never a numbered census division. Ontario speaks
      its counties, regions and districts, and its single-tier cities from
      the province's own list ("the City of Toronto", "the City of
      Kingston"). Quebec speaks its regional county municipalities from the
      province's own boundaries, and the municipality inside a territory
      equivalent to one by its name ("Laval", "Montréal", "Québec City"). New Brunswick, Nova Scotia and Prince
      Edward Island speak their counties. Yukon, the Northwest Territories
      and Newfoundland and Labrador have no county level and say so.
- [x] Each province has its own line where nothing is known ("No regional
      district known here.", "No municipality known here."). Ground on
      record with no municipality (a First Nations reserve, unorganized
      land) is not a gap: "No municipality here.", or in Quebec "No regional
      county municipality here." (director's rulings, 2026-12-23).
- [x] Villages are named, checked against Alberta's 2026 municipal codes
      and Elections Saskatchewan's directory of communities; three villages
      in the 2021 census have dissolved since (Hythe, Findlater, Plunkett)
      and read as the municipality that took each in. Alberta's counties use Alberta's own form ("the
      County of Newell"). Numbers are spelled ("Improvement District
      Number 9, Banff").
- [x] A run never answers across the border or a provincial line: each
      Canadian run names its province, and the key checks it against the
      ground under the truck. A load screen refuses a run that contradicts
      its leg. Bake format 26.
- [x] Sources, all kind read, each named in the run's source: Statistics
      Canada's 2021 census divisions and subdivisions (Esri Canada's
      copies), Quebec's Découpages administratifs 1:100 000, B.C.'s ABMS
      Regional Districts layer for names, and Ontario's list of
      municipalities. B.C.'s census lines were checked against the
      Province's own layer on 116 legs: the same areas in the same order
      except on the four Fort Nelson legs, where the Province's layer has no
      Northern Rockies Regional Municipality, and no line more than 1.7
      miles apart (Kelowna to Merritt).
- [x] Named share of Canadian miles (`meta.ca_regions_bake`): British
      Columbia, Saskatchewan, Ontario, New Brunswick, Nova Scotia and
      Prince Edward Island 100 percent; Quebec 99; Alberta 98; Manitoba 72.
      The rest is First Nations reserves and unorganized land (Manitoba's
      unorganized north on Highway 6 is most of its share).
- [ ] (Found along the way) First Nations reserves and settlements are
      on record but not named. Naming them waits for a ruling.
- [ ] (Found along the way) The 2021 census is checked against current
      provincial lists only for the villages on the game's roads, and only
      in Alberta and Saskatchewan. A new road there needs the same check.
- [ ] (Found along the way) A truck in the first or last tenth of a mile
      past a provincial line or the border can hear the missing line,
      where the crossing and the area line are placed a sample apart.

### September 30 implementation and verification audit

Audited against [`2e8478a1`](https://github.com/Orinks/Freight-Fate/commit/2e8478a11556d510a2e62686806bb70ef135128d),
the September 27 branch head. Checked items mean implemented on this
branch, not released in a public 2.0 build. An unchecked item marked
**partial** has a landed foundation but still lacks the named behavior;
**in progress** identifies an open change, and other unchecked items
remain planned or explicitly deferred.

- **Verified automated baseline:** [Rust run 36290733270](https://github.com/Orinks/Freight-Fate/actions/runs/36290733270)
  passed Format, Clippy (Windows), Test (Windows), and Changelog for this
  exact commit. The test job passed both Rust crates and the separate agent
  server tests: 5,757 passed, zero failed, 240 ignored across its test
  binaries and doc tests. Representative feature tests cited below were checked as passing
  in that job, rather than merely existing in the source.
- **Verification limits:** this is the Windows `ci_quick` run; ignored
  tests and whole-map sweeps are not a full-suite pass. No fresh local
  Rust run, adversarial battery, agent-server drive, owner listening pass,
  or 2.0 macOS/Linux packaged check was performed for this audit. The audit
  environment has no Rust toolchain. Prior historical playtest claims stay
  in their dated records; they do not certify the current branch.
- **Release boundary:** the 1.9 gate and its owner decisions above are
  unchanged. Open PRs below do not count as landed, even when their own CI
  is green. The external site validator remains unverified.

### Working week and home terminal

- [x] **70-hour/8-day cycle and automatic 34-hour restart.** The rolling
      on-duty ledger, expiry of old hours, warning thresholds, ELD/logbook
      cycle summary, cycle-only 34-hour out-of-service order, and save
      compatibility are implemented. Consecutive off-duty/sleeper time
      clears the ledger; ordinary 10-hour sleep alone does not clear a
      working week's hours. Core coverage includes `cycle_accrues_only_on_duty`,
      `cycle_ages_out_after_eight_days`, `restart_clears_ledger`, and
      `cycle_round_trips_through_save` in
      [`sim/hos/tests.rs`](crates/ff-core/src/sim/hos/tests.rs).
- [x] **Choose a 34-hour restart (2026-11-26).** Once a day or less of
      the cycle is left, the terminal (after Sleep 10 hours) and a rest
      stop (after the full night, or after the lot's night where there is
      no sleeper spot) offer "Take a 34-hour restart", "Take 36 hours off"
      under Canadian rules, or "Rest ... more to finish" it when rest is
      already under way. The terminal rests it in one pick; the road gives
      the forecast first. One `RestartOffer` from
      `HosClock::restart_offer` feeds the rows, lines and the agent
      server's `status` HOURS line; `HosClock::finish_restart` logs the
      rest as one period of its true length, and `restart()` now does too.
      A night that leaves the cycle used up says how much more rest
      restarts it, and waiting out a suspension logs the whole wait off
      duty. A parked wait at double pace drops to normal speed when an
      hours notice comes due.
- [x] **Home terminal, driver home, and parked location persist.**
      `home_terminal_city`, separate `home_city`, and `parked_facility`
      round-trip. New careers keep the picked home city while starting at
      the hiring carrier's own terminal. Older saves derive the carrier
      terminal (or the legacy fallback terminal) without moving the truck
      or inventing a home city;
      a missing old `home_city` stays blank. The hub names the actual
      carrier terminal, delivered facility, public lot, or city.
      Coverage: [`profile/tests.rs`](crates/ff-core/src/models/profile/tests.rs),
      [`home_base.rs`](crates/ff-core/src/models/home_base.rs), and
      [`states_city.rs`](crates/freight-fate/tests/it/states_city.rs).
- [x] **Home restarts are free, road restarts cost.**
      `home_base::is_at_home_for_restart` and `states/city/terminal/restart.rs`
      offer a free `RestartPlace::Terminal` restart at `home_city` or
      `home_terminal_city`; away cities offer a paid `RestartPlace::Motel`
      restart plus a free poor-sleep `RestartPlace::Lot` fallback.
- [x] **Days off at home** (owner, 2026-12-12). The home menu offers Take
      time off here after Sleep 10 hours, and an owner-operator gets the
      terminal row when the truck is parked at home. The line names the
      home city, and a weekly-hours reset there earns the home restart badge.
- [x] **Cycle-aware dispatch warnings and restart budgeting.**
      `JobBoardState` and `JobDetailState` warn `"Requires a 34-hour restart along the way."`
      (or `"36-hour"` in Canada) and `models/jobs/{deadline,hos_stops}.rs`
      (`plan_hos_for_mode`) budget cycle restarts into deadlines and stop
      planning under `Realistic` hours of service; `Relaxed` omits cycle
      warnings and restarts.
- [x] **Logbook per-day cycle recap.** Under realistic hours the logbook
      reads one line per earlier day of the cycle after today's totals,
      newest first ("Yesterday: on duty 9.5 hours.", "3 days ago: off
      duty."), 7 days back in the US and 6 under Canadian cycle 1; the cycle
      line above gives the hours left. Relaxed keeps no weekly cycle and
      reads none (owner's call 2026-12-07).
- [x] **Home-terminal ELD time and terminal benefits.**
      `home_base::eld_time_zone` sets logbook timestamps and daily rollover
      (`"Times in {zone}."` in `states/logbook.rs`), `states/city_garage.rs`
      applies a 15% `HOME_GARAGE_DISCOUNT_SHARE` across repairs, tire/brake/engine
      service, and washes at the home terminal (`"Home terminal shop discount applied."`),
      and dispatch adds `"This load works you toward home."` lane notes.
- [x] **Paid own-authority domicile relocation.**
      `home_base::{DOMICILE_RELOCATION_FEE, can_relocate_home_base}` (`assumed`
      `$1,500`) and `states/city/travel.rs::relocate_home_base_here` let an
      own-authority owner-operator parked in another same-country city move
      `home_city` and `home_terminal_city` via two-press confirmation in
      `TimeOffState` or `BusinessStatusState`.
- [x] **Freight with a geography** (owner, 2026-10-26). `data/freight_geography.json`
      covers all 16 regions with `assumed` base indices (hand-set to FAF5's
      broad pattern, relabelled 2026-12-07; no FAF5 figures went in) plus `assumed`
      `produce`, `harvest`, and `holiday_retail` layers. `ff_core::models::freight_geography`
      applies `0.85x..=1.20x` directional lane-rate multipliers, `[0.65, 1.35]`
      destination weights, seeded drift in `[-0.08, +0.08]`, and
      `scale_board_offer_count`; `JobBoard` and `Market::{summary_for_region, headline_for_region}`
      drive city board sizing and the Market Watch regional demand line.
- [ ] (Found along the way) Derive the regional freight indices from FAF5.
      The base indices in `data/freight_geography.json` are hand-set and
      labelled assumed (PR 951 review, 2026-12-07). Compute them from FAF5
      truck tonnage by origin and destination region, record the inputs and
      formula, and relabel them derived.
- [x] **A dispatcher who plans ahead** (owner, 2026-10-26). `dispatch_fit`
      scores reload outbound balance and directional lane-rate multipliers;
      homeward steering prioritizes loads toward home near home time and adds
      `"This load works you toward home."`; `models/jobs/tour.rs`,
      `TourOfferState`, and `settlement.rs` implement planned two-load tour
      offers (`PlannedTourState`, accept-tour vs first-leg-only choice, and
      destination board Leg 2 staging); `board/planning.rs` and `city_pickup.rs`
      support tomorrow-morning pickup windows; and owner-operators hear
      destination market conditions and plain-English lane-rate notes on the
      dispatch board and job details.
- [x] **BLOCKER (2.0 tester release): orinks.net profile integrity export.**
      Checked 2026-11-21: the site already accepted 2.0 backups (it stopped
      demanding an exact field list in August), but a 2.0 public profile
      lost its carrier and Alaska, BC and Yukon city names. Fixed on
      orinks-net `dev`, not yet on production: the site keeps a second
      export for 2.0
      (`data/freight-fate-profile-invariants-career-2.json`, from this
      branch's `profile_integrity_invariants.json`) and reads a save
      stamped `created_line` "2.0" against it. Checked with the site's
      tests and with real 2.0 saves written by this branch's `ff-core`: a
      Chatanika Freight Lines driver in Fairbanks and a company driver with
      an empty `carrier_key` and `carrier_name` both back up, list and
      restore beside a same-name 1.9 slot, and the public profile names the
      carrier and Alaska and Yukon cities; 1.9 saves read as before and do
      not gain the livestock credential. Left: Orinks merges orinks-net
      `dev` to `main` before the tester build ships, and one live backup
      from a 2.0 build (the agent `--staging` site address still points at
      the retired Vercel preview, and the current preview reads production
      data). The public profile does not show the home terminal yet.
      Met 2026-12-11: the site's 2.0 export on `dev` and `main` matches
      this branch's file byte for byte, and live production profiles read
      2.0 backups. One profile backed up on 2026-12-10 names a 2.0 carrier
      and a 2.0-only Quebec city; others name the livestock handling
      certificate and 2.0-only Ontario cities.
- [ ] (Found along the way) The agent `--staging` address still points at
      the retired Vercel preview, which answers 404. No staging site exists
      to point it at: the only live preview reads production data, and an
      agent session must never reach production. `--staging` stays dead
      until a staging backend comes back.

<a id="career-carriers-slices-24"></a>

### Career carriers (slices 1–4 built)

Slice 1 landed tiers, `data/carriers.json`, carrier-owned home terminals
("{Carrier} {City} terminal"), the hub's "parked at" rule, and the
offerability and hiring-radius rule (`is_offerable_home_city`; regionals
home drivers only within their radius). Slice 2 made the new-career picker
enforce it: region, then offerable home city, then the carriers hiring
there, with the truck starting at that carrier's terminal. Slice 3 is also
landed: the catalog had **24 carriers: 3 national, 18 regional, and
3 local**. The 2.0 carrier spread (brief 12, 2026-11-22) takes it to **54:
6 national, 32 regional, 16 local**. Local carriers allow parking at home;
other carriers require their terminal. Parking permission is not a promise
of a weekly return schedule.

Automated evidence: [`carrier_slice3.rs`](crates/ff-core/tests/it/carrier_slice3.rs)
checks the catalog, hiring areas, coverage, terminal cities, and fallback
rules; [`states_main_menu.rs`](crates/freight-fate/tests/it/states_main_menu.rs),
[`states_city.rs`](crates/freight-fate/tests/it/states_city.rs), and
[`states_manage_careers.rs`](crates/freight-fate/tests/it/states_manage_careers.rs)
cover the spoken start flow, no-carrier state, and resets. These tests pass
in the audited Windows run.

- [x] **Slice 2: start flow places the truck at the hiring carrier's
      terminal.** Orientation and truck assignment happen at the carrier
      terminal in `home_terminal_city`, so a new hire's first "parked at" is
      that terminal rather than the picked city.
- [x] **Slice 2: the home-base picker lists only offerable cities.** Only
      cities where `is_offerable_home_city` is true (some carrier hires
      there) appear in the start picker.
- [x] **Carrier home-time parking.** Park the truck at the carrier terminal
      and go to the career's chosen home city, or park at home if the carrier
      allows it. Sleep and restarts at home count as off duty. Return to work
      at the terminal; if the truck is at home in another city, drive it back.
      An older career without a chosen home does not use the terminal as home.

- [x] **Slice 4: run-band minimum.** Posted carrier freight respects
      `run_band_mi.min`, including ferries (freight miles) and destination
      requests. When the level cap leaves no qualifying road lanes, the
      existing nearest-lane fallback stays above the carrier minimum.
      Highway runs out of or into their configured home state still use the
      level cap alone. Independents have no carrier band.
- [x] **Slice 4: per-move pay for local carriers.** Local freight pays a
      fixed base per completed move, with the applicable driver bonuses on
      that base. Assigned empty moves use the reduced reposition rate.
- [x] **Slice 4: a short-haul board bias for locals.** Their dedicated
      setting and spoken summary favor local short-haul loads, not training
      loads.
- [x] **The 16 regionals plus an Alaska regional.** Slice 3: sixteen new
      regionals join Prairie Link, Chatanika Freight Lines hires across
      Alaska out of Anchorage and Fairbanks, and three locals (Des Plaines
      River Cartage, Basin Harbor Drayage, Knik Arm Cartage) hire within 50
      mi. Alaska home bases open; BC and YT stay blocked. A driver let go
      goes to a carrier that hires at home, never the one that let them go,
      or is home with no carrier and applies from the terminal.
- [x] **Home-base coverage test.** `tests/it/carrier_slice3.rs` pins all
      625 lower-48 map cities as hired into by a regional, every Alaska city
      except Deadhorse as offerable only to Alaska carriers, and BC and YT as
      closed. Deadhorse remains a Chatanika freight destination but lies
      outside the Alaska carriers' hiring radii.
- [x] **Firing, reapplication, and reset respect home and hiring area.**
      Fallback never picks the firing carrier or sends an Alaska driver to
      a lower-48 carrier. If no carrier can take the driver, the profile
      remains unassigned with no company truck, the hub offers Apply to a
      carrier, and truck-only actions disappear. Reset uses an eligible
      nearby carrier and preserves the old-save blank-home rule.
- [x] **Loonwater terminal-span decision recorded: keep Bismarck.** Its
      terminals span 636 air mi to Green Bay; terminal span is not run
      length. The regional 150–600 mi band is enforced in the lane draw.
- [x] **Fairbanks terminal: no world pin needed; carrier-owned terminal.**
      Home terminals are carrier-owned yards synthesized from
      `terminal_city_keys` ("Chatanika Freight Lines Fairbanks terminal"),
      never a world pin, so Fairbanks having no world `company_yard` or
      `terminal` pin is not a gap. The slice 3 test checks that terminal
      cities are real map cities with carrier-owned terminals.
- [x] **2.0 carrier spread (brief 12).** Three specialist nationals
      (Winterset Refrigerated Lines, Double Springs Linehaul, Open Hearth
      Flatbed Lines, 12 terminals each), fourteen regionals and thirteen
      locals. Lower-48 freight cities in reach of regionals, before then
      after: one 248 / two 258 / three 101 / four 19, then two 141 / three
      286 / four 154 / five 45. Locals hire in 45 cities (was 10). The start
      picker lists 8 to 12 carriers in every lower-48 city (was 4 to 7);
      New York 10, Chicago 12, Dallas 11, Billings 8, Anchorage 2. Worst
      nearest-terminal distance per national: Open Hearth 512 mi (Shelby, MT),
      Summit 482, Double Springs 474, Great Lakes Training 468, Winterset
      455, Northstar 441. Bismarck, Twin Falls and Albuquerque each hold at
      most two nationals' terminals. The picker sorts local, regional,
      national, nearest terminal first, owner-operator last.
      `tests/it/carrier_spread.rs` pins the coverage. Names were checked
      against FMCSA and web listings; the record is in the carriers report.
- [x] **No Canadian carrier yet (Found along the way).** Built 2026-11-25
      (brief 2): thirteen Canadian carriers, two nationals (Longspur
      Transport, Great Shield Transport) hiring in the ten provinces, eight
      regionals (the North regional, Liard River Freight, out of Edmonton,
      Grande Prairie, Hay River, Yellowknife, Whitehorse and Dawson City with
      runs to 1,400 miles) and three locals (Port Lands Cartage, Lachine
      Cartage, Annacis Island Cartage). Hiring follows the US pattern inside
      Canada; no carrier hires across the border. The home region picker has
      seven Canadian rows by province group, and a second owner-operator
      start leases to Longspur. A Canadian city is a home only when some site
      there ships freight a level 1 driver with no certificate can load
      (`has_first_load`, Canada only for now). `tests/it/canadian_start.rs`
      pins it; the list is in the project files,
      `alaska-canada-freight/canadian-carriers-proposed.md`.
- [ ] **Canadian homes waiting for freight sites (Found along the way).**
      Watson Lake, Haines Junction, Fort St. John, Dawson Creek, Fort Nelson,
      Terrace, Smithers, Kitimat, Sept-Îles and Flin Flon wait for real
      freight sites: none ships a load a new driver can take (Terrace,
      Smithers, Kitimat and Sept-Îles ship only flatbed lumber or steel;
      Flin Flon's one site, the Co-op food store, only receives).
- [ ] **The first-load rule in the United States (Found along the way).**
      Run over the United States, the home rule would close 27 homes offered
      today: Blaine, Cape May, Coldfoot, Delta Junction, Denton, Elmira, Fort
      Knox (Alaska), Gainesville (Georgia), Glennallen, Gloucester, Healy,
      Ithaca, Johnstown, Lancaster, Lexington Park, Nikiski, North Pole,
      Pascagoula, Pinehurst, Pittsfield, Point Comfort, Reading, Reedville,
      Sandusky, Soldotna, Tok and Venice (Louisiana). The rule holds for
      Canadian cities until the director rules on that list.
      Before any US home closes, the list needs the measured first board at
      level 1 for each city: `has_first_load` reads curated sites, and some
      of these towns (Reading, Lancaster, Denton) may fill their boards from
      template markets.
- [x] **A Canadian career hears Canadian licence, training, port and
      police words (Found along the way).** Built 2026-12-09. One enum,
      `ff_core::models::country_words::CountryWords`, chooses the words on
      two axes. The career's home country chooses the licence, training and
      port words: a Class 1 licence, or an AZ licence when the home terminal
      is in Ontario; the dangerous goods certificate after training; tank
      and doubles training; and a port pass after a security clearance. The
      country the truck is in chooses the police words: police, police
      officer and police car in Canada, troopers in the US. A US career
      hears every line as before. The rules, waits and prices are the same
      in both countries. The agent server's status names both axes
      (`home_words`, `police_words`).
- [x] **Stop lines put the post's kind after "on this" (Found along the
      way).** A stop reads "A trooper on this highway enforcement saw ..."
      or "A police officer on this highway enforcement saw ...", because the
      post's reason follows "on this". It reads oddly in both countries.
      Stop lines now say only who saw what: "A trooper saw you running
      dark." The lights-and-siren line says what the officer saw you do
      ("saw you following too close"), and the CB log check says "on this
      highway" (2026-12-11).
- [ ] **Two roadside offenses can never be seen (Found along the way).**
      The rolling look checks for a truck running dark at night and for a
      truck in a left lane closed to trucks, but nothing on the drive sets
      either: the truck always reads as lit, and no left lane is ever
      closed to trucks. Their lines and fines exist and are never heard.
- [ ] **A second Alaska regional waits for new Alaska lanes (Found along
      the way).** Chatanika covers every hirable Alaska city today; add a
      second only when the map adds Alaska freight a second carrier would
      run.
- [ ] **Carrier lane areas in other languages (Found along the way).**
      The generated start rows ("{name}: regional company driver, {area}",
      the national specialty rows, their summaries and help) are translated
      in all 11 languages (2026-12-11). Each carrier's lane area ("the
      central plains around Kansas City, Omaha, and Wichita") and specialty
      phrase come from the carrier data and are not in the catalog, so a
      sentence that holds one stays English: "Prairie Link Regional now
      runs freight only in the central plains around ..." is heard in
      English, and the sentence after it is translated.
- [x] **The hand-written company start rows say their kind.** Northstar,
      Great Lakes Training and Summit Value say "national company driver",
      Prairie Link "regional company driver", and their summaries no longer
      repeat it (director's wording, 2026-11-22).
- [x] **Great Lakes Training leaves room for shorter rookie loads.**
      Its run band starts at 250 miles, so the training bias still has lanes
      inside the standard rookie cap.
- [ ] **Show per-move company pay on the carrier website (Found along the
      way).** The game exports the local rate; carrier pages should display
      it in place of per-mile terms.
- [ ] **Knik Arm Cartage runs thin: two cities in its 25-150 mi band.**
      The next AK map adds for an Anchorage local are the Kenai Peninsula
      (Soldotna/Kenai, about 147 road mi) and Seward (about 125 road mi),
      measured by road, not air. Skip Whittier until the Anton Anderson
      Memorial Tunnel schedule and its hazmat limits are modeled. KEEP
      thin for now. Slice 3 plan, §4.
- [ ] **Low priority: retire or retype the ~628 synthesized "{City} Company
      Yard" freight pins.** A yard is not a shipper or receiver; these
      template pins still act as freight endpoints on the board.
- [ ] **Low priority: name the fallback garage as a truck repair shop.** The
      fallback garage borrows `yard_pin_name` for its label; it should be
      named as a truck repair shop in that city instead.

### ALCAN and Alaska (B3 road graph; international systems partial)

The main roadmap now records the data slices already present on this
branch. The older Phase A/B plan checklists are not a live completion list.

- [x] **Phase A: bidirectional ALCAN corridor to Fairbanks.** Bellingham
      through Blaine/Pacific Highway, Surrey, Prince George, Dawson Creek,
      Fort St. John, Fort Nelson, Watson Lake, Whitehorse, and Tok to
      Fairbanks. Both crossings carry through-freight metadata in both
      directions. The Alaska Highway line is identified as Alcan, with the
      Beaver Creek post represented on the Tok-to-Whitehorse approach.
      Canadian towns were pass-through fuel/rest stops until loads across
      the border opened them (see "Canada: all routes in and baked").
- [x] **Posted speed profiles on the Yukon and northern BC legs.** Canadian
      bare OSM speed values are interpreted as km/h; Alaska's 55 mph fallback
      applies only to the Alaska stretch of a cross-border leg.
- [x] **British Columbia's heavy-truck speed limiter.** Covered trucks are
      capped at 105 km/h independently of posted road limits. No Yukon
      limiter requirement was found, so Yukon has none.
- [x] **Canadian diesel prices for BC and Yukon.** Prices use Statistics
      Canada's 2025 annual averages for Vancouver and Whitehorse.
- [x] **Phase B1: Tok Cutoff and Glenn Highway to Anchorage.** Tok to
      Glennallen, Palmer, and Anchorage is connected in both directions,
      without a ferry or a detour through Fairbanks.
- [x] **Phase B2: Parks Highway to Anchorage.** Fairbanks to Nenana,
      Healy, Wasilla, and Anchorage, plus the Palmer–Wasilla connector,
      is connected in both directions. This is the defined B1/B2 road
      scope, not complete Alaska map enrichment.
- [x] **Phase B3: Alaska roads reach the peninsula, Valdez, and Deadhorse.**
      Tok–Fairbanks now passes through Delta Junction; Valdez connects via
      Glennallen; Anchorage reaches Seward and Soldotna, with Kenai and Homer
      beyond Soldotna; and the Dalton Highway runs from Fairbanks through
      Coldfoot to Deadhorse. Paid miles were milepost differences until the
      2026-11-22 rebuild, which pays the driven length of each road. Verified freight endpoints serve Valdez, Kenai,
      Seward, and Homer, and those towns carry only their real freight
      sites: the Valdez container terminal, Silver Bay Seafoods in Valdez and
      Seward, the Alaska Railroad dock and yard in Seward, and Carlile and
      Inlet Fish Producers in Kenai, with no template warehouses, grain
      elevators or rail ramps. Atigun Pass is spoken at the Dalton's top,
      its DEM grade spikes are capped at the BLM's 12%, its unposted
      stretches run at the Dalton's 50 mph, and Colville sells diesel at
      Deadhorse. Thompson Pass, Keystone Canyon and Isabel Pass are spoken on
      the Richardson Highway.
- [x] **Every Alaska road route, rebuilt (2026-11-22).** All 55 Alaska legs
      and the Yukon legs that reach Alaska carry their real road from
      OpenStreetMap with the full layer set (curves, grades, lanes, speed
      postings, towns, landmarks, HPMS terrain, traffic and pavement); the
      Bear Valley–Whittier tunnel leg was left as authored. New towns: North
      Pole (Petro Star refinery), Nikiski (Marathon Kenai refinery), Port
      MacKenzie, the Fort Knox mine, Skagway (Alaska Marine Lines and Petro
      Marine) and Haines and Haines Junction as fuel stops. New crossings:
      Pleasant Camp and Dalton Cache on the Haines Highway, Fraser and
      Skagway on the Klondike Highway. The Alaska Highway now splits at
      Haines Junction and the Richardson at North Pole. The pass and town
      checkpoints were re-placed on the new roads from OpenStreetMap, and
      the report is
      `/mnt/project-files/career-2.0-alpha/alaska-routes-report.md`.
- [ ] (Found along the way) Taylor Highway to Eagle and the Top of the World
      Highway to Dawson City are left out until the map has a seasonal road
      rule: both close in winter, and Little Gold Creek and Poker Creek open
      only in summer. Planned for 2.3 with the seasonal roads (owner,
      2026-12-25).
- [x] **Stops and fuel on the Alaska routes (2026-11-22).** Brief 5's
      list (`docs/stops/canada-alaska.json`) is placed on the rebuilt and
      split legs, and `docs/stops/alaska-routes.json` adds the town diesel a
      through route passes (Coldfoot, Delta Junction, Glennallen, Tok,
      Healy, Cantwell, Nenana, Fox, Valdez, Whitehorse, Carcross Corner,
      Skagway, Haines, Haines Junction) plus two rest areas with sleep: the
      Farthest North Spruce wayside on the Dalton and East Fork on the Parks
      Highway. No route has a fuel gap over 200 miles except the Dalton's
      real ones: Coldfoot to Deadhorse (240) and Fairbanks to Coldfoot
      (238, with Yukon River Camp left out as summer-only). The fuel range
      warning names the 240 miles leaving Coldfoot (a test pins it).
- [x] (Found along the way) Tok–Haines Junction (291 mi) has a 10-hour
      stop (2026-12-09, stops third pass): the 1202 Motor Inn at Beaver
      Creek and the Talbot Arm Motel at Destruction Bay, both open year
      round with diesel by their listings (Travel Yukon, Bell's Alaska), now
      offer a night. The longest stretch without one is 116 miles. Yukon
      rest areas stay short stops: Yukon does not allow camping in the
      highway right-of-way.
- [ ] (Found along the way) The two Alaska sleep stops rest on 17 AAC
      05.045 (parking limited only by posted limits); their posted limits
      and winter plowing are assumed, not verified. Yukon River Camp's
      winter fuel would close the Fairbanks–Coldfoot gap if confirmed.
- [ ] (Found along the way) The Alaska Highway sign sheet's six Tok-leg
      signs were renamed to the split legs at Haines Junction; the sheet is
      still not baked (placeholder copy).
- [x] (Found along the way) Spring weight notices were checked only for the
      roads already listed. Read 2026-12-09 from every 2026 Central, Northern
      and Southcoast notice: Knik-Goose Bay Road to Port MacKenzie takes the
      Mat-Su area-wide paved rate, 75 percent from 20 April to 8 June (CR
      223441, CR 224048). The others get no window: the Kenai Spur past MP 5
      is held at 100 percent, the Fort Knox leg leaves the Steese before the
      85 percent stretch at MP 21, and the Southcoast notices restrict only
      Kodiak roads, so the Klondike and Haines highways are never restricted.
- [ ] (Found along the way) The Soldotna to Kenai leg carries the Kenai
      Spur's 85 percent window for its whole length, but the notices restrict
      only MP 0 to 5 at 85 percent; MP 5 onward is 100 percent. The model
      holds one rate per leg.
- [ ] (Found along the way) Alaska pays the driven road length now, a mile
      or two off the milepost reckoning on most roads (Glennallen–Palmer is
      140, mileposts say 145). Owner, 2026-12-09: keep the driven miles.
- [x] (Found along the way) Stored elevation samples on rebuilt legs were
      about 25 miles apart, so a pass summit was not among them and the
      radio's elevation reading missed Atigun and Thompson passes. Fixed
      2026-12-09 (`cargo tools dem-profile`): each Canadian and Alaska leg
      keeps the 25-mile grid, the highest reading within a mile of each
      named pass or summit, and every high or low point more than 200 ft
      (the storage tolerance) off the line between its neighbours; 2,448
      samples became 4,757, the 32 legs of PRs 994 and 1000 bring the
      total to 5,100, and the six Delta and Nanaimo legs of PR 1004 to
      5,136.
- [x] (Found along the way) The Watson Lake legs in Yukon said two lanes
      each way on a two-lane road. `cargo tools leg-lanes` now derives a
      leg's lanes and divided from its lane record (read miles only) for
      every leg touching Canada and every Alaska leg: 294 legs changed, the
      Watson Lake legs are one lane each way (2026-12-09).
- [x] (Found along the way) After any `osm-lanes` re-read, run `leg-lanes`
      and then `ca-traffic` again: the leg values come from the lane record,
      and the count rows fall back to the leg's lanes. `osm-refresh` runs
      both after `osm-lanes` since 2026-12-23 (`ca-traffic --stored`, which
      keeps the stored counts and needs no network).
- [ ] (Found along the way) 39 legs keep their old leg-level lanes because
      under half their miles carry an OSM lanes tag (Yellowhead and
      Highway 16 west of Prince George, Glenn Highway to Delta Junction,
      Regina to Yorkton, the Sault bridge and others; `leg-lanes` lists
      them). They need lane tags read or a published lane count.
- [x] **Alaska's 2026 spring-breakup weight limits.** DOT&PF notices apply
      85% limits to listed corridors by leg; dispatch derives each truck's
      axle cap, filters overweight restricted routes from the route menu, and
      does not retrofit jobs dispatched before a window.
- [x] **Jurisdiction-aware Alaska and Canadian driver HOS.** The clock follows
      the current jurisdiction: Alaska limits, Canadian south-of-60 and
      north-of-60 limits, their cycle rules, and one spoken notice at each
      rule change; lower-48 behavior remains unchanged.
- [x] **Public lots are fuel/rest stops, not freight yards.** Curated
      `travel_center` and `truck_parking` pins have no freight cargo roles;
      Delta Junction, Coldfoot, and Soldotna are pass-through markets with no
      freight offers until a freight endpoint is verified.
      Anchorage has a separate Port/Ship Creek freight terminal; Fairbanks
      has curated grocery/retail, building-material, and cross-dock pins.
- [ ] **Partial: cross-border rules and clearance.** A playable customs
      clearance/inspection flow now covers the Alaska Highway and southbound
      Blaine ports, and BC's 105 km/h heavy-truck limiter and 2025 BC/Yukon
      diesel prices are modeled. The Alaska and Canadian driver HOS clock is
      jurisdiction-aware; remaining Canadian HOS provisions, other Canadian
      statutory truck-speed caps, and broader CAD/foreign exchange remain
      open. Listed Alaska spring-breakup limits are modeled, but the corridor
      does not establish full Canadian regulatory compliance. Full Canada and
      Europe remain planned.
- [x] **Alaska freight follows the real lanes (2026-11-25).** One lane
      table in `jobs::cross_border` decides every board, relay and playtest
      offer: home, border, home transit (the lower 48 and Alaska through
      Canada), cabotage and foreign transit, by the carrier's base country
      (`base_country` in `carriers.json`, default US) and its `cross_border`
      authority. A home load through Canada travels in bond (`sim::bond`:
      filed, in bond, closed), with its own customs lines at both booths and
      in the save. Road loads between Alaska and the lower 48 carry only road
      freight (steel, lumber, machinery and construction, read from Mercer;
      food and refrigerated, assumed), because Alaska's other freight sails;
      every other home transit lane (Anchorage to Skagway or Haines through
      the Yukon, a Canadian load through the US) takes any freight that may
      cross (director ruling, 2026-11-25). Port and distribution sites in Alaska
      carry `ships_in_state`, so freight off the ship stays in the state.
      Real sites added: the TOTE, Matson and Carlile docks at Tacoma, Alaska
      Marine Lines at Seattle, the TOTE and Matson terminals at the Port of
      Alaska, Carlile, Lynden, Spenard Builders Supply and Costco in
      Anchorage, Lynden, Alaska West Express and Sourdough Express in
      Fairbanks, and Carlile and Lynden at Deadhorse (which replace the
      generated yard). Report:
      `/mnt/project-files/alaska-canada-freight/brief-1-report.md`.
- [x] **Loads out of Alaska (2026-11-30, brief B of "Give Alaska drivers a
      way out").** Copper River Seafoods and Alaska West Express in
      Anchorage, and Alaska West Express in Fairbanks (its trait removed,
      on Lynden's page), ship out of Alaska by road; Haines Packing Company
      and the Alaska Marine Lines service center give Haines a board.
      Chatanika Freight Lines carries `highway_home_state` (`AK`): a run
      with one end in Alaska is capped by the level alone, a run inside
      Alaska keeps 600 miles, away from Alaska its board posts only loads
      home, and a run out ends only where a load home waits. Report:
      `/mnt/project-files/alaska-way-out/brief-b-report.md`.
- [ ] (Found along the way) About 1 load in 20 from Anchorage and Fairbanks
      ends where there is no board for the driver: Nikiski and North Pole
      (refineries whose fuel needs level 16 and the tank and hazmat
      credentials) and the Fort Knox mine (receives only). A company
      driver gets dispatch's paid empty move to the nearest town with a
      load; an owner-operator meets an empty board and drives on empty.
- [x] (Found along the way) An owner-operator's boards at Skagway and
      Haines post fewer than 8 loads from level 4 (Skagway 3.9 to 7.1,
      Haines 3.5 to 7.0 loads a board): a board slot whose destination takes none of the
      shipper's freight is dropped, not stepped past. Chatanika's boards
      step past such a town (brief B); doing it for every carrier changes
      boards map-wide and needs its own measurement. Fixed by the board
      draw that steps past such a town for every carrier (2026-12-10):
      200 boards at each town, levels 1 to 30, all post 8 loads
      (measured 2026-12-11).
- [ ] (Found along the way) Lower pay southbound out of Canada (FreightWaves,
      2019).
- [x] A carrier without Canadian authority is not offered a lane between two
      lower 48 cities whose road enters Canada (director ruling,
      2026-11-25). Measured from Detroit, Port Huron, Buffalo, Sault Ste.
      Marie and Bangor at levels 8 and 20: no lower 48 pair routes through
      Canada today (a route between two US cities stays in the US when a US
      road exists); the only such lanes are the 25 Alaska towns, so a
      carrier without authority loses those and nothing else (688 US
      destinations for Northstar, 663 for Great Lakes Training, Ecorse River
      Cartage and Kittatinny Crossroads).
- [x] Independent owner-operators apply for Canadian authority (US
      authority for a Canadian-based driver) in Business status
      (`models::border_authority`, director brief 2026-12-01). Own authority
      is domestic until then: 2,500 dollars, about 10 game days, a CDL not
      suspended and a record under the carrier review floor. Before this an
      independent kept their last carrier's authority: one who left Great
      Lakes Training could never cross, one who left Northstar crossed free.
      Careers already at own authority keep their lanes (held on load).
- [ ] (Found along the way) Realistic hiring phase 3 (the safety audit) must
      end Canadian authority when own authority is revoked, and naming the
      company must move base country onto the company's own record (today
      it is read off the last carrier key).
- [x] (Release gate) An independent's direct-freight board ran inside
      their last carrier's run band and home-state rule. Measured
      2026-12-01, level 25, 200 boards of 8: a Des Plaines Cartage key out
      of Chicago topped out at 148 miles (a Northstar key: 2,355, 780 loads
      over 600); a Prairie Link key out of Kansas City at 597 (Northstar:
      2,032, 832 over 600); a Chatanika key in Anchorage at 388, all in
      Alaska. Out of Chicago, Kansas City or Seattle a Chatanika
      independent's board posted nothing: 200 empty boards each, which cost
      the drive. Fixed 2026-12-01: at own authority the board reads no
      carrier record (`LaneAuthority::own_authority`), so every US key gives
      the Northstar figures from the same city (Chicago 2,355; Kansas City
      2,032; Seattle 2,996), Chatanika in Anchorage reaches 856, and no
      board is empty. A Northstar independent's board is unchanged to the
      load. A board cached under the old rules is drawn again.
- [ ] (Found along the way) An independent in Alaska with Canadian
      authority held is listed fewer loads out of Alaska than a Chatanika key
      gave (2026-12-01, level 25, 200 boards of 8): out of Anchorage 332 of
      1,600 loads left Alaska before and 150 after, so about one board in
      two lists a way out where five in six did; out of Fairbanks 320 before
      and 184 after. It follows from the ruling (the board reads no carrier
      record, so the home-state rule no longer pushes loads out), and is a
      balance point for Orinks.
- [x] Every Alaska site that ships, authored or stand-in, ships inside
      Alaska (director ruling, 2026-11-25), DERIVED from the site's kind;
      exceptions are the Kenai, Seward and Valdez seafood plants (ASSUMED:
      seafood leaves by road) and the Skagway and Haines sites. An in-state
      slot steps past towns with no receiver for its cargo, so every Alaska
      board with a site stays full (Wasilla 3.6 to 8.0 a board at level 20).
- [ ] (Found along the way) The Canadian carrier's transit rule is ASSUMED:
      a Canadian load through the United States is allowed in bond, the
      mirror of the US rule; no page read says either way.
- [x] (Found along the way) Canadian carriers, home cities and boards
      (brief 2). Built 2026-11-25: the carriers carry `base_country`, and
      their boards run on the lane table.
- [x] **Canadian boards follow the survey's border share (brief 2).** A
      Canadian carrier's board in Canada draws a US destination at
      `CANADIAN_BORDER_WEIGHT`, derived: the value at which the
      reference fleet (every Canadian carrier with each city where it hires
      and the home rule passes, levels 1, 8 and 20 in equal parts, an
      assumed mix) measures the 2018 transborder share of long-distance
      for-hire shipments, 19.2% (Statistics Canada table 23-10-0219-01). It
      measures 19.15%, against 34.5% with no weight, over 532 pairs at 3
      levels (1,596 cells, 1,592 that post loads); a slow test holds it
      inside 19.0 to 21.5%, the table's 2014 to 2018 range. The nationals
      stay well above 19% and the regionals fall below it. That was w = 0.29.
      Recalibrated 2026-12-08 to w = 0.15: once boards held each carrier's
      run-band minimum, the fleet measured 46.0% with no weight and 31.9% at
      0.29, failing the slow test. The minimum alone moved it; with the
      minimum switched off the fleet measured 19.15% again. In the same
      change the Canadian nationals' minimum went from 400 to 250 miles
      (Orinks, 2026-12-08), and the fleet now measures 19.33%.
- [x] (Found along the way) Loaded miles across the border on Canadian
      boards, a check not fitted into the weight: with it, 41.4% of the
      reference fleet's loaded miles (pooled: its US loaded miles over all
      its loaded miles) are on transborder loads, against 38.7% of
      tonne-kilometres and 39.6% of shipment-kilometres (derived: 10.0 M at
      1,504 km against 53.7 M at 427 km) in the same survey. Without the
      weight it is 63.7%.
- [x] (Found along the way) Canadian nationals' minimum run lowered from
      400 to 250 miles (2026-12-08). At 400, copied from the US nationals,
      the minimum ruled out Toronto to Montreal, the busiest Canadian lane.
      A level 1 board fell back to the four nearest lanes above 400 miles,
      which from Toronto were all in the US. To bring the fleet back to
      19.2%, the weight had to fall to 0.085. Loaded miles on transborder
      loads then fell to 26.5%, against the survey's 38.7%. At 250, a level
      1 Longspur board in Toronto is half US (80 of 160 loads), the weight is
      0.15, and loaded miles are 31.2%.
- [ ] (Found along the way) A level 1 national board in Toronto has too few
      lanes between 250 and 300 miles for the border weight to change it.
      It holds 80 of 160 US loads at any weight, because the spread picks
      distinct destinations. Toronto to Montreal (about 340 miles) still
      opens only at level 2.
- [ ] (Found along the way, test lever) A drive staged with the agent
      server's `start_at` that begins in the other country speaks the origin
      country's units for a few seconds, until "Speeds and distances are in
      miles now." Seen staging Fargo and Winnipeg starts. A real drive starts
      in its origin's country, so only the staging lever shows it.
- [ ] (Found along the way) Highway 75 from Winnipeg to the border has no
      stop with a lot to sleep in before the border itself. The only lots
      are the four truck lots at Emerson and Pembina, 69 to 72 miles out
      (named for those towns since 2026-12-09). Manitoba publishes no rule
      on overnight stays at its rest areas, so none between was added.
- [x] (Found along the way, fixed 2026-12-09) Unnamed truck lots took the
      name "Truck parking near" the leg's end city. The rule lived in the
      first West pass's curation script, not in the game or the tools, so
      the nine wrong names were fixed in the West list by the nearest place
      to each lot: Pembina (three), Emerson, North Portal, Oak Bluff,
      Headingley, Nanton and Balgonie. Earlier text: On I-29 at Pembina (exit 215) and on the Manitoba side of
      the Winnipeg to Grand Forks leg, lots 60 miles from Winnipeg are
      called "Truck parking near Winnipeg". Rename by the nearest place when
      the stop names are next rebuilt.
- [ ] (Found along the way) US carriers' share of loads into Canada is still
      the plain distance weighting. No published share of US for-hire loads
      that cross into Canada was found (plan doc, Sources).
- [ ] (Found along the way) The border weight's survey year is 2018, the
      last in the table. Recalibrate when Statistics Canada publishes a later
      year of the origin and destination survey.
- [ ] (Found along the way) The two Deadhorse sites sit at the airport and
      the place centroid: neither terminal has an OpenStreetMap object (the
      2026-11-30 planet maps no Carlile or Lynden building in Deadhorse, and
      Carlile's page gives only "Deadhorse Airport"), so they keep the
      representative approach. The other new Alaska sites have street
      chains where their mapped object allows one (2026-12-09).
- [ ] **Canadian daily rules.** Daily limits and daily off-duty
      requirements, Canadian split sleeper, adverse-driving extensions, and
      deferral are not modeled.
- [ ] **Canadian cycle 2, for 2.4** (owner approved 2026-11-28; moved to 2.4
      on 2026-12-09). 120 hours on duty in 14 days, 24 hours off in a row
      before passing 70 hours on duty (80 north of 60), 72 hours off in a
      row to reset, 36 hours off to switch from cycle 1 to cycle 2 and 72
      to switch back (SOR/2005-313 ss. 24 to 29 and 49 to 54).
- [ ] **US 7-day cycles, for 2.4** (approved by the owner
      2026-11-28; moved to 2.4 on 2026-12-09). The lower 48 runs
      only 70 hours in 8 days and Alaska only 80 hours in 8 days. Missing: 60 hours in 7
      days (49 CFR 395.3(b)(1), for a carrier that does not run every day
      of the week) and Alaska's 70 hours in 7 days (395.1(h)). The carrier's
      schedule decides which applies, so the cycle comes from the carrier,
      and from the player's own choice under their own authority.
      The 34-hour restart is the same for both.
- [ ] **Route-wide HOS planning.** The job planner and planning hints use one
      rule set for the entire route rather than switching at jurisdiction
      boundaries. Since 2026-11-25 (brief 2 review) a plan for a route that
      stays in Canada starts from the Canadian counts (`ca_driving_min`,
      `ca_on_duty_min`), and a route that enters the United States from the
      US counts; the plan itself stays on US daily rules, and only the
      starting clock changes (`jobs::start_counts`).
  - [x] A route that stays in Canada is planned on Canadian daily rules
        (2026-12-07): 13 driving hours and 14 on duty a shift, 8-hour sleeps,
        no 30-minute break (`HosPlan::sleep_h`). The board's trip hours, the
        load's deadline line ("with an 8-hour rest") and the planning hint
        say 8 hours there.
  - [ ] A team's hand-back still waits for the player's 10-hour rest in
        Canada, where 8 hours clear the Canadian counts, so "Your 10-hour
        rest is in." stays true but asks more than the law.
- [x] **Canadian rest menus.** Built 2026-11-25, corrected the same day
      (brief 2 review): a full night is 8 hours only under Canadian rules
      when the rest of the trip stays in Canada (`hos::FullNight`, chosen
      from the rules in force and `Trip::road_ahead_stays_in_canada`; the
      agent server's `status` reports `full_night`). Then the rest menu,
      the rest preview, the lot and the motel rows (the rest stop's and the
      full lot's) and the duty-window warning offer the 8-hour night, each
      in a line of its own ("Sleep 8 hours", "take a full 8-hour reset").
      The night ends the Canadian counts (SOR/2005-313 s.13) and leaves the
      US counts running, which want 10 consecutive hours. A road ahead that
      enters the United States, or no trip at all, gets the 10-hour night,
      which ends both. The terminal sleeps 10 hours everywhere: it is where
      a driver who spent the US counts in Canada clears them before a US
      load. Second pass (same day): under Canadian rules with the United
      States ahead, the C key, the pad's hours readout, the status line and
      the ELD app add "US hours rules. {} of driving and {} on duty left."
      after the Canadian sentence, and the board's accept confirm reads it
      in place of the Canadian readout when the plan started from the US
      counts. The split rest sentence is a US sentence: under Canadian rules
      it is spoken only after that line, and on a road that stays in Canada
      it is silent in the preview, the wake line and the readout.
      Five-by-Two still takes 10 hours in the bunk; the 8-hour night does
      not earn it.
      The ELD route note and the last-stop warning plan from the limit that
      comes first on the road ahead (`HosClock::next_limit_ahead`): with
      the United States ahead, a US limit nearer than the Canadian ones.
      Before, a driver with 33 minutes of US driving left was told "No rest
      stop needed first" on a load to Fargo.
- [ ] **Alaska cycle restart.** The 34-hour restart is an assumption; verify
      its applicability under Alaska's rules.
- [x] **Whittier tunnel.** Whittier is connected through the Anton Anderson
      Memorial Tunnel, including its published alternating vehicle gates and
      Bear Valley round-trip toll.
- [x] **Ferries of any kind.** The ferry is a time jump (owner ruling,
      2026-11-30): an owner-operator with no load boards at the terminal
      (Ferry sailings; owner-operators only is the director's decision,
      following the owner's 2026-08-20 bobtail ruling) and the career
      resumes at the far port's ferry terminal, the wait and the crossing
      off duty. Sailings are met on the weekday the game names the day. Alaska Marine Highway
      timetables and check-in times for all of 2026 are in
      `data/ferries.json`, read from the operator's season schedules;
      `docs/ferry-design.md` has the format and the state table.
- [ ] (Found along the way) **Ferry fares are assumed.** The operator
      prices only in its booking tool, with prices that rise as space
      sells, and commercial vehicles through its Commercial Services Desk;
      every fare in `data/ferries.json` is a stated per-foot assumption until
      someone prices a sailing.
- [ ] (Found along the way) **Ferry times are read by eye** from the
      operator's schedule graphs (about half an hour either way), and the
      2026-27 winter graphs carry placeholder dates, so which Friday sails
      direct to Skagway after October is assumed. Re-read from the published
      timetable when it is out.
- [x] (Found along the way) **A menu's intro help is never spoken on
      desktop when the menu has rows**: F1 reads the focused row's help, and
      the intro is heard only on an empty menu. Sweep which menus keep
      information only there. Swept (2026-12-11). Five facts moved to
      where a player hears them: the pickup screen's Escape, the dispatch
      board's Tab, a carrier choice being final, the practice road, and
      buying trailers under own authority. Intros that only repeated their
      rows were cut back to their controls.
- [x] **Loads that ride a ferry (Brief C)**, company drivers included. A
      load goes by ferry only when the road is closed to the carrier or over
      its mileage cap: one trailer of 48 feet or less, under 70,000 pounds
      gross, never placarded, on the Bellingham ships (the loaded truck is
      69 feet; the day boats and the Aurora take 60). The drive ends at the
      terminal, the truck checks in or is rebooked, boards, and drives on
      from the far port. A stranded company driver in Haines or Skagway is
      repositioned by ferry. `docs/ferry-design.md` has the rules.
- [ ] (Found along the way) **No building-supply receiver in Haines or
      Skagway.** Only the grocery stores could be sourced (Howser's IGA,
      Fairway Skagway); the Haines hardware store's page names no address,
      so it was left out, and flatbed freight to those towns has no dock.
      Tried again 2026-12-09: Lutak Lumber is listed only on "Haines
      Highway", with no number and no current status, so it stays out.
- [ ] (Found along the way) **Ferry loads leave only on the Bellingham
      ships.** The day boats and the Aurora are 60 feet, under the loaded
      truck's 69, so no load rides a day boat between Haines and Skagway,
      Juneau and Haines or Juneau and Skagway, or the Whittier-Valdez
      ferry. The Bellingham ship's own calls between those towns carry
      loads.
- [x] (Found along the way) **An owner-operator stuck in a port town.**
      Leased to a carrier without Canadian authority, in Skagway with an
      empty board, no road for the bobtail row and less cash than the fare,
      nothing caught them. Fixed by the director's ruling 3: they may board
      for a town with a load, and the fare goes on what they owe.
- [x] (Found along the way) **An owner-operator's Canadian authority was
      their last carrier's.** Answered by the authority application (PR
      917) and the independent's own board (PR 919): a leased owner-operator
      runs under the carrier they are leased to, an independent under their
      own authority. Ferry lanes, the ferry relay and ruling 3 ask the same
      authority (2026-12-01). An independent without Canadian authority in
      Skagway meets an empty board and no town by road, so ruling 3 lets
      them board for Bellingham on what they owe. With it, Whitehorse is 110
      miles by road and the ruling does not apply. In Anchorage, without it
      no load leaves Alaska, since the road to Haines crosses the Yukon.
- [x] **Ferry-only towns (Brief D): Juneau and Ketchikan.** Both are on the
      map with no road. The Bellingham ship calls at each (Ketchikan on
      Sunday, Juneau on Monday northbound), day boats run Juneau to Haines
      and Skagway, and a load can ride any Bellingham ship route that takes
      the loaded truck both ways. Each town has sourced diesel, a grocery
      receiver and a seafood shipper; Ketchikan also has a building-supply
      yard. No carrier hires there, and a company driver with nothing to
      take is sent on the shortest crossing to a town with a load.
      `docs/ferry-design.md` has the rules.
- [ ] (Found along the way) **Kodiak and Cordova stay off the map (owner's
      decision, 2026-12-03).** Kodiak's ship, the Tustumena, loads by vehicle
      elevator and takes 40 feet and 60,000 pounds; Cordova's, the Aurora,
      takes 60 feet against the loaded truck's 69 and is in overhaul from
      October 2026 to March 2027 (the operator's Vessel and Vehicle Weight
      Restrictions sheet, June 2025). Neither can carry the game's truck.
- [x] (Found along the way) **Dispatch steers a truck out of Alaska when
      its carrier has no terminal there (owner's choice, 2026-12-03).** A
      truck outside its carrier's home states (derived from the road map)
      gets a load back first in the assignment order and as the
      recommended row ("a load out of Alaska"). Northstar at level 5, 100
      walks of up to 20 loads: from Anchorage 89 reach the lower 48
      (53 before), from Haines 98 (54). `docs/dispatch-realism-design.md`
      has the rule and the numbers.
- [ ] (Found along the way) **At level 3, Anchorage and Fairbanks rarely
      post a load out.** With dispatch steering, 82 of 100 walks from each
      still never leave in 20 loads: a load back was on 18 boards of about
      1,850. Left as it is (director's ruling, 2026-12-03): a national's
      level 3 driver reaches those towns only after landing in Haines or
      Skagway on a rare ferry load, and from Haines 88 walks in 100 leave.
      Working a driver toward a port over several loads belongs to the
      dispatcher that plans ahead.
- [ ] (Found along the way) **Sitka, Wrangell and Petersburg** are on the
      same Bellingham ship as Juneau and Ketchikan and are the next towns to
      add the same way.
- [x] (Found along the way) **Facility streets for Juneau and Ketchikan.**
      Street chains since 2026-12-09 from the US run of
      `cargo tools facility-approaches`: Alaska Glacier Seafoods, Fred Meyer,
      Safeway and The Home Depot in Juneau, Madison Lumber and Safeway in
      Ketchikan. Silver Bay Seafoods Ketchikan has no mapped object with its
      name and keeps the plain approach.
- [x] (Found along the way) **No building-supply receiver in Juneau.** The
      Home Depot at 5201 Commercial Boulevard takes building materials and
      lumber since 2026-12-09.
- [x] **Newfoundland ferry** (2026-12-09). Marine Atlantic sails North
      Sydney to Port aux Basques all year and to Argentia from June 19 to
      October 3, fares in Canadian dollars. Eight island towns (Port aux
      Basques, Corner Brook, Deer Lake, Grand Falls-Windsor, Gander,
      Clarenville, St. John's, Argentia) and 16 legs on the Trans-Canada
      Highway and the Argentia road, Newfoundland Time at UTC-3:30 by
      position, and the island's climate row read at Gander. No carrier
      hires on the island. Route 510 and the Blanc-Sablon ferry are a
      report only (map roadmap files, brief 11).
- [ ] (Found along the way) **Newfoundland side roads.** The Burin and
      Bonavista peninsulas and the Northern Peninsula (Route 430 to St.
      Barbe and the Blanc-Sablon ferry) are not on the map.
- [x] (Found along the way) **Re-read the Newfoundland speed limits** with
      `osm-speed-limits` once its sampler reads between the road line's
      points. The island's legs were read with the old sampler. Re-read
      2026-12-11 from a cut of the 2026-11-30 planet: 13 of the 16 legs
      moved a posting by up to 1.2 miles, and two 50 km/h zones of 0.2 and
      0.3 mile are new.
- [ ] (Found along the way) **Marine Atlantic's restricted sailings.** Some
      06:30 and 17:45 sailings take commercial or dangerous-goods traffic
      only, and December 24 to 26 run fewer sailings; the game treats every
      stored sailing as open to any truck.
- [ ] (Found along the way) **Read real shippers in Gander, Grand
      Falls-Windsor and Port aux Basques.** Their only read site is a
      grocery store that ships nothing, so their boards post from template
      sites (a company yard, a cross-dock, a warehouse, a plant). The rail
      ramp template is switched off on the island, which has had no railway
      since 1988.
- [x] (Found along the way) **`leg-lanes` can split one road's two
      directions.** It judges `divided` on each direction's own read share,
      so St. John's to Clarenville reads undivided while Clarenville to St.
      John's reads divided. Fixed 2026-12-11: a road stored both ways is
      judged on both legs' read miles together, so both say the same
      `divided`; each keeps its own lane count unless its own reading is
      too thin. Seven legs changed, and `ca-traffic` was re-run on them.
      Four pairs still differ on the lane count, which can be real (one
      carriageway wider than the other): Brampton and Mississauga, Gatineau
      and Ottawa, Niagara Falls and St. Catharines, Nanaimo and Port
      Alberni.
- [x] **Ferries for more than one operator** (2026-12-09). `data/ferries.json`
      holds a list of operators, each with its own ports, currency, limits,
      freight rule and routes. Fares may be length bands or a base plus a
      per-metre or per-foot rate, with a driver charge or the driver
      included, and a surcharge. A Canadian fare is spoken in Canadian
      dollars and paid in US dollars. Timetables may be weekly seasons or a
      calendar of day patterns. Under Canadian rules a crossing over 5 hours
      is logged as sleeper berth (SOR/2005-313 s.17). Road parts of the map
      are derived once, and no carrier hires off the mainland. The Alaska
      routes behave as before; `docs/ferry-design.md` has the format.
- [x] **Vancouver Island ferry.** BC Ferries' Tsawwassen to Duke Point
      route, a two-hour crossing, carries the truck between Delta and
      Nanaimo. Only towns with a real shipper were added (owner,
      2026-12-09): Delta (GCT Deltaport, a Lineage cold store), Nanaimo
      (Harmac Pacific, the Duke Point sawmill) and Port Alberni (the Domtar
      paper mill), with legs Delta to Surrey and to Vancouver and Nanaimo to
      Port Alberni. Fares are read in Canadian dollars (8 dollars a foot, 21
      for the driver, a 5 percent fuel surcharge); no placarded load rides
      (BC Ferries sends those by barge); check-in closes 30 minutes before
      a sailing. No carrier hires in Nanaimo or Port Alberni. Costco
      Nanaimo and Walmart Port Alberni take food, retail and general freight
      from the mainland.
- [ ] (Found along the way) **Tsawwassen to Duke Point summer sailings are
      assumed.** BC Ferries publishes only October 2026 to March 2027; April
      to mid-October repeats the October pattern, labelled assumed, until
      the 2027 summer timetable is out.
- [ ] (Found along the way) **The Delta, Nanaimo and Port Alberni legs
      wait for an `osm-speed-limits` re-run** after the sampler fix.
- [ ] **Quebec ferries** are paused (owner, 2026-12-09).
- [ ] **Cape May–Lewes ferry.** Cape May is on the map since 2026-11-22 and
      the ferry carries trucks across Delaware Bay to Lewes; it waits for
      ferries, and Lewes is not a city yet.
- [x] **Whittier–Valdez ferry.** M/V Aurora, from mid-January to the end of
      September in 2026 (overhaul from 1 October to 5 March 2027), as a
      passage from the terminal; no freight rides it yet.
- [ ] **Event-voice reissues read as repeats.** (Found along the way,
      2026-10-11.) When a route line flushes the event voice while an
      earlier route line is still waiting unheard, the pacer reissues that
      line, interrupting; the voice hears it once, but the event log shows
      it twice (the Whittier gate line before "Speed limit reduced to 25").
      Hampton's merge cue replaying after a Clock readout is the sibling
      rescue: an info key cut the cue mid-sentence on a shared voice, so it
      is handed back by design. Both are pacer policy, not tunnel code.
- [x] **Tunnel refusal hold.** Fixed: dispatch plans regulated loads
      around tunnels that refuse them, departure offers only legal roads, and
      a truck that still reaches one is re-planned from that city.
- [x] **Tunnels with truck rules across the map.** Eisenhower-Johnson, Fort
      McHenry, the Boston tunnels, Hampton Roads and Chesapeake Bay
      bridge-tunnels and the Pennsylvania Turnpike tunnels carry their
      published cargo rules, and refused loads take real legal detour legs
      into Boston, around Baltimore on I-695 and over Loveland Pass (see
      docs/road-crossings.md).
- [x] **Bridges with truck rules.** The San Francisco-Oakland Bay Bridge
      hazmat rule, the Mackinac Bridge toll and the published Chesapeake Bay
      Bridge-Tunnel toll are modelled (see docs/road-crossings.md).
- [x] **Bridge wind closures.** The Chesapeake Bay Bridge-Tunnel and
      Mackinac Bridge judge sustained wind at the leg start (live: the NWS
      station nearest the crossing; simulated: high winds peak at 25 to
      55 mph, storm gusts at 30 to 45, easing over 4 hours): escorts and
      closures are waited out on duty, then detoured, or held until the
      wind drops.
- [ ] (Found along the way) **Distant wind station.** Live bridge wind is
      read at the NWS station nearest the crossing however far away it is;
      a station well off the water may read calmer than the span. Weigh
      the distance, or fall back to the simulated blow past some range.
- [ ] **Wind for the Mackinac escort advisory and CBBT advisory.** The
      20 to 35 mph advice levels (slow to 20 or 45 mph) are speed advice the
      drive does not yet enforce.
- [x] **Mackinac Bridge escorts.** Placarded loads and rigs over 40 tons
      gross wait 20 minutes on duty for a bridge escort in any weather.
- [x] **Hazard classes on placarded loads.** Each placarded load is a real
      49 CFR 172.101 material with its class; class-rule crossings (Hampton
      Roads, CBBT, Pennsylvania Turnpike, Bay Bridge) refuse
      only the classes they ban, on the board, at departure and on the road.
- [x] **Golden Gate explosive-load hours.** Explosives (not 1.4 consumer
      fireworks, per Vehicle Code 31600(c)) wait out weekday rush hours on
      duty, then wait 20 minutes for the inspection and escort.
- [ ] **Mackinac oversize escorts.** Wait for oversize loads.
- [ ] **Hazard class follow-ups.** Poison inhalation hazard is not told apart
      from other Class 6.1 (no game load is 6.1), and Golden Gate hours ignore
      state holidays.
- [x] **Chesapeake Bay Bridge (US 50) toll.** Charged eastbound at the
      published 24 dollars E-ZPass, 36 video toll.
- [x] **Published toll rates.** 74 of 79 toll events read from
      the authorities' five-axle schedules, with plate rates and one-way
      collection (see docs/road-crossings.md).
- [ ] **Last estimated tolls.** 5 events still estimated: Aurora to
      Rockford, Syracuse to Utica, the Mass Pike stretches into Boston (New
      York to Boston, and the Worcester to Boston detour), and the
      Delaware River bridge on New York to Philadelphia.
- [x] **George Washington, Bay and Golden Gate bridge tolls.** Charged one
      way, into New York or San Francisco, on every leg that crosses them;
      the New Jersey Turnpike on New York to Philadelphia is priced.
- [x] **Missing toll facilities, first pass.** 14 tolls added on legs that
      drove a priced toll road for free (see docs/road-crossings.md).
- [ ] **Missing toll facilities, still unpriced.** The Tri-State and Edens
      Spur on Milwaukee to Chicago, the
      Chicago to Indianapolis toll stretch, the Muskogee Turnpike, and the
      partial Cimarron runs on Stillwater and Enid to Tulsa. Then sweep every
      leg with tools/toll_evidence.py.
- [ ] **Split the Mario Cuomo Bridge out of the Thruway fares.** It is
      collected southbound only; the New York City fares charge it both ways.
- [ ] **tools/toll_price.py --write is lossy.** It writes `plate_amount`, not
      `amount_plate`, and drops directions and second tolls on a leg; fix it
      before using it.
- [ ] **Hazard classes on freight.** The catalog does not name hazard
      classes, so a placarded packaged load is refused wherever any class is
      banned. Naming classes would let some loads through.
- [x] **Loveland Pass for placarded loads.** A Silverthorne to Denver leg
      over US 6 carries the Eisenhower tunnel's required detour.
- [ ] **Loveland Pass closures.** The pass is treated as always open to
      placarded loads; CDOT closes it in storms.
- [ ] **I-90 Lake Washington flammable-cargo rule.** Left out: the only
      source is a WSDOT closure notice. Model it if WSDOT publishes a
      standing rule.
- [ ] **Curve classes on the detour legs.** Their curves mark interchange
      ramps only near each end, by position. The OSM curve-class reading the
      rest of the map has needs `curve_osm.jsonl`, whose builder is not in
      the repo.
- [x] **Board estimates on detoured loads.** The board's hours, sleeps,
      deadline fit and co-driver offer now plan a placarded load on its
      legal road and a twin-trailer load on its lane, the road dispatch
      sends (2026-12-11): 161 of 19,800 board loads read new hours. The
      first board still opens in under 0.25 seconds.
- [ ] **Remaining corridor data work.** Refine the auto-profile
      Blaine–Surrey geometry for trucks; verify remaining Parks and Mat-Su
      fuel lots and any truck-parking capacity. Exact Deadhorse
      Carlile and Soldotna receive-only retail pins remain unsupported
      (Valdez diesel is read from OpenStreetMap since 2026-12-09: Tesoro and
      the Marathon at Cap'n Joe's carry fuel:diesel=yes, the Marathon also
      large_vehicles=yes; the Parks Highway's Sunshine Speedway lot at the
      Talkeetna junction is tagged Large Vehicle Parking, and the Willow
      Tesoro large_vehicles=yes); Colville's Deadhorse fuel station has no verified truck
      parking or tractor-trailer access record; Fort St. John–Fort Nelson
      still has placeholder
      speed profiles; Yukon River Camp truck-parking capacity is unverified,
      and the Dalton gravel surface is not modeled.
- [x] (Found along the way) Older maxspeed bakes predate 0.25-mi way
      densification and can carry a neighboring limit across long,
      sparsely-noded ways; a re-sweep is needed. Legs without a geometry
      archive currently bake speeds against straight chords between stored
      route points; the Alcan legs now use bake-time Valhalla truck geometry
      through those points, and other archive-less legs need the same re-sweep.
      Done 2026-12-11: every leg now has an archived road, and a whole-map
      re-read with the fixed sampler (PR 1015, then Newfoundland and two US
      legs) leaves no leg with an old read. Thirteen legs keep hand-set
      limits on purpose (the Dalton Highway, Bellingham and Blaine,
      Duluth and Thunder Bay, Whittier's tunnel and four estimates in
      Kentucky and Mississippi).
- [x] (Found along the way) Blaine northbound CBSA Pacific Highway booth data
      is missing. Landed: the Pacific Highway Port of Entry in Surrey stops
      northbound trucks, with CBSA's 24-hour commercial hours read from the
      2024 archived directory page and the FAST lane page. The live CBSA
      directory has moved to a script-only site, so recheck the hours there
      when it can be read. Booth hours are data only; no port closes in game.
- [x] (Found along the way) The 33 Phase B3 freight and fuel endpoints
      (Valdez, Kenai, Seward, Homer, Soldotna, Delta Junction, Coldfoot,
      Deadhorse) had no `facility_approaches.json` rows. Routed 2026-12-09
      from the 2026-11-30 Alaska cut: the refinery at Nikiski, Seward's Silver
      Bay plant and railroad yard, and Valdez's Silver Bay plant have street
      chains. The rest sit on a hand-placed pin with no mapped object, or a
      fuel stop outside the routed kinds, and keep the representative
      approach.
- [x] (Found along the way) The Dalton's 12% grade cap cited the BLM guide's
      "10% to 12%" steep grades in place of a surveyed profile. Replaced
      2026-12-09 by a measurement: USGS's 5 m IfSAR model (the Alaska
      Mid-Accuracy DEM) reads Atigun's steepest quarter mile at 10.9
      percent (half mile 10.5) and the mile 150 pitch north of Coldfoot at
      12.5 percent over a quarter mile (7.7 over a half). The grades now come
      from the 3DEP 1/3 arc-second layer, which agrees with the IfSAR to a
      tenth of a point at both; the load screen's 12 percent ceiling for a
      state road in mountain terrain still holds the mile 150 pitch to 12.
- [x] (Found along the way) The load screen's 12 percent ceiling clamped the
      Dalton's measured 12.5 percent quarter mile at mile 150 north of
      Coldfoot. Read on the road itself (2026-12-11, brief 4), the pitch is
      11.4 percent, under the ceiling, so nothing is clamped there now.
- [x] (Found along the way) Kenai's seafood plant carries its operating name,
      Inlet Fish Producers. North Pacific Seafoods has been owned by the
      Canadian Fishing Company since June 2021 (SeafoodNews, 2021-06-09). The
      2026-12-09 Alaska re-sweep kept the Seward and Valdez endpoints on the
      same mapped buildings, which OpenStreetMap still names Icicle and Peter
      Pan; the player hears only the site's own name, Silver Bay Seafoods.
- [x] (Found along the way) Yukon km/h speeds are rounded to the nearest 5 mph
      when baked. Fixed 2026-11-22: postings keep their km/h and convert
      exactly (100 reads 62, 90 reads 56); see the Canada tools pilot.
- [ ] (Found along the way) Border processing times and the secondary-referral
      chance are gameplay assumptions.
- [ ] (Found along the way) Passport and FAST documents are not modeled.
- [ ] (Found along the way) Border-penalty escalation uses lifetime counts,
      not AMPS's 12-month retention period. Records should drop out of the
      escalation count twelve months after the offence. The penalty itself is
      charged to the carrier (a company driver's carrier pays, an
      owner-operator pays himself); the driver keeps the reputation hit.
- [ ] (Found along the way) Alaska on-road diesel has no official source:
      DCCED's survey covers gasoline and heating fuel only and excludes
      Anchorage/Mat-Su, so Alaska keeps the Pacific Northwest price.
- [x] (Found along the way) The Vancouver diesel figure applies across BC and
      probably includes Metro Vancouver's regional fuel taxes; northern BC
      may therefore be priced high. Landed: the BC price is derived from
      Vancouver's April to December 2025 average with Metro Vancouver's
      extra 12.50 cents a litre of motor fuel tax taken out (the reviewed
      162.0; the arithmetic gives 161.6), and the Yukon reads Whitehorse's
      April to December 2025 average, 162.9. Both start after the consumer
      carbon tax ended on April 1, 2025.
- [ ] (Found along the way) Canadian diesel uses fixed April to December 2025
      Statistics Canada averages. Offline prices do not follow the monthly
      series (2026 prices have since risen sharply); live mode moves them
      only with the US national price. Northern BC has no StatCan series of
      its own.
- [ ] (Found along the way) Every career year replays the 2026 spring-breakup
      dates rather than shifting the notices to new annual dates.
- [ ] (Found along the way) Anchorage/Mat-Su/Kenai area-wide 75%/50% limits
      on unlisted local roads are not modeled; there are no local streets in
      the game.
- [ ] (Found along the way) Doubles use a conservative percentage of legal
      gross weight because the axle model does not split their axle groups.
- [ ] (Found along the way) Seasonal limits apply to the strictest restriction
      on each mapped leg, not to milepost segments within a leg.
- [ ] (Found along the way) The Kenai Spur MP 0–5 end date is ambiguous in the
      June 8 notice; the game keeps the restriction through June 15.
- [ ] (Found along the way) The Palmer–Wasilla route retraces the Palmer–Wasilla
      Highway, which would put it under the unmodeled Mat-Su area-wide limit.
- [x] (Release gate) The customs booth's half-mile reminder held no real-time
      clock, so at relaxed pacing the half mile went by in about three real
      seconds and a truck braking on "Stop at the booth" from highway speed
      ran the booth and drew the penalty (R2 review drive, 2026-11-22). The
      reminder now pins the clock to real time until the booth above the
      bypass speed, the same law as the open scale's reminder.
- [x] (Found along the way) The Whittier tunnel's seasonal hours read the
      career's own day count rather than the date the player hears, so a
      career whose calendar showed July got the winter 7:00 AM opening. The
      gate now reads the spoken date.
- [x] (Found along the way) The agent server can stage a drive before a
      customs booth (`start_at` feature `border`) and a calendar date
      (`scenario` field `date`), so spring weight limits and the tunnel's
      seasons can be driven.
- [x] (Found along the way) Yukon keeps UTC-7 all year and Dawson Creek,
      Fort St. John and Fort Nelson keep Mountain Standard Time all year,
      but the game speaks Pacific Time for the whole Alcan in Canada (Beaver
      Creek read "6:18 AM Pacific Time"). Stale, checked 2026-12-11: the
      Yukon and the Peace River towns were already on Mountain Time, and
      so are Golden, Cranbrook and Creston. Fort St. John to Fort Nelson has
      no clock change, and Whitehorse to Tok changes once, to Alaska Time,
      at the border. A test now pins each town and both drives.
- [x] (Found along the way) British Columbia moved to permanent UTC-7 on
      March 8, 2026, and did not set clocks back on November 1, but the
      game kept the province at UTC-8. The Alcan changed clocks twice in
      British Columbia west of Fort Nelson and again past Watson Lake.
      Done 2026-12-11 (director ruling): every British Columbia place is
      on UTC-7. The Peace country, the Northern Rockies (Toad River, Muncho
      Lake, Liard River), Golden, Cranbrook and Creston say Mountain Time,
      and the rest of the province says Pacific Time. The clock moves
      ahead one hour from Washington and Idaho and no longer changes at the
      Yukon or Alberta line. Where only the name changes, nothing is said;
      where only the hour changes, as at Blaine, the line says "The clock
      moves ahead one hour."
      BC Ferries sailings keep their published local times.
- [x] (Found along the way) The clock and units lines after a crossing
      waited at chatter's priority, so a voice still reading a long welcome
      line dropped them after three seconds (Blaine and the Alcan, playtest
      2026-12-11). Done 2026-12-11: every line at a crossing is Important,
      so each waits out the welcome line in order and none cuts it.
- [ ] (Found along the way) No spring weight-limit window covers the Dalton
      Highway (the 2026 notices transcribed name none), so a Deadhorse load
      meets a limit only on the Richardson or Parks approach.
- [x] (Found along the way) The Alcan legs in Canada carry no truck stops.
      Stale, checked 2026-12-09: since the 2026-11-22 stops pass every Alcan
      leg in Canada carries fuel (Fort St. John to Fort Nelson 5 stops,
      Fort Nelson to Watson Lake 4, Watson Lake to Whitehorse 8, Whitehorse
      to Haines Junction and on to Tok 7), so the Canadian pump is met on
      a drive.
- [x] (Found along the way) At a state, province or country line the hours
      rules line cut the crossing call mid-sentence (the north-of-60 line at
      the Yukon line, R2 drive, 2026-11-22). The order at a line is now a
      rule: the crossing call finishes, then the units line, then a shorter
      hours line.
- [x] (Found along the way) A crossing call could be lost: a long ice
      hazard held the road's chatter queue past its 12-second age limit and
      "Crossing into Yukon" was never said (Canada corridor drives,
      2026-11-22). A state or province line and the lines after it carry
      rule changes, so they now wait for the road to go quiet however long
      it takes, and play once each, in order. The agent server can stage a
      drive before a line (`start_at` feature `state-line`).
- [x] All assists stops at the customs booth (owner ruling, 2026-11-28).
      The truck rolled through and drew the RCMP or CBP stop and its fine.
      Now the setting that brakes for an open scale, full lane keeping with
      facility stopping assistance, brakes to a stop at the booth
      (`DrivingState::update_booth_stop_assist`) the way route-transition
      assistance stops at a red light: it engages at 0.6 m/s2, eases off
      under 0.35, closes up at a crawl if it stopped short, holds the real
      clock to the stop (`Trip::booth_stop_active`), and opens the clearance
      within 60 feet of the booth. No new line. The red-light assist itself
      is on at every preset, so following it would have stopped Balanced and
      Realistic too; the scale's rule keeps the stop the driver's there. The
      co-driver is left out (a clearance needs the player). Regression:
      `states_driving_border_assist`.
- [x] (Found along the way) Customs booth warnings (2026-12-27).
      A busy voice keeps the stop instruction in both directions. Resuming
      near the booth restores the warning and the time to brake. An
      unfinished inspection reopens with the officer. U reports the
      remaining distance. `BoothApproach` tracks each port separately,
      from the first call through clearance. The agent's `status` reports
      `booth_approach`. Stage a border with `start_at` and `lead_mi` for
      the notice or reminder. Regression coverage in `states_driving_border`.

Automated evidence: the four `test_alcan_phase_a_*` cases (including the
Tok–Delta Junction–Fairbanks split), `test_alcan_phase_b1_tok_cutoff_glenn_to_anchorage`,
`test_alcan_phase_b2_parks_to_anchorage`, the B3 tests
`test_alcan_border_identity_and_posted_speed_profiles`,
`test_alaska_b3_city_labels_and_metadata`,
`test_alaska_kenai_peninsula_routes_use_paid_miles_both_ways`,
`test_alaska_valdez_routes_use_paid_miles_both_ways`,
`test_alaska_dalton_routes_reach_deadhorse_both_ways`,
`test_alaska_freight_endpoints_have_source_backed_roles`,
`test_alaska_carrier_lanes_reach_new_freight_markets`,
`test_alaska_pass_through_fuel_towns_have_no_board_offers`,
`test_alaska_stand_in_markets_preserve_authored_facilities`,
`test_alcan_public_lots_use_travel_center_or_truck_parking`, and
`test_fairbanks_has_curated_freight_job_endpoints` in
[`data_world.rs`](crates/ff-core/tests/it/data_world.rs), plus the generated-job
endpoint test in [`models/jobs/tests.rs`](crates/ff-core/src/models/jobs/tests.rs).
HOS evidence: `jurisdiction_rules_map_and_round_trip_keys`,
`alaska_has_fifteen_driving_hours_and_no_break_limit`,
`canada_south_limits_and_eight_hour_rest_reset`,
`canada_shift_limit_warns_with_jurisdiction_wording`,
`canada_north_driving_duty_and_elapsed_limits`,
`jurisdiction_summaries_name_the_active_rules_and_limits`,
`cycle_window_varies_without_changing_the_eight_day_ledger`,
`canadian_cycle_requires_thirty_six_hours_while_us_uses_thirty_four`,
`set_rules_rearms_all_jurisdiction_warnings`,
`alaska_split_credit_recalculates_on_duty_since_first_rest`, and
`hos_save_keeps_the_us_key_set_and_round_trips_canadian_fields` in
[`sim/hos/tests.rs`](crates/ff-core/src/sim/hos/tests.rs), plus
`hos_jurisdiction_switches_at_alcan_checkpoint_and_announces_once` and
`hos_jurisdiction_switches_silently_when_not_enforced` in
[`states_driving_hos.rs`](crates/freight-fate/tests/it/states_driving_hos.rs).
The corridor data cases pass in the audited Windows run. HOS coverage records
the rule boundaries, persistence, split credit and in-drive transitions.
Remaining data limitations are recorded in the [Phase A plan](docs/alcan-corridor-scaffold-plan.md)
and the [Phase B plan](docs/alcan-phase-b-anchorage-plan.md).

### Twin parcel / STAA doubles (Track A)

STAA twin 28-foot pups (`parcel_doubles`) on the National Network, and
LCV turnpike doubles on permitted toll roads. The route gates, timing,
handling, and gross-weight enforcement below are implemented; the listed
geographic approximations and realism debts remain open. Tests pass in
[`models/doubles.rs`](crates/ff-core/src/models/doubles.rs),
[`sim/vehicle/doubles.rs`](crates/ff-core/src/sim/vehicle/doubles.rs), and
[`twin_parcel_doubles.rs`](crates/freight-fate/tests/it/twin_parcel_doubles.rs),
including the uncapped-route legacy-save case, reverse refusal, pickup and
delivery time, sway, and spoken whip warnings. Older PR prose saying the
turnpike gross caps are only recorded is superseded by this implementation.

- [x] **FIX 1: National Network route gate (landed).** `parcel_doubles` is
      offered and routed only on legs the game treats as National Network or
      reasonable access. Approximation: Interstate designation
      (`data::grades::road_class`) plus same-city locals and first/last
      facility approaches or terminal stubs ≤ 1.0 mi (23 CFR 658.19 floor).
      Mid-route connectors never count. Spoken refusal when no twin-legal
      lane remains; a dropped off-network option is announced as a reroute.
- [x] **Lower-48 corridor policy (landed).** Twin loads are refused on
      ALCAN, Canada, and Alaska lanes (origin, destination, or any leg
      outside the lower-48 US), with a distinct spoken line.
- [x] **FIX 2: LCV turnpike trailer (landed).** `turnpike_doubles` uses its
      own `turnpike_double` program: two **48-foot** vans (spoken
      "48-foot turnpike doubles"), about **102 ft** cargo-carrying length
      and **117 ft** overall, separate from STAA `double_van` pups.
      Requires the doubles endorsement and the LCV certificate. Never
      offered as hazmat. Offered and routed only on an explicit allowlist
      of classic turnpike city-pair legs (NY Thruway I-90 Buffalo–Albany
      and Berkshire/MA links, Mass Pike I-90, Ohio Turnpike west of the
      Elyria split, Indiana Toll Road, Kansas Turnpike
      Wichita–Emporia–Topeka) plus short staging stubs. Buffalo–Erie and
      NYC endpoints are refused. Spoken refusal: "Dispatch only clears
      long doubles on the turnpike."
- [x] **FIX 3: Dual hook time (landed).** A set of doubles adds a second
      hook-up (15 min) and a walk-around of both trailers and the converter
      dolly (10 min) at the shipper: 25 extra on-duty minutes, spoken at
      check-in and loading and shown on the pickup screen. The walk-around at
      a stop takes 25 minutes with doubles hooked. Both minute figures are
      ASSUMED (`models::doubles`); no public time study was found.
      Breaking the set at delivery adds 15 minutes on duty, spoken and
      shown at the receiver.
- [x] **FIX 4: Pup handling (landed).** The rear trailer's lateral
      acceleration is the tractor's quick-steer acceleration times the
      rearward amplification (STAA pups 1.7, READ from FHWA 2000 CTSW Vol III
      Ch VIII; turnpike doubles about 1.36, DERIVED from Figure VIII-11).
      Above 40 mph a whip past the roll-warning share of the loaded
      threshold shifts the rear trailer's freight and speaks a warning. Gusts
      sway the rear trailer (amplified, harder on a light set); the tractor's
      own drift is unchanged. Reverse is refused with doubles hooked.
- [x] **FIX 5: Twin tare and GVW (landed).** Gross weight counts both
      trailers and the converter dolly: pups 2 × 6,185 lb + a 2,740 lb dolly
      (DERIVED from FHWA 2014 CTSW Table 4 and the Silver Eagle VAST-20 spec
      sheet); turnpike doubles the stock trailer plus 16,200 lb (DERIVED from
      FHWA 2000 CTSW Table V-3). Legal gross is 80,000 lb for pups and the
      lowest recorded turnpike cap along the route for turnpike doubles
      (`data::lcv_turnpikes::LCV_TURNPIKE_GVW_CAP_LB`); a turnpike-doubles
      route through a state with no cap is refused, never held to 80,000 lb.
      A trip already under way on one from an older save is grandfathered:
      the lowest recorded cap among its capped states, or 80,000 lb.
      The job board clamp, live overweight check, board weight line and CAT
      Scale ticket use it.
- [x] **Realism review of FIX 3–5 (landed).** Kept: 15 / 10 minute pickup
      times, the 6,185 lb pup tare (light against real 28s at about 6,500
      to 7,500 lb, but inside tolerance), the unsplit 16,200 lb turnpike
      set, the 1.36 amplification reading and the minimum-cap rule. Fixed:
      breaking the set at delivery takes 15 minutes on duty; amplification
      applies to the rear trailer's sway and whip only, never the tractor's
      drift; the whip threshold is floored at the loaded pup's and a light
      set sways harder in a gust; the doubles scale ticket drops its axle
      sentence; turnpike doubles on a route through a state with no
      recorded cap are refused, never held to 80,000 lb.
- [x] **Second realism rulings on FIX 3–5 (landed).** A legacy
      turnpike-doubles trip on an uncapped lane finishes clean at the
      lowest recorded cap among its capped states, or 80,000 lb; new jobs
      stay refused. Gust sway uses a fixed reference mass per program
      (80,000 lb pups, 127,400 lb turnpike doubles), never the route cap,
      with the reference-over-actual ratio clamped to 1.0–2.0.
- [x] **Partial lane keeping eases the steer with doubles (landed).** A
      held lane change under partial lane keeping whipped loaded pups on
      the assist's snap back. Partial now holds the driver's share of the
      steer (keys, stick, tilt and its own helper, never a bend's) inside
      the steady part plus what the rear trailer can take less the gust's
      share (`TruckState::rear_trailer_steer_limit`,
      `LaneKeeping::rear_steer_limit`), from 35 mph. A held lane change
      at 60 crosses in 1.85 s instead of 1.75 s. Off still whips on a held
      lane change and an evasive swerve; full is unchanged. Turnpike
      doubles are eased too, a little: their limit (0.199 g) sits just
      under the driver's 0.2 g cap, and a left-then-right hold of 2 s each
      whipped them under partial before.
- [ ] **Honesty debt: deadhead to a doubles pickup.** The run to a
      doubles shipper pulls one empty trailer. It should be bobtail or an
      empty set of doubles.
- [ ] **Honesty debt: assumed doubles handling figures.** The 40 mph whip
      floor and the 3 s steady-state filter are assumed. The gust shove is
      the lane model's gust read as an acceleration, taken as the push on a
      combination at the program's fixed reference mass (80,000 lb pups,
      127,400 lb turnpike doubles) and scaled up for a lighter set, at
      most 2x (`models::doubles::LIGHT_SET_SWAY_MAX`). Neither the push
      nor the clamp is calibrated against a measurement.
      The rear trailer feels the driver's share of the tractor's steer
      (keys, stick and the lane-keeping helper, never a bend's tracking
      steer) rate-limited to 0.3 g/s
      (`sim::lane::REAR_WHIP_STEER_SLEW_G_PER_S`, ASSUMED), because a
      steering key is a switch that steps the tractor to its lateral cap in
      one frame; the slew is not calibrated either. Partial lane keeping's
      easing leaves the steer 0.9 of the whip threshold
      (`sim::vehicle::doubles::ASSIST_REAR_WHIP_SHARE`, ASSUMED) and starts
      5 mph below the whip floor (`ASSIST_EASE_LEAD_MPH`, ASSUMED); neither
      is calibrated.

### Mexico freight v1: Laredo border transfer yards

A US long-haul driver does not drive into Mexico; Mexico freight is a
border-yard business. v1 models that in Laredo only, and nothing south of
the bridge. The yards and every spoken line live in `data/border_yards.json`
(baked as a text section), so the slice is easy to cut.

- [x] **Two real US-side transfer yards join Laredo's freight**: On Time
      International (14602 Atlanta Dr) and SCI Cross Dock (11903 Auburn Rd),
      each with its published source and an OpenStreetMap house-level
      geocode. They add to Laredo's market facilities; nothing is replaced.
- [x] **Southbound loads to a yard name their Mexican consignee** on the
      load card ("for consignee Saltillo, Coahuila, delivered to SCI Cross
      Dock in Laredo ...") and say at delivery that a transfer carrier takes
      the trailer across. Monterrey and Saltillo are text only; no Mexican
      city is a map city, route or destination. The consignee is keyed on
      the load, so no save field was added.
- [x] **Northbound pickups at a yard wait 30 to 90 minutes on paperwork**,
      logged on duty, not driving, at check-in, and counted toward
      detention like any other facility hold. The range is an assumed
      gameplay value, not border data. When the World Trade Bridge is
      closed to trucks (CBP hours: weekdays 7 AM to midnight, Saturday and
      Sunday 8 AM to 4 PM), the line says so as story.
- [x] **No border toll is charged**; the transfer carrier crosses.
- [ ] *(Found along the way)* Wire the "no northbound trailer ready" line
      in the data to a real no-load-ready board state; the game has no
      load-not-ready mechanism yet, so the line is unused.
- [ ] *(Found along the way)* Facility endpoint and approach records for
      the two yard ids, so the final approach uses the yards' own pins
      instead of the synthetic fallback approach.

### Live cattle (four slices built, November 11)

Design: the Claude Doc "Live cattle cargo" and
`/mnt/project-files/livestock-cargo/livestock-cargo-design.md` in the
project. The rules live in `ff_core::sim::livestock` as five machines (load
phase, footing, the 28-hour limit, the hours exemption, heat), each one enum
with one `next(event)` and a transition table test.

- [x] **Slice 1: the class, the certificate, the trailer and the places.**
      Live cattle from level 5 on a livestock trailer; a free livestock
      handling certificate, sponsored at level 6. Sale barns, feed yards and
      beef plants stamped in 24 cattle towns (sources in
      `world_constants/cattle_markets.rs`), lanes sale barn to feed yard and
      feed yard to beef plant only. Footing from braking and cornering, with a
      bed per state behind the cab, a coaching line for the first scramble,
      and cargo words "riding well, bruised, injured, lost".
- [x] **Slice 2: the 28-hour limit, shrink and team booking.** The board
      books only runs that fit inside 28 hours with a 2-hour margin, books a
      team where one driver could not cover the counted hours, and caps the
      departure deadline at 28. Marks at 2 hours, 1 hour and 30 minutes; past
      the limit the load loses condition each hour. The receiver names the
      head count, hours aboard and shrink (Ohio State table).
- [x] **Slice 3: the hours exemption.** Inside 150 air miles of the shipper
      or the receiver the hours of service do not count (49 CFR 395.1(k)),
      and the 30-minute break never applies with cattle aboard. Said once at
      departure and once at each circle.
- [x] **Slice 4: heat, Load this evening, Check the cattle.** The cattle
      heat up while the truck stands above the THI danger line (about 94
      degrees at an assumed 50 percent humidity); the first hot stop says
      so. A hot afternoon at a cattle shipper offers Load this evening (to
      8 PM, off duty). Check the cattle at any stop gets an animal that is
      down back up.
- [ ] (Found along the way) **The cattle recordings.** `livestock/settled_loop`,
      `restless_loop`, `scramble_loop`, `down_loop` and `gate_hit` are not
      in the sound pack. Until they are, the two costly footing states fall
      back to one spoken line each. Generating them costs credits, so it
      waits on the owner.
- [ ] (Found along the way) **Exempt time at stops.** On-duty time at a fuel
      stop, scale or inspection inside the 150-mile circle still counts; only
      driving, standing in traffic and Check the cattle use the exemption.
- [ ] (Found along the way) **Facts not checked against a register:** the
      city-level feed yard picks, the footing thresholds (0.15 g firm,
      0.28 g scramble, assumed), the $135 washout, the trailer prices, and
      the 5-minute check. Each is labelled assumed where it is set.
- [x] (Found along the way) **orinks.net's profile invariants** need a
      regen when 2.0 reaches the site, so a public profile names the
      livestock handling certificate and prices the livestock trailer. The
      site does not refuse a save that holds either; it only leaves them
      unnamed. Done: the site's 2.0 export has the certificate and the
      livestock trailer, and live profiles name the certificate
      (checked 2026-12-11).

<a id="reefer-apu-and-fuel-island-hotel-power-20-candidates"></a>

### Reefer, APU, and fuel-island hotel power (v1 built)

The coarse cargo-temperature and hotel-power slice is implemented, with
passing model tests in [`hotel.rs`](crates/ff-core/src/sim/vehicle/hotel.rs)
and fueling/menu tests in
[`states_driving_menus_rest.rs`](crates/freight-fate/tests/it/states_driving_menus_rest.rs)
and [`states_city_shops.rs`](crates/freight-fate/tests/it/states_city_shops.rs).
Coverage includes cold-load startup, fuel starvation, temperature drift,
spoilage, old-save defaults, and fueling with the tractor off while reefer
and APU stay on. Optional deferrals stay unchecked and are not blockers for
the ALCAN corridor.

- [x] **Reefer TRU on/off diesel burn** with a coarse cargo-temperature /
      spoil model (not multi-temp zones). Alt+R. Burns from the tractor tank.
- [x] **APU on/off** as low hotel burn versus idling the tractor. Alt+U.
- [x] **Fuel island: tractor-off required** while reefer TRU / APU may stay on
      ("Shut the engine off before you fuel.").

Honesty debts for this v1 slice (do not paper over):
1. Cargo temperature is coarse (setpoint band + drift), not a thermal model.
2. The TRU draws diesel from the tractor tank — a v1 simplification; many
   real TRUs have their own tank.
3. APU-at-pump is soft: reefer and APU are allowed while fueling, and no
   separate rule model enforces or scores that choice beyond the tractor-off
   fuel gate.
4. One chilled setpoint (2 C) for all reefer freight in v1. Real frozen-food
   facilities keep their names; their loads are spoken as chilled cargo until
   a frozen setpoint exists. Multi-temp stays deferred.

### Trucks that drive differently

- [ ] Trucks that drive differently (player report, 2026-10-14): models
      already differ in torque, weight, drag, tank and thirst, but every one
      shares the same gearbox, RPM band, governed speed and engine recording,
      so they feel alike. Give each its own gearing, power curve, top
      speed and engine sound. This is 2.2 (owner, 2026-12-09).

### Achievements for 2.0 (waves 1 and 2 built)

- [x] Seventeen badges (catalog 184 to 201): Alaska, Anchorage,
      Deadhorse, the Whittier tunnel, the whole Alaska Highway, Fairbanks in
      spring, the Dalton in winter, spring weight limits, first customs, a
      34-hour restart and one at the home terminal, a week for one carrier,
      rehired after a let-go, the move up from the training fleet, two
      cattle badges and the Laredo transfer yard. Rules and tests:
      `ff_core::achievements::career_two`. Awarded from now on, except
      Get Back, which reads the record at the next terminal visit.
- [ ] (Found along the way) Waiting out a CDL suspension at the terminal
      logs one 10-hour sleep on the hours clock however long the wait, so a
      multi-day wait does not restart the cycle.
- [x] Wave 2, Canada: nine achievements (catalog 201 to 210): Canada,
      Alberta, Saskatoon, Sudbury on a Saturday evening, a load out of Nova
      Scotia, Quebec in winter, Highway 17 along Lake Superior in November
      (hidden), British Columbia and Atlantic Canada, and every province.
      Every province is read off the map, so a new corridor adds to it.
      Awarded from now on.

### November 22 freight review: doubles, Laredo, cattle, reefer, hazmat

Read the 2.0-only freight code and drove each kind on the agent server
with Facility streets off (transcripts in the project's
`career-2.0-alpha` folder).

- [x] The delivery screen dropped the receiver's lines: the cattle count
      ("2 could not walk off ...") and the cargo claim line were composed
      but never reached the rows the player reads, because the screen reads
      its own itemized list. Both rows now follow the Load row. The same
      gap exists on dev (1.9.x) and needs the same fix there. (Found along
      the way)
- [x] A reefer box on the road ran its temperature and spoilage on real
      seconds while the game clock ran at the pace, so a box with the unit
      off warmed ten times slower driving than parked. Both clocks are now
      game seconds. (Found along the way)
- [x] A sleep's forecast now says when the cattle would pass the 28-hour
      limit before the driver wakes. (Found along the way)
- [x] With cattle aboard the hours readouts named a 30-minute break that
      never comes due; Alt S now says no break is required with cattle
      aboard, and the break drops out of the other readouts. (Found along
      the way)
- [x] A refused reverse with doubles played the gear-shift sound first;
      the doubles hook-up and break-the-set times were each spoken twice in
      a row. (Found along the way)
- [x] The other lines the delivery summary carried (a preventable-damage
      deductible, a balance a load could not cover, on-the-spot speeding
      tickets and engine brake citations) now sit on the delivery screen
      beside the charges they explain. (Found along the way)
- [x] *(Found along the way)* Past the 28-hour limit the game only says
      "The cattle have been aboard 28 hours." and keeps costing condition;
      there is no way to unload, feed and water. A feed-and-water stop is
      not planned (owner, 2026-12-09). Instead the board books a cattle run
      only when it still arrives inside the limit after one full 10-hour
      rest (49 CFR 395.3(a)(1)) with the 2-hour margin: at most 15 hours
      of driving, about 825 road miles at the planning speed. The longest
      load on the board is now 824 miles (Billings to Grand Island; 1,136
      before), and none is booked for a team (29 of 2,124 in the probe
      before). Every cattle town still gets loads. Driven at default pacing
      with one 10-hour rest and a fuel stop, that load delivered on time at
      25 hours aboard. The limit, its warnings and the condition cost stay
      for a driver who parks for a day.
- [x] *(Found along the way)* The Scottsbluff feed yard never ships
      cattle: fed cattle go only to a beef plant inside its 150-air-mile
      circle, and none is that close. It still receives calves. Decided
      2026-12-11: the feed yard stays a receiver only; no beef plant is
      added.
- [x] *(Found along the way)* Cattle offers in the 40-seed level 30 probe
      fell from 2,124 to 1,803 when every board pick began stepping past a
      town with no receiver (PR 1014). The drop is spread over the cattle
      towns (San Angelo 47 to 31, North Platte 123 to 86), and no town lost
      its loads. The cause was not looked into (found 2026-12-10).
      Working as built (2026-12-11): a cattle pick always finds its
      destination, so when other picks were dropped and drawn again,
      cattle won a larger share of the board than of the draws. Now that
      those picks step past, the board takes 1.26 draws a load instead of
      1.74, and cattle are 17.1 percent of posted loads against 14.3
      percent of draws (20.2 and 12.4 before).
- [x] The Load row of the status readout says the cattle's state in the
      words their events use ("Load: 19 tons of live cattle, gross 33
      tons. Cattle restless, 12 percent"), and the cattle row after it
      carries the head count and the limit. (Found along the way)
- [x] *(Found along the way)* The cattle condition line spoken on the road
      when the load takes damage still uses the boxed-freight sentence
      ("The load has shifted hard ..."); cattle need their own wording.
      It now reads "The cattle are bruised, 12 percent. The receiver will
      note the bruising and hold back part of the pay.", with the claim
      and refusal in the receiver's words (2026-11-28).
- [x] "They can ride 28 hours." is off the cattle board row; the load's
      details say it once, after the head count. (Found along the way)
- [x] A class banned outright at a tunnel or bridge is refused in its own
      words ("This load is poison gas, which may not use the Pennsylvania
      Turnpike tunnels."); bulk and tank loads still hear the whole rule.
      (Found along the way)
- [x] The doubles lines no longer name the National Network: "Dispatch
      dropped a lane with a road closed to doubles." and "... Every way
      there has a road closed to doubles." (Found along the way)
- [x] Posted miles, paid miles and the road driven agree. A twin-trailer
      board load posted the open road (23 of 6,350 board loads, two seeds
      at every city, more than 5 percent short of the lane dispatch
      sends; after the change only the Globe parcel load below), so the board
      now posts the doubles lane. When
      construction or weather sends a company driver a longer road
      (Dodge City to Liberal: 83 posted, 120 driven), pay, wages and the
      miles credited follow the road and the deadline gains the extra
      driving time; a shorter road keeps the posted pay. (Found along
      the way)
- [x] *(Found along the way)* US-54 from Dodge City to Liberal plans at
      3.2 hours for 83 miles, about 26 mph, slower than the 120-mile
      US-50 and US-83 way; check the leg's speed data. Fixed by the
      first-posting rule (2026-12-10): Dodge City's 30 at mile 82.7 no
      longer covers the open road, which plays the unposted 65
      (`test_a_far_town_posting_does_not_cap_the_open_road_before_it`).
      OpenStreetMap tags no limit on US-54 there.
- [x] *(Found along the way)* One parcel load (Globe to Silverthorne)
      posts 854 miles where dispatch's first option is 751; the board's
      route and dispatch's first option disagree for it. Map work since
      gave that pair one road, 722 miles both ways. A sweep of 19,800
      board loads (2 seeds at every city, level 30) found 3 more over 2
      percent apart, all by the warned US-550 passes: the route menu
      ranked options by miles, so the pass came first and a company driver
      was sent over it. The menu now ranks them as the route search does,
      and the sweep finds none apart; no posted miles or pay changed
      (2026-12-11).
- [x] The agent server's `scenario` takes `board_load_to`, a city or a
      facility by name ("SCI Cross Dock"), and the next board adds a load
      delivered there: the southbound Laredo yard load can be driven.
      (Found along the way) A rear-trailer whip under partial lane keeping
      could be staged with `start_at` (`cargo_type: parcel_doubles`) before
      the easing landed; it no longer happens.
- [x] Live cattle are never dropped or picked up in a yard: drop and hook
      is not offered for a cattle load at either end. (Found along the
      way)

### The first 2.0 nightly

Plumbing before the merge, none of it gameplay (agreed 2026-10-26; the
one-channel rule is in [October 26](#october-26-the-road-to-the-20-nightlies-found-along-the-way)).

- [x] Cross-border legs in the Rust `index-world` (filed under the
      country they start in), and dev synced into `feat/career-2.0` through
      a PR against the branch; Rust and changelog CI now run on it. The
      sync deleted the Python tools; every bake after it is an `ff-tools`
      command.
- [ ] Workspace version 2.0.0 in the merge commit; the nightly keeps its
      `1.9-tester-*` name and the release notes carry a 2.0 preview
      heading. The downloads page groups by the prerelease flag and needs
      no new row, only the alpha label.
- [x] Saves: a signed 1.9 career copies forward on the first 2.0 start,
      keeping its progress and leaving the original untouched. Deleting the
      2.0 copy does not bring it back on the next start.
      Restored 1.9 cloud backups are stamped 2.0 before they are written.
      Imported copies keep the original last-played order for Continue.
      Recoverable sealed set-aside careers copy forward without changing the 1.9 files; normal saves take precedence.
      The 1.9.7 local and cloud newer-career refusal is done (new fields:
      parked facility, home terminal, home city, turnpike notice; 20
      carrier labels). Testers move from 1.9.6 to 2.0 on the channel.
- [x] (Found along the way) 2.0 cloud slots use a release-specific career
      suffix, such as `Road Star (Career 2)`, which 1.9 names cannot produce.
      Same-name 1.9 backups keep their own revisions and conflicts;
      both slots remain available for explicit restore into the local career.
- [x] The orinks.net profile export accepts the new fields and labels: live
      on production, and live 2.0 backups read on public profiles
      (checked 2026-12-11; see the blocker above).
- [x] Curate the branch's ~110 unreleased changelog lines; the manual's
      hours-of-service and home-terminal pages. (`l10n-extract` ran with
      the sync.) Done 2026-12-11: new manual sections "Hours of service",
      "Fatigue" and "Home terminal and time off", and the stale 1.9 and early
      2.0 text brought up to the branch.
- [ ] Gates before the first tag: the full test pair and the battery green
      on the merged dev, the whole-map sweep once, agent-server drives of a
      carrier-terminal career start, one Alcan leg and one street arrival
      with Facility streets on, and the owner's listening pass on the new
      spoken surfaces.

### Map audit: seven layers, one planet cut, Rust tools

The US layers date from June 2026 OpenStreetMap extracts; the Alcan,
Alaska, BC and Yukon legs on the branch are scaffolds (route points every
30 miles, one grade segment per leg, a few speed postings, no exits,
curves, lanes, counts or landmarks). The Python bakes that made the US
layers are gone from dev, so each layer is a port into `ff-tools` first,
the way PR #515's `osm-speed-limits` was, run over one planet cut
(osm-pds on AWS; Geofabrik resets cloud connections). Provenance rules
in `CLAUDE.md` apply to every layer: read, derived or assumed, said
loudly when mostly assumed.

- [ ] Route geometry: re-route every leg without a geometry archive over
      the planet cut with truck costing, points every quarter mile; re-sweep
      the US legs baked against straight chords. The British Columbia and
      Yukon legs, Blaine to Surrey and Tok to Whitehorse are done
      (2026-11-21, Canada tools pilot below), and the Alaska legs since the
      rebuild of 2026-11-22 (checked 2026-12-09: all but Bear Valley to
      Whittier, the tunnel leg).
- [x] The Python Alcan speed bake, ported into `osm-speed-limits`: a leg
      with no geometry archive is read along the Valhalla truck route
      through its route points (`--valhalla`, cached outside the repo), a
      bare number is km/h in Canada, an Alaska stretch with no posted way
      takes the 55 mph default labelled assumed, and a limit that changes
      at a country border starts there, measured on the road.
- [x] Speed limits, second pass over the new geometry, Canada included;
      California's statutory 55 for trucks where OSM has no `maxspeed:hgv`;
      the seven states read from an old way cache. Done: the whole map was
      re-read from the 2026-11-30 planet (PR 1015, Newfoundland 2026-12-11),
      and the game caps a California truck at 55 on every road
      (`statutory_truck_caps`).
- [ ] (Found along the way) Two Python tools 2.0 had and dev never did
      went with the sync, unported: the map-pack builder
      (`build_map_pack.py`, the producer half of in-game map updates) and
      the parallel-alternate gap report (`analyze_route_gaps.py`). Both are
      in git at `61e4585b`; port one when its work comes up. The facility
      endpoint re-sweep's fallback rows for unmatched targets went too.
- [ ] (Found along the way) What the October Alcan speed re-read showed
      (2026-10-26): no route through Surrey to Blaine's route points agrees
      with the 16-mile leg in either direction, so both keep their coarse
      placeholder; Hart Highway north of Prince George has no posted way
      for about half its length (explicit gaps, the game's heuristic
      there; a provincial unposted default, researched and labelled
      assumed, would fill them); and the road disagrees with the leg's
      miles by over 3 percent on Fairbanks to Nenana (56 against 53),
      Glennallen to Palmer (140 against 145), Prince George to Surrey (492
      against 465) and the short Anchorage, Wasilla, Palmer and Kenai legs.
      The route re-sweep above should re-measure those miles.
      Re-measured 2026-11-21: Surrey to Blaine is 15 miles and Blaine to
      Surrey 14, each pinned on the Pacific Highway truck crossing; Prince
      George to Surrey is 466 and back 465. The BC unposted default was
      tried and dropped: Motor Vehicle Act s.146(1) gives 80 km/h outside a
      municipality and 50 inside, and the untagged Hart Highway is a posted
      road OSM is silent on, so its gaps stay gaps.
- [x] Exits, ramp lengths, terminals and controls, both directions' ramp
      ends: `cargo tools osm-exits`, run over the 2026-10-19 planet cut.
      Exits with a ramp end both ways went from 4,310 of 18,520 to 14,548
      of 19,109; signs come from the exit's own ramps. 225 old exits the
      read did not find again stay whole, and 195 ramp ends keep their old
      node, because a road stop or a street chain is keyed to them;
      re-baking the street chains (below) clears both.
      The Alaska legs on this branch have no exits yet; they come with the
      route geometry above. The BC and Yukon legs have theirs (41, on
      Highway 1), since a leg touching Canada is read whatever its label.
- [x] Curves: the archive builder, so detour and Alcan legs get real bends.
      The BC and Yukon legs have them (2026-11-21). The Alaska legs got
      theirs when every Alaska road was rebuilt (PR 750, 2026-11-22).
      Checked 2026-12-09: 4,385 bends on 51 of the 52 Alaska legs, and a
      drive from Seward toward Soldotna called a sharp right. Bear Valley
      to Whittier, 3 miles through the straight Anton Anderson tunnel, has
      none.
- [x] Grades: Canada and Alaska read from a real elevation model, labelled
      (2026-12-09, `cargo tools dem-profile`): Natural Resources Canada's
      MRDEM-30 terrain model in Canada, USGS 3DEP 1/3 arc-second in Alaska,
      every 0.1 mile on the leg's own road in OpenStreetMap (since
      2026-12-11; see the humps bullet below), with OpenStreetMap bridges and
      tunnels bridged by a straight line, and so is a lone reading more
      than 20 percent off both neighbours (three on the map). The lower 48
      keep their screened profile (the 3DEP screen of September 19). The
      load screen also holds a stretch to its agency's published steepest
      grade: BC Highway 5, Hope to Merritt, at 8.5 percent and Highway 1,
      Golden to the Alberta line, at 8.
- [x] (Found along the way) The elevation model read 127 short humps and
      pits on Canadian and Alaska legs: 100 ft or more up and back within
      0.6 mile. A pilot (2026-12-11, brief 4) checked 27 of them against
      NRCan 2 m lidar: 9 real, 14 artifacts, 3 unclear, and one tunnel the
      mask had missed. Every artifact came from the archived road line
      cutting across a bend 44 to 84 m off the road. Fixed 2026-12-11:
      `dem-profile` moves each point to the nearest point of the leg's own
      road in OpenStreetMap (a way with the leg's route number or highway
      name, in the leg's direction) and reads the height there. The snap
      limit is 86 m. Every point on the map was searched out to 500 m, and a
      snap that jumps to another road shows as a step to its neighbours'
      snaps more than 50 percent off the archived step. That share stays
      at 10 to 11 percent from 80 to 86 m, then doubles, and reaches chance
      past 90 m; the widest bend chord on the lidar check was 84 m.
      15.5 percent of points keep their archived place, and each grade
      record states its share. All 14 artifacts are gone (0 to 32 ft
      left), and the 9 real ones stay (98 to 116 ft). The tunnel, Hope to
      Cache Creek mile 38.2, is now bridged. Humps of 100 ft or more go from
      88 to 46 on the stored heights. Prince Rupert to Terrace mile 41.8 is
      left as read: the road runs at river level in a cut, and the 30 m
      cells blend the bluff top into it (no lidar there). Coquihalla's
      steepest mile reads 6.8 percent against a published 8.5: the 30 m
      model smooths the climb, and the published-maximum screen only caps.
      Pennask's moves from 8.1 to 6.7, against a published 6.5.
      3.9 percent of quarter miles change grade by more than a point.
      Newfoundland now has its bridges masked; the main OSM cut stopped at
      58.5 W. Bends dropped by the flat-ground screen go from 241 to 281
      (30 below the limit), none newly kept. 13 legs within 6 ft of a relief
      boundary change their terrain word. Proofs:
      `/mnt/project-files/roadmap-2-0-finish/brief-4/pr2/proofs.md`.
- [ ] (Found along the way) 50 Canadian and Alaska legs read over half their
      heights on the archived road, because no way with the leg's route
      number or name runs within 86 m. Two causes: the city streets at a
      leg's ends, and a highway label that leaves out a road the leg uses
      (Oshawa to Toronto says "Hwy 401" and runs the Don Valley Parkway).
      Fixing the labels lets the heights move onto the road. List:
      `/mnt/project-files/roadmap-2-0-finish/brief-4/pr2/legs-mostly-off-road.txt`.
- [ ] (Found along the way) The elevation mask knows a bridge or tunnel only
      from OpenStreetMap's tags. A span OSM does not tag, or a stretch where
      the model's ground is not the road, is pinned in
      `data/world_source/corrections/structures.jsonl`. Its first record is
      Highway 4, Nanaimo to Port Alberni mile 30.2: a 150 ft slot in the
      lidar along the road, with no structure in the BC inventory.
- [ ] (Found along the way) Legs added after 2026-12-09 come with Valhalla
      grades. The eight lower-48 legs added on 2026-12-09 and 10 (Bangor and
      Madawaska, Massena with Plattsburgh and Watertown, Ogdensburg and
      Watertown, both ways) were read 2026-12-11; they keep their HPMS
      terrain. After each new leg merges, run
      `cargo tools dem-profile --only "a:b;c:d" --pbf roads.osm.pbf --write`
      on it (and `cargo tools dem-terrain --profiles DIR --only ... --write`
      for a Canadian leg).
- [ ] (Found along the way) No grade a road agency publishes was found for
      a Quebec or Maritime road on the map, so the model is checked there
      only against Valhalla; the BC ministry's six pass profiles and the BLM
      Dalton guide are the published checks (report:
      `/mnt/project-files/map-roadmap/brief-7/report.md`).
- [ ] (Found along the way) Alaska keeps HPMS for its terrain class, but on
      24 Alaska legs the relief class reads otherwise (the Anchorage area
      legs read rolling where HPMS says level; the Dalton north of Coldfoot
      reads rolling where HPMS says mountainous; Fairbanks to Coldfoot,
      Fort Knox and Glennallen to Palmer read mountainous where HPMS says
      rolling). Listed by `cargo tools dem-terrain`; HPMS's leg class is a
      modal vote over a bounding box (see the Harrisburg item), so a check
      of the sections on the road itself decides which is wrong.
- [ ] Lanes and landmarks. (Canadian traffic counts are read from the
      provincial tables where one can be placed: see the ca-traffic bullet
      below.)
- [ ] Street chains, endpoints, facility and stop approaches from the same
      OSM set, so chains, terminals and ramp ends agree. The streets work
      below needs this one.

Keeping the layers current (owner, 2026-10-26): the map stays in the
game, and the re-read goes on a clock. Only the layers mappers change
month to month run monthly: speed limits, exits and ramps, lanes, truck
restrictions (`maxheight`, `maxweight`, `hgv`). Amenities run quarterly,
traffic counts yearly when the new table is published, and geometry,
curves and grades only after a re-route. Every layer tool keeps a record
whose `source` is not its own read, the hand-set rule `osm-speed-limits`
already follows. The job runs on dev only; 2.0 widens the cut to Canada
and Alaska after the merge.

- [x] Port the exits and ramps builder into `ff-tools`, both directions'
      ramp ends, with the hand-set rule. Checked 2026-12-09: `osm-exits`
      reads both directions' ramp ends and keeps hand-set exits and ramp
      facts; `osm-lanes` and `osm-restrictions` were ported on 2026-11-05.
      `osm-lanes` keeps no hand-set record (it rewrites every leg's lane
      pieces), and `osm-restrictions` keeps pins only through its ledger.
- [x] `cargo tools osm-refresh` (2026-12-09): each layer tool dry-run then
      `--write` over a given cut (`--cut`, a file or a cut folder whose
      split parts it joins and checks; `osm-water` reads the folder's
      `water.osm.pbf` and re-applies `landmark_names.jsonl`), the planet date from
      `--extract-date`, the cut's header or its README, one commit per
      layer, `--layers` (monthly by default, `all`, or a list), each
      corrections ledger re-applied and checked after its layer (a table,
      so a new ledger is one row), `index-world --check`, the `data_*` and
      `sim_*` tests with the slow sweeps, and the gate. `--dry-run` works
      in a copy of `data/` and commits nothing. The gate compares the
      source tree leg by leg with the one before and writes a report
      (every flag, pins, change share, the ten biggest changes, the
      provenance ratio, the leg to drive). Each flag ends `confirmed`,
      `rejected` or `kept, no source` through `osm-refresh resolve`, a
      state machine whose outcomes live in
      `data/world_source/corrections/refresh_flags.jsonl`, so a rejected
      reading does not flag again. The 10 mph drop, the two-lane drop and
      the layer change share report only until three refreshes set their
      bars. A failing `data_*` or `sim_*` test fails the run, and the
      report prints its name and numbers. `data/ferries.json` is
      hand-curated and checked untouched.
- [ ] (Found along the way) What the refresh does not do yet: cut the
      planet itself (it takes a cut; each cut's README has the osmium
      recipe), run the check for
      postings above the legal maximum (a named slot in its gate tests;
      speed limit stage 3 brings the test and its cited table), and
      check a sample of 2 to 5 mile low postings to measure what
      the long-low flag misses (gate plan, Part 3). Exits and restrictions
      went through the command on a fresh cut in the first full dry run
      (2026-12-23, the planet of 2026-12-14).
- [x] Fixes from the first full dry run (2026-12-23, the planet of
      2026-12-14):
  - [x] A ledger pin covers only flags of its own layer: a speed limit
        line covers speed limit rules on its span, an exit sign line the
        sign at its exit number, a landmark or village line a place name.
        Before, a pin on a leg covered every flag on that leg.
  - [x] A rejected or "kept, no source" flag whose reading is still in the
        tree fails the run. The report names the ledger that can hold the
        old value, or says that no ledger holds that layer yet.
  - [x] `osm-exit-routes` runs monthly, so a default run names Canadian
        roads again and re-applies `exit_signs.jsonl`. The roads cut must
        keep `r/route=road`.
  - [x] `leg-lanes --write` and `ca-traffic --stored --write` run after
        `osm-lanes` (`--stored` keeps the stored counts and sets only the
        lanes again), and `audit-routes --check` runs after the layers.
  - [x] Exit sign text keeps initialisms (NASA, USFS, SEPTA), and an
        underscore in a name becomes a space.
  - [x] A sign or place name that changes only its spelling, in the same
        words, is a report-only `name-respelled` flag.
  - [x] An old numbered exit stays whole when the cut still maps a
        junction with its number within 1 km and the new read has no exit
        with that number on the leg (15 exits on 14 legs).
  - [x] The lanes read leaves a gap where it would read a frontage road
        beside the opposite carriageway of the leg's road (Big Spring to
        Abilene, miles 62.4 to 63.6, read I-20 as one lane).
  - [x] `corrections/exits_kept.jsonl` keeps a whole old exit record that
        no source settles; it goes on after the exit reads and before
        `exit_signs.jsonl`.
  - [x] A speed limit that rises is a blocking `limit-raised` flag (a rise
        of 10 mph or more over a quarter mile, or any rise over a mile).
  - [x] The lane rules read each direction as the game plays it: Oconee
        Street in Athens is two lanes on the leg and one driven back.
- [ ] (Found along the way, 2026-12-23) The lane, speed limit and
      restriction matchers take a road named after a route for the route
      itself: Autoroute Transcanadienne beside A-40 (Montreal to Ottawa,
      miles 23.4 to 25.4), and the I-20 frontage road at Big Spring, which
      only the lanes read now skips.
- [ ] (Found along the way, 2026-12-23) The restrictions read accepts any
      motorway-class way within reach, not the leg's own road (New Haven to
      Hartford, mile 37.2).
- [ ] (Found along the way, 2026-12-23) The one-lane-interstate rule goes by
      the leg's label, so it fires on ramps and town streets an Interstate
      leg drives (20 of 22 in the first dry run were right).
- [ ] (Found along the way, 2026-12-23) US-181 at Portland, Texas reads
      40 mph with no 40 mph way within 90 m (Victoria to Corpus Christi).
      Where the reading comes from is not known yet.
- [ ] (Found along the way, 2026-12-23) An Illinois DOT posting that follows
      an OpenStreetMap posting of the same number loses its agency mark at
      load (Dubuque to Rockford, 0.65 mile from mile 45.65). The loader keeps
      the first of two equal postings and drops the second, with its
      source. Not a few-line fix: it is game code, and the spoken limit
      lines depend on that merge.
- [ ] (Found along the way, 2026-12-23) Real exits OpenStreetMap maps that
      neither the old nor the new tree holds: I-10 exit 92, I-580 exit 50,
      I-70 exit 218 and I-690 exit 12A. Their junctions lie more than 200 m
      off the archived line, or on a way the read skips.
- [ ] (Found along the way, 2026-12-23) New Brunswick's traffic count table
      (gnb.socrata.com, dataset gdx2-xdus) answers 410 Gone, so a yearly
      `ca-traffic` re-read fails until its address is updated.
- [ ] (Found along the way, 2026-12-23) `ca-traffic` carries on when the
      HPMS read fails on a cross-border leg's US side, and writes the leg
      without it.
- [ ] (Found along the way, 2026-12-23) `osm-refresh --layers exits` alone
      leaves `exit_signs.jsonl` unapplied, because that ledger goes on after
      `exit-routes`.
- [x] The first full refresh (2026-12-23, the planet of 2026-12-14): speed
      limits, exits, lanes, truck restrictions and exit road names re-read
      over the whole map. The gate raised 686 flags, and two readers
      checked each against the owning agency. What changed:
  - Missouri's 75 mph zones on I-29, I-35, I-49 and I-55, held to the ends
    MoDOT's list of 2026-10-21 gives. Where the two readers placed a zone
    end differently, the lower limit holds.
  - I-88 in New York is renumbered by mile (NYSDOT, 2026-09-24), 22 exits.
  - 70 speed limit lines joined the ledger. 19 of them hold the limit the
    map had, because no agency source backs the rise: Highway 2 between
    Ponoka and Wetaskiwin (Alberta's 120 km/h trial), I-80 west of Lincoln
    (a work zone until 2027), US-50 at Silver Springs and CA-71 in Pomona.
  - 199 exit signs are pinned, 12 exits keep their old record, and 38
    truck restriction readings have a verdict (24 confirmed, 6 rejected,
    8 not checked).
  - The low open-road baseline fell on US highways, 2586.1 to 2583.7.
- [ ] (Found along the way, 2026-12-23) Twelve exits keep their old record
      with no agency list read (`corrections/exits_kept.jsonl`). Read the
      list for each and drop the record it settles: I-22 exit 89, I-10
      exit 198 at Casa Grande, I-70 exit 54 at Frederick, I-285 exit 27,
      I-95 exit 86A in South Carolina, exit 16 at Lake Station on three
      legs, I-85 exit 36 at Charlotte, the Thruway's exit 35 at Syracuse,
      I-70 exit 28 at Hagerstown and I-55 exit 202B at St. Louis.
- [ ] (Found along the way, 2026-12-23) Limits held with no agency source,
      to settle when one is published: Alberta's 120 km/h trial extents on
      Highway 2, NDOT's work zone on I-80 west of Lincoln, the 35 on US-50
      west of Silver Springs (open road, so it may be wrong), CA-71 in
      Pomona, NY-12 in Utica, and the ends of Missouri's 75 mph zones.
- [ ] (Found along the way, 2026-12-23) Several legs carry the label of a
      road they are not on for a stretch: I-270 is US-40 in Hagerstown,
      I-210 is CA-71 in Pomona, US-95 is US-50 at Silver Springs and I-40
      is Business 40 in Amarillo. The Hagerstown stretch read 45 where
      the live map tags 35, a matching error.
- [x] (Found along the way, 2026-12-23) Exit signs mix the two directions
      of a freeway. Done 2026-12-24: each carriageway's exits are read on
      their own, with the sign from the ramp that leaves that carriageway,
      and the game plays only the exits of the way it is driving. The pins
      that only kept the wording of 2026-12-07 are gone (224 pins to 130).
- [ ] (Found along the way, 2026-12-24) The per-direction read leaves
      about 1,400 exit-gone, 550 exit-renumbered and 9,900 name-changed
      gate flags open, for the owner to accept on a sample or check one by
      one. Nearly every exit gone from one way is gone from that side only:
      the number is on the other roadway with no way off nearby, or the
      leg joins its road at that exit. A second reader's last sample of 60
      such exits found no real loss. The samples and their causes are in
      `first-run/brief-c/`.
- [ ] (Found along the way, 2026-12-24) 272 old exits are still signed
      both ways because a road stop or street chain is keyed to them
      (Worcester 16, Chattanooga 178, Portland 1C). They keep the old pooled
      sign until those links are re-baked from the same extract.
- [ ] (Found along the way, 2026-12-25) 321 old exits keep their old
      record for one way of travel (`corrections/exits_kept.jsonl`): the
      per-direction read found no exit that way within two miles but could
      not show the exit is gone. Check each against the live map or an
      agency exit list, and drop the record where that way has no exit.
- [ ] (Found along the way, 2026-12-25) A ramp reached only through a
      two-way connector from the other roadway is read as an exit both
      ways. The known case is exit 6B into Bangor (St. Stephen to Bangor):
      it leaves only the eastbound I-395 roadway, yet plays westbound beside
      the real exit 6. The read should give such a ramp to the roadway it
      leaves.
- [ ] (Found along the way, 2026-12-25) On a road with one two-way
      roadway, one record serves both directions, and the refresh can take
      a place from the other direction's ramp. Two readers checked 49 such
      flags: 17 needed a pin in `corrections/exit_signs.jsonl`. The read
      should take each direction's sign from its own ramp there too.
- [ ] (Found along the way, 2026-12-25) Some ramps leave the road at a
      node OpenStreetMap does not tag as an exit (I-84 exit 208 westbound at
      Burley, A-55 exit 173 southbound, I-26 exit 24 southbound, whose
      number is only on the ramp). Reading them would add about 900
      exits, nearly all unnumbered, and a second reader found only 14 of
      30 right. The rest were connectors the leg itself drives onward, rest
      areas, toll ticket lanes, brake-check pull-offs, U-turns across a
      two-way road, "both ways" records on two-way roads where only one
      way has the ramp, and signs that took in the ramp back onto the road.
      Each needs its own rule before this read can ship.
- [ ] (Found along the way, 2026-12-24) A few ramps carry no sign tags on
      one side, so that direction's exit now has an empty sign: I-90 exit
      248 eastbound (SD 47, Reliance) and A-55 exit 2 northbound (Route
      143, Stanstead). A sign can also name a town twice in two spellings
      (I-66 exit 52, Centreville and Centerville).
- [ ] (Found along the way, 2026-12-23) Five truck restriction readings
      the two readers disagreed on stay "not checked" (Jacksonville 1.3,
      Kalamazoo to Detroit 138.1 and 139.6, New Haven to Hartford 37.2,
      Tucumcari to Amarillo 105.0), and the George Washington Bridge
      clearance needs the deck the leg uses.
- [ ] (Found along the way, 2026-12-23) The I-294 lane drop at North
      Avenue (Aurora to Milwaukee, miles 28.1 to 28.6, 4 lanes to 2) has no
      Illinois Tollway source. It is a report-only flag, and no ledger
      holds lane counts.
- [x] A monthly routine in the project runs the refresh on the 15th,
      drives one changed leg on the agent server with Facility streets
      off, and opens the PR against dev (scheduled 2026-12-23; the first
      monthly run is 2027-01-15). A GitHub Actions workflow is the later
      option; it needs the runner's disk cleared or a streaming reader, and a token whose PRs
      trigger CI.

### City streets: four slices

What three agent-server drives showed on 2026-10-26: with assists a street
is a speed-managed corridor with no one on it; without them the only skill
tested is slowing for a corner, and the only penalty a silent lap of the
block (`STREET_CONTROLS_IN_PLAY` and `STOP_STREETS_IN_PLAY` are both false;
`freeway_presence_at` returns 0 on street legs; turn commitment is speed
only; no chain carries a gate or dock hint). Each slice is driven at all
three assist levels before it is called ready.

- [ ] **Slice 1, turn the baked world on.** Lights and signs under the
      Facility streets setting in the first 2.0 nightly, timing debts open
      (owner, 2026-10-26); right on red by state and a permissive left
      against the cross-traffic stream; road stops' streets once the
      both-directions ramp bake lands; controls facing outbound (each
      departure is now routed out of the site, so its controls face the
      departing truck, 2026-12-10); chains that never double back through
      a one-way pair (done 2026-12-10, brief B). Truck routes and arterials
      are not weighed (director ruling 2026-12-10).
- [ ] **Slice 2, what a chain must avoid.** Low bridges and truck bans
      on the chains from `maxheight` and `hgv` (done 2026-12-10, brief B:
      `maxheight` under 13 ft 6 in, `maxweight` under 40 tons and `hgv=no`
      close a way to the router). The rest of the slice (a
      street traffic stream, oncoming traffic, pedestrian and railroad
      crossings, school zones, a city sound bed) is not for 2.0 (owner,
      2026-12-09; [detailed roadmap](docs/roadmap-details.md#not-for-20-owner-2026-12-09)).
- [ ] **Slice 4, the street fixes.** The stale "holding 55" readout and
      the doubled easing lines; a street truth test and the three-level
      agent-server street matrix kept as a regression drive. Curb and
      off-tracking damage are not for 2.0 (owner, 2026-12-09), and
      red-light, stop-sign and truck-route citations are deferred past 2.0
      (owner, 2026-12-07).

### Canada: all routes in and baked

Scope: the National Highway System core and the trucking corridors that
feed it, both directions, as the US was built; about 120 to 140 freight
cities and 260 to 320 legs. Each corridor is one data PR (cities, legs,
then the seven layers over the same planet cut), built with the Rust
tools from the start. Canadian carriers and home bases follow the roads as
a carrier slice (owner, 2026-10-26).

- [x] Canada tools pilot (2026-11-21): a Canadian leg builds end to end
      with `cargo tools`, its road in `world_data/ca/geometry` and its
      curves, ramps and postings in `ca/gameplay`, which the game and the
      bake read beside the US folder. The 14 BC and Yukon legs and the two
      US-start border legs were rebuilt from their scaffolds and one was
      driven. Recipe: "Building a Canadian corridor" in
      `docs/map-enrichment-recipe.md`; report in the project files
      (`career-2.0-alpha/canada-tools-report.md`).
- [x] Canadian postings keep their km/h (2026-11-22): each posting stores
      the sign's `kmh` beside its `mph`, and the game drives the sign
      exactly (kmh / 1.609344), so a 100 sign speaks 100 in metric and 62 in
      imperial; cruise to the limit, the speed keeper, speeding and the U
      readout all use that value. Canadian ramp advisories keep their km/h
      (the US bare-number screen is skipped there). The visual speed sign in
      the drive scene still draws whole mph.
- [x] (Found along the way) Provincial traffic counts: `cargo tools
      ca-traffic` reads Ontario (MTO 2015 to 2019 AADT), Quebec (MTMD
      DJMA), New Brunswick (2023 stations) and PEI (2018) onto 204 legs,
      40% of Canadian miles; the share is in `meta.ca_traffic_bake`. A lone
      dip between agreeing neighbours is screened at load (2026-12-09).
- [ ] (Found along the way) Seven provinces and territories publish no
      count table that can be placed on a road, so their traffic stays
      assumed from road class: British Columbia (TDP is access only),
      Alberta and Nova Scotia (tables name sections by place, no
      geometry), Saskatchewan and Manitoba (PDF only), Yukon (none) and
      the Northwest Territories (counters by highway kilometre).
- [ ] (Found along the way) Canadian traffic follow-ups: the Sault Ste.
      Marie bridge reads HPMS 2020 (1,355 AADT, a border-closure year);
      Mont-Laurier to Montreal keeps one dip at mile 125 (23,000 between
      120,000 and 174,000) the load screen lets through; Ontario's truck
      counts (AADTT) are read but not stored, because the rows hold no
      truck share.
- [x] (Found along the way) Canadian terrain was derived from the leg's own
      grades (no HPMS north of the border), so it could not catch a bad
      grade profile, and it read level one way and rolling the other between
      Watson Lake and Whitehorse. Fixed 2026-12-09 (`cargo tools
      dem-terrain`): the class is now the median height range of the ground
      within a mile either side of each tenth of a mile, read from MRDEM-30,
      with rolling from 40 ft and mountainous from 100 ft. The boundaries
      were fitted on 238 US legs profiled from 3DEP 1 arc-second against
      their HPMS class: 67 percent mean recall (64 on held-out halves),
      against 33 percent for the old grade-derived rule on the same legs.
      Relief reads the same both ways, so Watson Lake to Whitehorse is one
      class each way. 439 legs (the 435 that start in Canada and four
      Alaska legs that cross into it): 137 level, 209 rolling, 93
      mountainous; the leg's terrain word follows.
- [x] (Found along the way) The curve screen dropped a bend tighter than the
      design floor only on legs classed level, one class per leg, so 557
      bends on rolling or mountainous Canadian legs sat on ground under
      40 ft of relief within a mile; 65 advised below the limit. Fixed
      2026-12-11 (brief 4): `dem-terrain` writes each Canadian leg's
      stretches, and the screen also judges the level stretches of rolling
      and mountainous legs. A stretch is level only where its ground is
      Hammond plains too (under 300 ft of relief in a 6-mile square). 241
      bends drop, 28 of them below the limit, and none are newly kept;
      lower-48 and Alaska legs are unchanged. Of the 65, 30 drop. The other
      35 were not flat ground: 29 sit on valley floors in BC and Quebec,
      where the road turns, and stay. Five stay 1 to 4 mph under the limit,
      and Sudbury to Sault Ste. Marie mile 185.1 is a real 70 degree turn in
      town.
- [ ] (Found along the way) Burlington to Saint-Jean-sur-Richelieu reads
      7.15 percent uphill on I-89 at miles 15.2 to 15.5, steeper than the
      Interstate standard. One reading there (mile 15.16) found no I-89 way
      within the snap limit, so it was read on the archived line, 64 ft below
      the readings either side. The next two snapped 80 m and 52 m off, where
      wrong snaps are common. The reverse leg reads 3.0 percent on the same
      ground, and the game calls "a 7.2 percent uphill grade" there. The
      reading is left as read; it needs the archived line moved onto I-89
      or a structures record.
- [x] (Found along the way) The 22 legs filed in US shards that cross into
      Canada (Blaine, Sweetgrass, Detroit, Buffalo and the like) still take the old
      grade-derived class and Valhalla grades; brief 7 covered the Canadian
      and Alaska shards only. Done 2026-12-11: `dem-profile` and
      `dem-terrain` now take any leg that crosses into Canada, and a
      whole-map run read 23 such legs (International Falls to Fort Frances
      too). Each now has the same terrain class as its reverse leg; 13
      moved from level to rolling and two to mountainous (Bangor to
      St. Stephen, St. Johnsbury to Sherbrooke). The height tool also
      missed lower-48 route numbers written "US-11" or "ME 11", so legs on
      them were read off the road; fixed.
- [x] Stops on the BC, Yukon and Alaska legs (2026-11-22): 108 stops on 32
      legs from a curated list (`docs/stops/canada-alaska.json`) placed by
      `cargo tools osm-stops`. BC rest areas from the province's open data
      (trucks accommodated, open year round); fuel from operator pages, the
      Government of Yukon fuel price survey and OSM. Glennallen to Tok,
      Delta Junction to Glennallen and Glennallen to Valdez still have no
      mid-leg stop. Checked 2026-12-09: Gakona Lodge is open June to Labor
      Day only, Tonsina River Lodge and Meier's Lake Roadhouse name no
      season, and Alaska DOT&PF's Richardson Highway page lists no rest
      areas, so none was added. A wayside list from DOT&PF with winter
      plowing would fill all three.
- [ ] (Found along the way) A stop has no closed season, so seasonal and
      unconfirmed stops are left out: Contact Creek (diesel unconfirmed), Coal
      River (summer only), Buckinghorse River, Continental Divide and Yukon River Camp, and
      the seasonal BC rest areas. A `season` field the game honours would
      let them in for the months they are open. Planned for 2.3 with the
      seasonal roads (owner, 2026-12-25).
- [x] Stops, third pass over Canada and Alaska (2026-12-09): 18 BC
      provincial rest areas with trucks accommodated and open year round,
      the Moosomin truck rest area on Highway 1 in Saskatchewan (opened
      2026-06-12), a night at the Beaver Creek and Destruction Bay motels on
      the Alaska Highway. Ponton's burned station is off Highway 6. Legs
      with a stretch over 150 miles without a 10-hour stop went from 43 to
      36; the before and after tables and the
      list of legs still without one are in
      `/mnt/project-files/map-roadmap/brief-5/`.
- [ ] (Found along the way) The Moosomin truck rest area is not in
      OpenStreetMap; its position is derived from "14 km east of Moosomin"
      in the province's weigh scale list and may be half a mile out. Its
      overnight stay rests on its being truck parking with no posted limit.
- [ ] (Found along the way) Fort St. John to Fort Nelson still runs 203
      miles without a 10-hour stop. Sasquatch Crossing Lodge (historic mile
      147) is open year round by Bell's Alaska Highway log, and
      OpenStreetMap tags a large truck lot at the work camp beside it, but
      no source says trucks may park at the lodge overnight, so it is not
      on the map. A lodge page or listing that says so would add it.
- [ ] (Found along the way) Legs still without a 10-hour stop inside 150
      miles, longest first: Fairbanks to Coldfoot (Yukon River Camp, brief
      4), Fort St. John to Fort Nelson, Grand Rapids to Thompson, Portage la Prairie to Yorkton, Thunder
      Bay to Fort Frances westbound, Chibougamau to Val-d'Or, Coldfoot to
      Deadhorse, Grande Prairie to Whitecourt, Fort Providence to
      Yellowknife, Peterborough to Ottawa, Peace River to Slave Lake,
      Regina to Saskatoon, Watson Lake to Whitehorse, Thunder Bay to
      Duluth, Calgary to Golden, Ashern to Grand Rapids, Mont-Laurier to
      Montreal, Saskatoon to Yorkton, Delta Junction to Glennallen,
      Lethbridge to Cranbrook, Edmonton to Wandering River, Haines Junction
      to Haines and Anchorage to Soldotna. The common reason: Alberta,
      Saskatchewan, Manitoba, Yukon and Quebec publish no rule that lets a
      truck stay the night at a rest area, and the town stations and
      lodges on those roads name no truck parking or winter season.
- [ ] (Found along the way) A stop that is a motel, such as the Talbot
      Arm Motel at Destruction Bay, offers a night in the lot, not a room:
      the motel row appears only when the lot is full or has no sleeper
      spot. A `motel` action would let these stops sell the room.
- [ ] (Found along the way) Yukon rest areas come from OSM: 511 Yukon's
      rest-area feed needs a developer key. They are short stops only:
      Yukon does not allow camping in the highway right-of-way
      (yukon.ca, "Camp on public land", read 2026-12-09).
- [x] Truck access at the Alaska Highway lodges and the Yukon and Alaska
      town stations (2026-11-22): each fuel stop in the list now says how
      its access was decided (`vehicle_access_basis`), and the load-time
      screen keeps a stated basis. 4 read (Watson Lake Tags, Junction 37,
      Teslin's Yukon Motel and Haines Junction's Source Motors, from
      FindFuelStops' Yukon truck stop directory), 24 assumed: no operator
      page, the PSPC Alaska Highway page or the BC fleet fuel list says
      either way, so `source` gives the reason (the highway's freight moves
      by tractor-trailer and these are its diesel between the towns). A
      loaded truck is now offered them; Fort Nelson to Watson Lake has
      Toad River, Northern Rockies and Liard Hot Springs.
- [x] West corridor fuel stops say how their truck access was decided
      (2026-11-22): 9 read and 74 assumed of the 83 placed, taken from
      each stop's own source note. `osm-stops` no longer deletes a stop on
      a leg its list does not cover just because it shares a listed name
      (a run of the West list without `--only` was dropping US
      Petro-Canada stops and others).
- [x] Spoken names keep only what a voice can read (2026-11-22): a name
      is spoken as signed when all of it is readable (Quebec stays in
      French); otherwise `name:en` where OpenStreetMap has one, else `name`
      with any run of non-Latin script taken out, and a name with nothing
      left is not spoken. Landmarks, villages, exits and stop lists
      follow it (`world/spoken_name.rs` in `ff-tools`); 11 stored names
      changed (Cree syllabics in Alberta, Saskatchewan and Manitoba, the
      IPA glottal stop in "ʔEsdilagh", a box-drawing dash in one North
      Carolina stop).
- [x] Mountain passes are named only within 0.4 mile of the leg's road
      (2026-11-22). Calibrated on the 338 stored passes, each node read
      from OpenStreetMap: 189 within 100 m, the known road passes mapped at
      their saddle reach 554 m (Campbell Pass), trail passes start past
      900 m; 140 dropped, 223 kept (the Alaska rebuild's 25 included). 179
      of the old records carried no node id and were matched by name
      through Nominatim to the nearest node.
- [x] (Found along the way) White Pass (Skagway to Whitehorse) is dropped
      by that rule: the OpenStreetMap node is the railway summit, 1.5 km
      from the Klondike Highway's own summit. Curated 2026-12-10 in both
      directions from The Milepost's road log (White Pass Summit at S 14.3,
      3,292 feet; the border at S 14.7), placed at mile 13.8 from Skagway.
      "Approaching White Pass." is heard, then "Crossing into British
      Columbia near White Pass." A record marked `"curation": "curated"`
      now survives an `osm-landmarks` re-read.
- [x] (Found along the way) "pic de Melette" (Quebec, 2 legs) is a peak
      tagged as a pass on a cycleway 300 m from the road, and stays in
      under the 0.4-mile rule. Removed 2026-12-10 with Carlton Notch
      (Maine, a track): both are rejections in
      `corrections/landmark_names.jsonl`, which `osm-landmarks` now reads,
      so a re-read cannot bring them back.
- [ ] (Found along the way) 50 stored passes that carry an OpenStreetMap
      node lie south of the 2026-11-30 cut brief 8 read (41.5 N), so the
      rule that a pass node must sit on a road way, not only on a path or
      track, was not checked for them. Check them on a cut that covers the
      southern states.
- [ ] (Found along the way) 138 stored US pass records carry no
      OpenStreetMap node and no source, from before the 0.4-mile rule.
      Each needs its node found, or a road log, before it can be checked.
- [x] A country line keeps its first speed sign (2026-11-22): the
      loader moves the first posting in the new country's unit to the line
      itself and keeps it however short; a line with no such posting
      within 1.5 miles starts a gap, so the region default answers. North
      of Coutts the truck had kept Montana's 70 for trucks into Alberta,
      heard as "Truck limit 113 kilometers per hour". Lines with no sign in
      the extract: Lacolle (first Quebec posting 4 miles in), Derby Line
      to Stanstead, Osoyoos southbound, Pembina southbound.
- [x] Villages are named from the road's side of the border (2026-11-22):
      `osm-villages --boundaries` reads the province polygons and drops a
      place in the other country from the road at its mile, except within
      a mile of the road's own crossing. 145 stored records dropped (ON 95,
      BC 26, MI 15, NY 4, ND 2, SK 2, QC 1), none within the 1.5 miles a
      drive names, so the change is heard in Alt+3: Youngstown from the
      QEW, Waddington and Ogdensburg from the 401, Wyandotte from Windsor,
      Oroville from Osoyoos. Grand Island stays.
- [x] A First Nations reserve's number is not spoken (2026-11-22):
      "Okanagan 1" is "Okanagan"; a number after "Lot" stays for Prince
      Edward Island. 12 records. Slipped capitals are undone in spoken
      names ("JIm River", "PIcnic Area"; ONroute kept as a brand).
      Steele Creek and Farmers Loop, Fairbanks neighbourhoods mapped as
      villages, are not named on Fairbanks legs (16 records): a 5-mile
      circle round each end city would have dropped 1,516 records, most
      of them real towns beside small cities (Muscle Shoals, Pouce Coupe),
      so they are a named list (`CITY_NEIGHBOURHOODS`).
- [x] (Found along the way) A village across wide water from the road is not
      named for Alt+3 (2026-12-09): `osm-villages --water` floods the land
      between the road and the place on a 50 m grid, with road bridges as
      links, and drops the place only when the flood finds no way across
      and no road bridge over that water lies within 4 miles. Water under
      a quarter mile is ignored. Applied to the stored records with
      `--stored` from the 2026-11-30 planet: 92 of 44,490 dropped on 75
      legs, none of the 6,265 within half a mile of the road. Hope,
      Alaska (4.4 miles across Turnagain Arm) is gone from the Anchorage
      legs; Waddington was already gone by the border rule. No Hope on any
      leg sat across the Fraser.
- [ ] (Found along the way) Towns across water that a bridge to an island
      or a tributary still keeps: the bridge distance counts a bridge
      that never reaches the far bank (Chilo and New Richmond, Ohio;
      Waddington before the border rule). The land flood already sees
      them; trusting it alone needs bridge ends placed better on the grid
      (it dropped Cocoa and Key Biscayne, which have bridges). The same gap
      keeps island towns that only a ferry reaches: any small road bridge or
      tunnel over the same sea within 4 miles keeps them (Wabana, Lance Cove
      and Freshwater on Bell Island, Newfoundland, kept by a structure at the
      ferry landing). A fix would count a bridge only when it lands on the
      town's side or spans most of the water on the line, with the bar
      measured over the whole map.
- [ ] (Found along the way) Prue, Oklahoma, a place checkpoint on Tulsa to
      Enid, sits across Keystone Lake with the nearest bridge 4.1 miles
      off. Checkpoints were left as they are.
- [ ] (Found along the way) The towns dropped as across water are pinned in
      `corrections/villages_across_water.jsonl`, which every `osm-villages`
      run applies, so a refresh keeps them out. A new town across water is
      only caught when villages runs with the water cut (`--water` and
      `--bridges`); the refresh does not pass them yet. A whole-map check on
      2026-12-10 kept the 92 and found 4 new: Olamon on Bangor to Madawaska
      both ways, and Maitland on Ogdensburg to Prescott both ways (not
      written; legs added after the ledger).
- [x] (Found along the way) Simonson Travel Center (Grand Forks) is placed
      on Devils Lake to Grand Forks and Grand Forks to Fargo (2026-12-09),
      the two North Dakota legs it was within reach of.
- [ ] (Found along the way) Read truck access for the 24 assumed northern
      fuel stops: an operator answer or a listing per stop turns each into
      a reading (`osm-stops` prints the read to assumed count). 2026-12-09:
      11 are read now (nine from OpenStreetMap's large_vehicles=yes tag,
      Beaver Creek from Travel Yukon, Destruction Bay from both), and 13
      stay assumed: Shepherd's Inn, Toad River Lodge, Jake's Corner, Silver
      Fox Roadhouse, Eureka Lodge, Salcha, Girdwood, Cooper Landing,
      Sterling, Ninilchik, Anchor Point, Chetwynd and McLeod Lake.
- [x] The stop menu follows the stop's actions (2026-11-22): a stop that
      neither parks nor takes a break (a cardlock, a lone pump) offers no
      lot sleep and no motel. In the US this changes 2 stops, both
      fuel-only travel centers; no stop that parks loses a row.
- [x] Province lines speak short (2026-11-22): a line with no cited place
      is "Crossing into Yukon.", cited places are plain phrases ("the Alcan
      border crossing", "Lower Post"), and a leg that crosses one line more
      than twice drops stays under 5 miles at load with their returns
      (`ff_core::data::line_weave`). Calibrated on the Lower Post weave:
      its short stays are 1.3 to 4.8 miles, the next real stays 27.7 and 40.
      A leg crossing a line once or twice, and every US leg, is untouched.
      Fort Nelson to Watson Lake now enters Yukon once, near Lower Post.
- [x] Trans-Canada and Yellowhead, Vancouver to Winnipeg (2026-11-22): 48
      cities and 140 legs over BC, Alberta, Saskatchewan and Manitoba on
      1, 5, 16, 2, 3, 97 and the Cariboo, joining the Alcan at Prince George
      and Dawson Creek and the US at Blaine, Sumas, Osoyoos, Kingsgate,
      Coutts, North Portal and Emerson (CBSA hours on each). Surrey to
      Prince George is retired for its chain through Hope and the Cariboo;
      saves on it resume on the chain. Hanna is a fuel town on Highways 9
      and 7. Report: `career-2.0-alpha/corridor-west-report.md`.
- [ ] (Found along the way) West stops are still thin on five links under
      200 miles (Calgary and Cranbrook to Golden, Lethbridge to Cranbrook,
      Grande Prairie to Whitecourt, Regina to Saskatoon): no 10-hour stop
      inside 150 miles, because town stations have no reading of truck
      access and Prairie rest areas have no source for an overnight stay.
      Operator pages and the provincial rest area rules would fill them.
      2026-12-09: 18 BC rest areas from the province's open data (trucks
      accommodated, open year round) fill Cranbrook to Golden (Coys Hill,
      Spillimacheen) and add Kicking Horse and Ten Mile Hill near Golden,
      Elko Junction and Ingham on Highway 3, and the southern BC links.
      Still thin: Calgary to Golden (Kicking Horse is 156 miles from
      Calgary), Lethbridge to Cranbrook (151), Grande Prairie to Whitecourt
      and Regina to Saskatoon. No Alberta source allows a night at a rest
      area; its 18 planned commercial safety rest areas are not open.
- [ ] (Found along the way) Three West stops are assumed, not read:
      Churchbridge and Foam Lake rest areas as overnight stops, and the
      position of the Whitewood Co-op cardlock. Each says so in its source.
- [x] (Found along the way) US port hours for Eastport, Pembina, Sumas and
      Oroville (2026-12-09): all four take trucks 24 hours a day. Pembina
      and Sumas read from CBP's border wait times feed, Eastport and
      Oroville from CBP's 2024 report on land port hours; each booth's
      source says which.
- [ ] (Found along the way) Huntingdon is closed to commercial traffic at
      weekends (CBSA); the hours are stored on the crossing, but on a
      Saturday the booth still clears a truck as on a weekday.
- [ ] (Found along the way) Edmundston takes trucks into Canada Monday to
      Friday, 8 AM to 4 PM, not on holidays (CBSA office list, read
      2026-12-09); the hours are in the booth's source, but the booth
      clears a truck at any hour. The design for this booth and
      Huntingdon is in `map-roadmap/brief-3/report.md`.
- [x] Loads across the border (2026-11-22, brief 7): a US carrier's board
      offers loads from the United States into Canada and from Canada back
      to the United States, never between two Canadian points (cabotage).
      Every Canadian city on the map is open, the West corridor's 48 on
      their template markets and the seven Alcan towns on surveyed
      receivers. The carriers that run to Canada are data (`cross_border`
      in `carriers.json`: the nationals except Great Lakes Training, and the
      regionals whose terminals sit near the border). Twin parcel, cattle
      and placarded loads stay home. A border load's deadline books 55
      minutes at each customs booth, planned on US hours rules (the stricter
      on driving hours both sides of 60). Yukon keeps Mountain Time; live
      weather and alerts do not ask the US Weather Service north of the
      border. Per-city checklist: "What a Canadian city needs before a load
      can end there" in `docs/map-enrichment-recipe.md`.
- [ ] (Found along the way) Border loads near the line are frequent: about
      28 percent of Seattle's and half of Bellingham's posted loads go to
      Canada once the West opened. A weight on loads that cross (0.4 would
      roughly halve it). Owner, 2026-12-09: leave it as it is.
- [x] (Found along the way) The crossing call and the hours rules line at
      a border are spoken a second time when a status readout, a customs
      booth or a police stop cuts them. The lines queued after a crossing
      are now said once: a cut one is not handed back (2026-11-28).
- [x] (Found along the way) Converted limits at Blaine: northbound
      (Bellingham to Surrey) "Speed limit reduced to 19 leaving Blaine for
      one mile" is 30 km/h in miles before the line; southbound (Surrey to
      Bellingham) "reduced to 64 approaching Blaine" is 40 mph in
      kilometers. On the Automatic units the arrival and drop-ahead lines
      now say a posting in the units of the country it mostly stands in,
      with the unit ("reduced to 30 kilometers per hour"), at every
      crossing (2026-11-28). Work-zone lines still use the units in force.
- [x] (Found along the way) Cruise lines still convert a sign across the
      line: northbound at Blaine, "Cruise set at 24 miles per hour for the
      19 limit ahead" names the Canadian 30 in miles. Saying it in its own
      units would mix two units in one sentence; wording for the director.
      A limit ahead past a change of units is now "the lower limit ahead",
      with no number (2026-12-11).
- [x] (Found along the way) Stop names start lowercase in the approach
      call: "truck fuel station: McLeod Lake Petro-Canada in 7 kilometers",
      "travel center: Speed Pro Truck Stop". The Gordie Howe toll line
      also starts lowercase and is said twice. The approach call, the stop
      screen's title and announcement, and "is behind you" now start with
      a capital (2026-11-28); the toll line was already fixed on
      2026-11-22.
- [x] (Found along the way) Pigeon River and the Sault Ste. Marie bridge
      take loads across the border (agent drives, 2026-12-09): Duluth to
      Thunder Bay cleared the Pigeon River booth after a 45-minute
      secondary inspection and reached the Thunder Bay dock; Sault Ste.
      Marie, Michigan, to Sault Ste. Marie, Ontario, said "Cleared.
      Welcome to Canada." and "Delivery complete." Transcripts in
      `map-roadmap/brief-3/drives/`.
- [x] (Found along the way) Shipping containers are hooked on a flatbed or
      a dry van at the Surrey and Bellingham terminals. The cause, found
      2026-12-09: the game has no chassis trailer, so container cargo hitches
      a dry van or a flatbed at every site that handles it (72 sites in 59
      cities by name, plus every port and intermodal yard by its kind).
      Fixed 2026-12-09: the load card for port containers now names the
      flatbed trailer it is hooked on, not a container chassis. A chassis
      trailer stays a later feature (owner, 2026-12-09).
- [x] Canadian carriers and home bases, and loads inside Canada for them:
      the next dispatch slice after loads across the border. Carriers, home
      bases and their boards built 2026-11-25 on the shared lane table, with
      the border weight.
- [ ] (Found along the way) Placarded loads across the border: Canada's
      Transportation of Dangerous Goods papers and the placard rules at the
      port are not modeled, so hazmat stays off Canadian lanes for now.
- [ ] (Found along the way) Canadian shippers outside Surrey: the Peace
      River towns, Fort Nelson and Watson Lake receive freight but ship none
      yet. Checked 2026-12-09 for Fort Nelson and Watson Lake (every
      OpenStreetMap object in each town on the 2026-11-30 planet, operator
      sites and news): Cryopeak's LNG plant in Fort Nelson operates, but no
      source gives its position, and the Peak Renewables pellet plant is
      still proposed; nothing in Watson Lake ships by truck. Neither town
      has a shipper to place. Both receive today: Fort Nelson's Save-On-Foods
      takes food, retail, refrigerated and general freight; Watson Lake's
      Super A Foods takes the same, and its Home Building Centre takes
      building materials, lumber and steel. The Peace River towns were set aside for a
      later pass; Prince George (Bandstra's terminal, the CN intermodal terminal)
      and Whitehorse (Kilrich, Raven ReCentre) ship since 2026-11-25 (the Northwood pulp mill closed in
      2026). Until each has a verified sawmill, cross-dock or fuel
      terminal, a company driver there is sent on empty to the nearest city
      with a load (the reposition fallback, 2026-11-22).
- [x] A company driver's board is never empty: with no load and no relay,
      dispatch assigns a reposition to the nearest city whose board has a
      load for that driver. Slow test over every Canadian city, carrier and
      level 1 and 8. An empty run now parks and settles on arrival instead
      of opening the dock menu.
- [x] (Found along the way) The reposition's accept line says "177.0
      kilometers", with a decimal the board line does not have. It now
      reads the distance as the board does (2026-11-28).
- [x] (Found along the way) The load card's hours plan does not say it
      counts customs time; a border load's plan reads the same as a home
      one. Wording for the director. (director, 2026-12-11: the plan stays
      one figure.) The plan's hours already include each booth's customs
      time.
- [x] (Found along the way) Atlantic and Newfoundland time zones: the
      clock knows Pacific to Central in Canada; the Atlantic provinces and
      Newfoundland's half hour arrive with their corridors. Newfoundland
      Time (UTC-3:30) landed with the Newfoundland ferry, 2026-12-09.
- [x] The Ontario and Quebec trunk (401, 400, 11, 17, 20, 40), Windsor to
      Quebec City and Thunder Bay, with the Detroit, Sarnia, Niagara,
      Lansdowne, Cornwall, Lacolle and Stanstead crossings: the first pass
      below, Thunder Bay with the Winnipeg corridor, and Cornwall with the
      border crossings pass (2026-12-09).
- [x] The Ontario and Quebec trunk, first pass (2026-11-22): 36 cities
      from Windsor to Rivière-du-Loup, Saguenay and Rouyn-Noranda over the
      401, 400, 11, 17, 417, 20, 40 and 117, plus Plattsburgh and St.
      Johnsbury on the US side; 108 legs, both directions, every layer the
      Canadian recipe builds. Seven crossings: Gordie Howe (Detroit),
      Blue Water (Port Huron), Queenston-Lewiston, Thousand Islands
      (Lansdowne), Lacolle-Champlain, Saint-Armand-Highgate Springs and
      Stanstead-Derby Line, each with its ports, agencies and hours; the
      four bridge tolls are the published five-axle rates. Thunder Bay
      belongs to the Winnipeg corridor. Report:
      `career-2.0-alpha/corridor-ontario-quebec-report.md`.
- [x] (Found along the way) Rest and fuel stops on the Ontario and Quebec
      legs (2026-11-22): 27 stops on 22 legs placed with `osm-stops`, six
      Flying J travel centers, eight ONroute plazas (truck access
      assumed), Le Domaine fuel and the Réservoir-Dozois rest area on
      Mont-Laurier to Val-d'Or. Postings re-read with km/h kept.
- [x] (Found along the way) Second pass of Ontario and Quebec stops
      (2026-11-28). Before it, 60 of 103 Ontario legs (about 4,400 of
      8,800 miles) and 32 of 44 Quebec legs had no stop, Peterborough to
      Ottawa (171 mi) and Barrie to North Bay (156 mi) among them. The
      list in `docs/stops/ontario-quebec.json` grew from 16 to 106 stops,
      100 of them with truck access read: 511 Ontario's truck rest area
      list (every year-round ONroute centre, MTO lay-by, load check and
      rest area with truck parking; the first pass's ONroutes now read
      too), Transports Québec's Parc routier open data (year-round aires
      de service, haltes and truckers' rest areas allowing heavy vehicles,
      side from the record), and a contributor's check of Highway 69, 400
      and 417 fuel stops. Six town stations stay assumed, each the only
      diesel on its stretch.
- [ ] (Found along the way) Sleep at a 511 Ontario lay-by or rest area
      is derived from its being on the truck rest area list; no posted
      time limit was read. A ministry statement on overnight stays would
      make it a reading. Quebec haltes offer a break only for the same
      reason. Checked 2026-12-09: 511 Ontario's truck and bus page calls
      them "safe places for truck and bus drivers to stop and rest" and
      names no time limit, which still falls short of a stated rule.
- [ ] (Found along the way) After the second pass, 70 of 103 Ontario
      legs and 26 of 44 Quebec legs have a stop (about 1,600 and 1,300
      miles without one; unchanged by the 2026-12-09 third pass, which
      worked the longer gaps first). Still empty both ways: Longlac to Nipigon,
      Ottawa to Pembroke, North Bay to Sudbury, Dryden to Ignace, Hearst
      to Kapuskasing, Temiskaming Shores to Rouyn-Noranda, Rouyn-Noranda
      to Val-d'Or, and Gatineau to Montreal; empty one way where the only
      stops are one-sided: Montreal from Mont-Laurier, Trois-Rivières and
      Sherbrooke, Dryden to Kenora. The Greater Toronto links are short
      city legs. The 11 and 17 rest areas near Longlac and Petawawa are
      seasonal on 511 and stay out; 13 off-map 511 sites were left out.
- [x] (Found along the way) Quebec and Ontario exit lines named a road by
      its bare number ("exit 185 for 255"). `cargo tools osm-exit-routes`
      (2026-11-22) matches each bare number to the OpenStreetMap road
      route relation nearest the exit and speaks its kind: Route 255,
      A-20, Highway 8, County Road 31, Regional Road 60. Emergency detour
      refs ("Highway 401 EDR") are dropped, and French directions read in
      English whatever their case.
- [x] (Found along the way) Ontario and Quebec exits that signed a bare
      number name their road (2026-12-09, 2026-11-30 planet). Bare numbers
      left after the load rule fell from 53 to 21. A number no route
      relation names is read from the nearest road way carrying it within
      2 km (calibrated: every true crossroad lay within 908 m, every wrong
      road of that number 6 km or more away). A name that spells the kind
      gives it ("Highway 38", "County Road 18"); a city-numbered road says
      its street ("exit 70 for King Street West"); a street the
      destinations already name keeps the number, so the line still says
      which road it is. Road codes are said as words on Canadian exits
      (PTH 75 is Highway 75, PR 200 Provincial Road 200, CR 15 County
      Road 15), and a place a sign spells twice is said once, keeping
      its accents (Saint-André-LeBlanc, not St-Andre-LeBlanc too). A bare
      compass word as a destination ("toward East") joins the exit's one
      road or is dropped: 8 exits map-wide.
- [x] (Found along the way) 21 Ontario exits still signed a bare number
      ("exit 145 for 2"). Fixed 2026-12-11: each sign was read from its
      ramp's own tags (2026-12-07 planet) and pinned in
      `corrections/exit_signs.jsonl` (`cargo tools exit-sign-corrections`),
      which a map refresh applies again after the exit tools. A number no
      source names is dropped where the sign also names the street or town:
      "exit 145 for Lake Shore Boulevard", "exit 78 for Fifty Road", "exit
      342 for Hurontario Street", "exit 189 for Muskoka Road 118 West toward
      Taylor Road and Bracebridge", "exit 661 for Highway 137 and I-81".
- [ ] (Found along the way) The exit tool never reads a ramp's
      `destination:street` tag, where Ontario and other provinces often put
      the street a sign names. Counted 2026-12-11: 97 exit records map-wide
      still say a bare number ("exit 6 for 273"), 83 of them in Alabama
      and Tennessee. The ramp ways meeting the ramp's end carry
      `destination:street` on 7 of them (4 exits: Bryson Road at I-65 exit
      6, Law Road at I-40 exit 93, Beech Grove Road at I-24 exit 97, and
      Carter and Main Streets at Chattanooga). Reading the tag in
      `osm-exits` would name those.
- [x] (Found along the way) The cruise speed for an exit sat over the
      posted limit where a slow road meets a faster interchange: at the
      Blue Water Bridge approach, posted 50 km/h, cruise set 56 "for the
      exit" and the game then warned the driver twice. Fixed 2026-11-22:
      the exit approach speed is never above the posting at the gore,
      nor above the posting where the truck is while the exit is armed.
- [x] (Found along the way) Canadian toll booths say the Canadian price
      (Orinks, 2026-11-22): Blue Water into the US CAD 35, Gordie Howe
      CAD 60 both ways, Lewiston-Queenston CAD 48.50. The settlement stays
      in US dollars.
- [x] (Found along the way) The Thousand Islands booth at Ivy Lea says
      the Canadian price (2026-12-09): CAD 23.75 for five axles, from the
      bridge authority's schedule of 2025-03-01. The US price went from
      USD 14.00 (the 2021 rate) to USD 18.50, both ways.
- [x] (Found along the way) A provincial traffic table for Ontario (MTO
      AADT) and Quebec (MTMD DJMA): both read by `ca-traffic`, 99% and 100%
      of their miles (2026-12-09).
- [ ] (Found along the way) Highway 407 ETR as an electronic toll road;
      the Kitchener and Hamilton legs into Mississauga are pinned to 401,
      403 and the QEW to stay off it. What it needs (a per-kilometre rate
      by zone and hour, a trip toll, a transponder rule, and which road a
      city pair takes) is in `map-roadmap/brief-3/report.md`.
- [x] (Found along the way) The border crossings pass (2026-12-09): the
      Peace Bridge (Buffalo to Fort Erie), the Seaway International Bridge
      (Cornwall to Massena), Ogdensburg to Prescott and Edmundston to
      Madawaska. Five new cities (Fort Erie, Prescott, Massena, Ogdensburg,
      Madawaska) and 22 legs, both directions: Fort Erie to Buffalo and
      Niagara Falls, Massena to Cornwall, Watertown and Plattsburgh,
      Ogdensburg to Prescott and Watertown, Prescott to Brockville and
      Cornwall, Madawaska to Edmundston and Bangor. Each crossing carries
      its two ports with CBSA and CBP hours read, and its bridge toll at
      the published five-axle rate (Peace CAD 56 into Canada, Seaway CAD
      24.75 both ways, Ogdensburg USD 12 both ways). Every layer the
      recipe builds, counties on the US side. Massena to Cornwall was
      routed with `reroute-leg --ignore-access`, because OpenStreetMap
      tags the Cornwall commercial lanes private. Report:
      `map-roadmap/brief-3/report.md`.
- [ ] (Found along the way) The Ambassador Bridge is not on the map: a
      leg is known by its two cities, so Detroit to Windsor holds one
      crossing (Gordie Howe). A second needs a leg id past the city pair.
- [x] (Found along the way) Two long low postings on the border legs, as
      read from OpenStreetMap: 30 mph for 9 miles on Madawaska to Bangor
      (US 1 south of Presque Isle, mile 81 to 90) and 30 mph for 6 miles
      on Plattsburgh to Massena (mile 39 to 45). Neither shows in the
      other direction; the speed limit work checks them. Checked
      2026-12-11: both were the old sampler running a village limit on.
      Madawaska to Bangor now has 30 through Bridgewater for 1.0 mile and
      through Monticello for 1.3 miles, as MaineDOT's posted speed zones
      say (0.99 and 1.34 miles). Plattsburgh to Massena has 30 through
      Chateaugay for 1.3 miles; this is OpenStreetMap's reading only,
      because NYSDOT's service refused the call from the cloud. Both
      directions now agree.
- [ ] (Found along the way) Massena, Ogdensburg and Watertown legs have no
      placed stops (59 to 94 miles each).
- [ ] (Found along the way) In-bond transit through the other country:
      a route between two cities of one country stays in it when a road
      that does exists (2026-11-22), so Detroit to Buffalo does not take
      the 401 through Ontario as real carriers often do. A later feature
      with the paperwork to go with it.
- [x] Winnipeg to Thunder Bay and northern Ontario, first pass (2026-11-22):
      15 cities (Kenora, Dryden, Thunder Bay, Fort Frances, Sault Ste.
      Marie, Hearst, Kapuskasing, Timmins and Temiskaming Shores, with
      Ignace, Nipigon, Marathon, Wawa, Longlac and Cochrane as fuel towns)
      and 44 legs on 1, 17, 71, 11, 655, 144 and 65, joining the West at
      Winnipeg and Ontario at Sudbury, North Bay and Rouyn-Noranda. Two
      crossings: Pigeon River to Grand Portage (Duluth) and the Sault Ste.
      Marie International Bridge, whose toll is the published five-axle
      rate both ways. Stops from `docs/stops/northern-ontario.json`.
      Report: `career-2.0-alpha/corridor-3-report.md`.
- [x] (Found along the way) Kenora, Hearst and Kapuskasing had no named
      freight site. Since 2026-12-09, each ships from its real mills, checked
      against Ontario's licensed facility list of 2026-09-09: Weyerhaeuser's
      TimberStrand mill and Gardewine's terminal in Kenora, GreenFirst's
      sawmill and Columbia Forest Products' plywood mill in Hearst,
      GreenFirst's sawmill and Kap Paper in Kapuskasing. Thompson gained
      Gardewine's terminal. The towns keep their stamped template sites.
- [ ] (Found along the way) Thunder Bay's grain elevators and the Marathon
      gold mine (Hemlo) still want real locations.
- [x] (Found along the way) Timmins to Sudbury (183 miles on 144) has fuel
      at Gogama and, checked 2026-12-09, three 10-hour stops from 511
      Ontario placed by the Ontario second pass (the Watershed truck rest
      at Gogama, the Highway 144 lay-by and the load check north of
      Cartier). Earlier text: no 10-hour stop with a source; eight northern Ontario
      stops are town stations or unnamed rest areas with truck access
      assumed. Ontario's rest area rules and operator pages would read them.
- [x] (Found along the way) Not built in the first pass: Fort Frances to
      International Falls (CBSA and CBP both 24 hours), and Highway 101
      from Wawa through Chapleau to Timmins, which needs Chapleau as a
      fuel town. Built 2026-12-09 (map roadmap brief 1): International
      Falls is a Minnesota city (the PCA mill, Menards) with US-53 to
      Duluth and US-71 to Bemidji; the toll bridge (USD 22 for five axles,
      northbound only) and both ports, 24 hours; Chapleau is a fuel town
      (Esso, 7 AM to 9 PM) on Wawa to Timmins.
- [x] Atlantic Canada, Rivière-du-Loup to Halifax, Charlottetown and
      Sydney (2026-11-22): 19 cities in New Brunswick, Nova Scotia and
      Prince Edward Island (Kentville and Bridgewater added for the
      Michelin plants on 101 and 103), 24 links both ways: New Brunswick's
      Routes 2, 1, 7, 8, 11, 15 and 16, Nova Scotia's 104, 102, 101, 103,
      125 and Trunk 4, PEI's Routes 1 and 2, and Rivière-du-Loup to
      Edmundston on A-85. Two crossings to Bangor: Woodstock-Houlton on
      I-95 and St. Stephen-Calais at the International Avenue bridge, CBSA
      and CBP ports 24 hours. Cobequid Pass (CAD 15 for five axles, each
      way) and Confederation Bridge (CAD 20, leaving the island only) at
      the published rates. Atlantic Time; NB, NS and PE diesel from
      StatCan. 22 curated stops (`docs/stops/atlantic.json`), 11 with
      truck access read (the Irving Big Stops, two cardlocks, two OSM
      truck tags) and 11 assumed (town stations at the city ends). No
      link is over 150 miles. Report:
      `career-2.0-alpha/corridor-4-report.md`.
- [x] (Found along the way) OpenStreetMap tags maxheight=4.1 (and
      13'6") on about 14,700 Maine and Maritime ways, residential streets
      included: a legal-height tag, not a structure. The truck router at
      the game's 4.11 m found no route in NB or NS; `reroute-leg
      --height-m 4.10` routes under it, and `osm-restrictions` no longer
      reads 13.44 to 13.5 ft as a low bridge.
- [x] (Found along the way) Exit lines in the Maritimes name their road:
      `osm-exit-routes` reads New Brunswick's, Nova Scotia's (Highway,
      Trunk, Route) and PEI's route networks, and an exit the relations
      miss speaks its province's word at load ("NS 102" is Highway 102).
      The load rule names only what a number proves: Quebec's A- comes
      from the list of autoroutes in service, Ontario's Highway only for
      400 to 427, Manitoba's below 200, and anything else stays as read.
- [x] (Found along the way) `osm-exit-routes` reads Ontario's county,
      regional and city roads (2026-12-09): where no relation names the
      number, the numbered road's own name does. Re-reading the relations
      from the 2026-11-30 planet found no county relation the 2026-11-16
      cut had missed; the way names did the work.
- [x] (Found along the way) Bilingual exit signs keep one language
      (2026-12-09): `osm-exits` reads a sign's `destination:lang:en` or
      `:lang:fr` half (French in Quebec, English elsewhere), splits joined
      text ("Air Cargo / Fret", "105 North/Nord"), and drops a town title
      ("Village of Gagetown" is Gagetown). The 30 New Brunswick legs were
      re-read from the 2026-11-30 planet and the 13 exits cut by hand came
      back unchanged.
- [ ] (Found along the way) The Cobequid Pass announced doubled rates
      for US-plated trucks on 2025-03-04; the map charges the CAD 3 an
      axle rate until that is confirmed in force (checked again
      2026-12-09: no source says it took effect, and the operator's page
      shows no rates to a plain fetch). New Brunswick's planned
      Aulac toll (by 2028) is not modelled.
- [ ] (Found along the way) A second Atlantic pass: rest areas from New
      Brunswick and Nova Scotia (no open list read yet), and a 10-hour
      stop on Woodstock to Bangor (132 miles, the Irving at Hogan Road the
      only placed stop). Edmundston to Madawaska was built in the border
      crossings pass (2026-12-09). The St. Stephen Ferry Point bridge
      takes no trucks: CBP ended commercial traffic there on 2014-11-16
      when the International Avenue port opened, which the map already
      drives.
- [x] The north: 63 to Fort McMurray, 16 to Prince Rupert, 37 to the
      Yukon, 3 to Yellowknife, freight nodes only. Built in two halves,
      west and east (below).
- [x] The north, west half, first pass (2026-11-22): 19 towns (Fort
      McMurray, Slave Lake, Peace River, High Level, Hay River, Yellowknife,
      Smithers, Terrace, Kitimat, Prince Rupert, Stewart and Dawson City,
      with Wandering River, Fort Providence, Vanderhoof, Meziadin Junction,
      Dease Lake and Carmacks as fuel towns, and Hyder, Alaska, with no
      freight) and 42 legs on 63, the Mackenzie (2, 35, 1 and 3), the
      Yellowhead west of Prince George, 37 and 37A, and the North Klondike.
      The Northwest Territories join the map on Mountain Time. Hyder to
      Stewart stops at CBSA Stewart; going into Hyder has no inspection.
      The Deh Cho Bridge charges its published northbound commercial toll.
      Stops from `docs/stops/canada-north-west.json`. Report:
      `career-2.0-alpha/corridor-5-west-report.md`.
- [ ] (Found along the way) Two northern legs are thin: Slave Lake to
      Peace River (166 miles) has fuel at High Prairie but no sleep stop,
      and Fort Providence to Yellowknife (191 miles) has no fuel on the
      road, as in life. Twenty-two of the 59 northern stops have truck
      access assumed; the Alberta and NWT rest area pages would read them.
- [ ] (Found along the way) OpenStreetMap posts 30 km/h on the Yellowknife
      Highway just north of the Deh Cho Bridge (way 144053104), which the
      game reads as 1.7 miles at 30 on Hay River to Fort Providence (miles
      100.3 to 102.0) while the bridge itself is 70. Kept as read; check it
      against the territory's signs. Since the sampler fix (PR 1015) the
      30 covers only the tagged way, 0.3 mile (miles 100.2 to 100.5), and
      100 km/h follows. The 0.3 mile waits for a sign check: the
      territory ended the bridge's 30 km/h repair limit on 2025-02-11.
- [ ] (Found along the way) Northern roads left for later: the Dempster
      to Inuvik and the Top of the World Highway (both seasonal, both want
      a seasonal road rule and the Yukon ferry at Dawson), the
      Trans-Labrador Highway, the James Bay Road, and Newfoundland, which
      needs the Marine Atlantic ferry. The Dempster and the Top of the World
      are planned for 2.3 with the seasonal roads (owner, 2026-12-25).
- [x] The north, east half, first pass (2026-11-22): Thompson on Highway 6
      from Winnipeg, with Ashern and Grand Rapids as fuel towns; Baie-Comeau
      and Sept-Îles on Route 138, reached from Saguenay on Route 172 so no
      leg rides the Tadoussac ferry; Chibougamau from Saguenay (170 and 167)
      and from Val-d'Or (113). 6 cities, 14 legs. Stops from
      `docs/stops/northern-manitoba-quebec.json`. Report:
      `career-2.0-alpha/corridor-5-east-report.md`.
- [ ] (Found along the way) Highway 6 has fuel but no 10-hour stop with a
      source: Ashern to Grand Rapids (155 miles) and Grand Rapids to
      Thompson (204) have only town stations and the Wabowden cardlock.
      The Ponton service station burned in 2018 (CTV, CBC) and was taken
      off the map on 2026-12-09, so Grand Rapids to Thompson has one
      diesel, at Wabowden, 137 miles in. CBC names an unsigned truck
      pull-off between Grand Rapids and Ponton and the Devil's Lake rest
      area; Manitoba publishes no rule on overnight stays at either. Quebec's rest areas on 113, 167, 172 and 138 are the 10-hour
      stops, with truck parking and overnight stays assumed. Every stop's
      truck access on this corridor is assumed.
- [ ] (Found along the way) Not built in the first pass: Route 138 east of
      Sept-Îles to Havre-Saint-Pierre; Route 155 through La Tuque to Lac
      Saint-Jean; Highway 39 to Thompson. Highway 10 to The Pas and Flin
      Flon was built 2026-12-09 (map roadmap brief 1): Dauphin, Swan River,
      The Pas and Flin Flon are cities, and Brandon reaches Dauphin on
      Highways 10, 16 and 5, because Highway 10 through Riding Mountain
      National Park is closed to trucks. Thompson has no named freight site
      in OpenStreetMap (its pins are unnamed industrial land and the CN
      yard).
- [ ] (Found along the way) Northern Manitoba after brief 1: Highway 10
      from Dauphin to The Pas and Flin Flon has no 10-hour stop with a
      source, and every new Manitoba stop's truck access is assumed; The
      Pas to Flin Flon has no posted limit in OpenStreetMap; the Canadian
      Kraft Paper mill at The Pas is not mapped in OpenStreetMap, so The
      Pas has no mill site.
- [x] (Found along the way) `osm-speed-limits` samples only at the
      archived road's vertices, which are miles apart on straight rural
      road, so a change of limit lands at the next vertex and a short
      posting between two vertices is lost (found 2026-12-09: 60 km/h at
      St. Laurent read to mile 157.6 where OpenStreetMap ends it at 149.8;
      the same at Neepawa and north of Brandon). Sampling every 402 m
      along each segment, then a map-wide re-read, fixes it. Fixed by PR
      1015 (2026-12-10); St. Laurent's 60 now ends where OpenStreetMap
      ends it.
- [x] (Found along the way) After the `osm-speed-limits` sampler fix,
      re-run it on the 16 brief 1 legs (Fort Frances to International
      Falls and on to Duluth and Bemidji, Highway 101 Wawa to Timmins,
      Highway 10 Brandon to Flin Flon). Until then the truck holds 50 km/h
      through Neepawa to mile 92.9 of Dauphin to Brandon (the tag ends at
      88.1) and 70 km/h north of Brandon to mile 8.5 (100 km/h from 4.9).
      Checked 2026-12-11: PR 1015's re-read covered them. Neepawa's 50 km/h
      now ends at mile 88.2, and north of Brandon 100 km/h starts at 5.0.
- [x] (Found along the way) Southbound from Fort Frances to International
      Falls, the bridge's name is not spoken (found 2026-12-09). The water
      and the deck play, but the turn-off approach for International Falls
      starts before the bridge, and the name waits behind it. Northbound,
      the name is spoken. Fixed 2026-12-11: in the last mile before an exit,
      every landmark was dropped with the roadside scenery, so a crossing
      inside a town's approach lost its name. A bridge or water name now
      queues behind the countdown and is said at the near shore. Driven both
      ways at all six border bridges (Peace, Seaway International,
      Ogdensburg-Prescott, Fort Frances-International Falls, Blue Water,
      Sault Ste. Marie); each is named by its own line or by the toll line.
      Regression: `sim_named_bridges` and
      `test_a_crossing_name_is_said_inside_an_exit_approach`.
- [ ] (Found along the way, 2026-12-11) Northbound from International
      Falls, the toll line names the Fort Frances-International Falls bridge
      and the bridge line names it again a few seconds later. The toll's
      name leaves out the second "International", so the bridge does not
      see itself named by the toll. Massena to Cornwall names the Seaway
      International Bridge by its toll and by its own line too.
- [x] (Found along the way) Some route lines are spoken twice (found
      2026-12-09). The first merge line: The Pas to Flin Flon staged at mile
      0 said "Merge onto Hwy 10 North toward Flin Flon, then 140 kilometers
      on it." at the wheel, then again a few seconds later; the leg's data
      holds one route start. The ramp line on in-town ramps: "300 meters of
      ramp, stop at the end." is said twice at Fort Erie and Prescott, once
      cutting in and once again. Both come from the game, not the map.
      Checked 2026-12-11: each second copy came inside the agent's status
      read-out. The read-out presses the speed key while the line is still
      being said, the key's answer cuts it, and the line is handed back in
      full after the answer, as the event voice is meant to do. Driven
      without the read-out in both countries, nine of ten leg starts and
      eighteen of nineteen town ramps logged their line once. The ramp
      left over was cut by the drive script's own cruise key. At Prince
      George the merge was logged twice: the speed-limit line was still
      playing, and a line that came next flushed the queue. The game log
      shows the merge handed back before it had started, so it was heard
      once. One cutter was a real fault: a weather alert found in the first
      frames of a drive interrupted the road voice, and a merge it cut
      mid-sentence was said again from the top. Alerts now wait for a quiet
      road voice. Regression: `states_driving_route_lines_once` and
      `test_a_warning_waits_for_the_line_it_arrives_on`.
- [x] (Found along the way, 2026-12-11) A speed limit warning lost behind
      a long stop callout. Westbound out of St. John's, "Speed limit drops
      to 70 in 5 kilometers." waited behind the Whitbourne fuel station
      callout on a voice that reports when it speaks, and was dropped after
      eight seconds. The warning had already marked the 70 as announced, so
      the sign said nothing either. Cruise still eased on time. The warning
      now waits for the voice and is never dropped for age. A probe over
      all 4,050 single-leg routes (10,919 warnings, relaxed pacing) lost 228
      warnings past eight seconds at 2.1 words a second, 111 of them behind
      a stop or place callout. At 2.7 words a second it lost 106, 43 behind
      a callout. With the fix, none are lost for age, and the chatter
      dropped behind the voice changes by one line in 34,469. Regression:
      `states_driving_limit_warning_hold`.
- [ ] (Found along the way, 2026-12-11) A limit warning that could not be
      said before its sign should give way to the sign's own line ("Speed
      limit reduced to 70"). It is raised a quarter mile out behind another
      line and is still waiting at the sign: the probe counts 127 at 2.1
      words a second and 91 at 2.7. It is now said late ("in a quarter
      mile" just past the sign), and the sign stays silent because the
      warning marked the limit as announced. Swapping them needs the held
      line's drop to reach the trip.
- [ ] (Found along the way) Neepawa (the HyLife plant) as a city on Highway
      16 needs the Portage la Prairie to Yorkton leg split, with a retired
      leg entry; left for a pass when no other thread edits that leg.
- [ ] Held for a pass after the ferry work (director, 2026-11-22): Route
      389 and the Trans-Labrador Highway, and the James Bay Road (Route 109
      and the Billy Diamond Highway).
- [x] Units: Automatic (miles in the United States, kilometers in Canada,
      one spoken line at the crossing), the 2.0 default; Imperial and Metric
      hold one unit everywhere. Fuel, weights, load tons, sign heights and
      the cruise dial follow the effective units. A 1.9 true becomes
      Automatic, false becomes Metric.
- [ ] (Found along the way) A 1.9 build that saves the shared settings
      file writes only the keys it knows, so it drops `units`. 2.0 then reads
      1.9's `imperial_units: true` as Automatic, and a player's explicit
      Imperial comes back as Automatic. Metric survives, since false still
      maps to Metric.
- [x] (Found along the way) A Canadian 100 km/h sign speaks 100 in
      kilometers and 62 in miles, and cruise to the limit holds 100 (driven
      Surrey to Prince George, 2026-11-22).
- [ ] (Found along the way) Hear a Canadian road pump in Automatic in a
      drive (liters, the per liter price, "N liters fueled"). Covered so far
      by tests and the Surrey terminal garage drive; the Whitewood cardlock
      on Regina to Brandon is the nearest pump to stage.
- [ ] The rules before the first corridor merges: postings in the
      player's units from the sign's own number (done; Automatic speaks
      km/h in Canada); cycle 1 and 2 hours of service
      with the Canadian rest menus; provincial weights, the 25 m length,
      B-trains, spring bans; the 105 km/h limiters; CAD at the pump;
      customs with hours, FAST and cabotage at every listed port;
      Newfoundland's half hour and Saskatchewan's standard time; Quebec
      signs read as written; the Coquihalla, Rogers Pass and 17 closures.
- [x] Billboards follow each province's and territory's sign law
      (2026-11-22). Alberta, Prince Edward Island, Newfoundland and
      Labrador, the Northwest Territories and Nunavut ban commercial
      boards, as Alaska does; the Yukon, Nova Scotia and New Brunswick
      license only boards for traveler attractions and services, so placed
      attraction signs stand there and the everyday pool does not; the
      rest license boards off the right of way. Parks the road crosses are
      billboard bans on the legs. Table and sources in
      `docs/billboard-spider-methodology.md` section 11, the same rows in
      `data/billboard_law.rs`. `cargo tools bake-billboards` (the Python
      sheet bake, ported) refuses a sign where the law or a park says no.
- [x] Billboards along the Hart and Alaska Highways: 30 attraction boards
      from the sign sheet
      (`data/spider/signsheets/alaska-highway-bc-yukon-2026-11-22.md`),
      director's copy, baked on the legs; approved by Orinks 2026-11-22.
- [x] The sheet's 13 Highway 1 and 97 boards (Hope to Barkerville) moved
      to the West corridor's sheet
      (`data/spider/signsheets/west-corridor-2026-11-22.md`), same copy,
      re-placed on the chain legs; approved by Orinks 2026-11-22.
- [x] Billboards across Ontario and Quebec (2026-11-22): 58 signs from
      `data/spider/signsheets/ontario-quebec-2026-11-22.md`, the director's
      copy approved by Orinks, Quebec boards in English with names as
      signed; Bethune Memorial House takes Gravenhurst's own line. The Big
      Nickel board also stands on the roads in from Sault Ste. Marie and
      Timmins.
- [x] Sign crowding counts only lines the drive speaks (2026-11-22): a
      village more than 1.5 miles off the road is never spoken, so the
      sheet bake no longer lets one crowd a sign, and a board may stand 4
      to 15 miles before its place. Ten skipped Ontario and Quebec lines
      and Batoche both ways placed on that pass.
- [x] Placed attraction boards no longer wait on the chatter budget
      (2026-11-22, Found along the way): a pool board or river line
      spoken shortly before one spent the 90-second budget and the
      approved board was dropped (heard on Belleville to Kingston, and
      the Ottawa boards lost at 20x). A placed sign still spends the
      budget once read.
- [x] A landmark line that names its town takes the town's slot
      (2026-11-22, Found along the way): Bethune Memorial House and
      Wembley's museum stand at their village's milepost, the village won
      the two-mile spacing, and a village that explains no limit is heard
      only at the loudest place tier, so neither line was heard. Placement
      now gives the town's slot to the landmark line; a town that explains
      a limit keeps that role and says the landmark's words.
- [x] Holiday boards follow the country (2026-11-22): New Year,
      Halloween and Christmas read in both countries, the Fourth of July
      and November's Thanksgiving only in the United States; Canada Day
      and October's Thanksgiving read only in Canada.
- [x] Billboards across western Canada (2026-11-22): 84 signs from
      `data/spider/signsheets/west-corridor-2026-11-22.md`, approved by
      Orinks, with park bans on 64 West legs derived from OpenStreetMap park
      boundaries (142 spans).
- [x] Billboard sheets for each Canadian corridor and the new Alaska
      routes, once the routing is in (owner, 2026-11-22: iconic real places
      and landmarks, the way the 1.9 attraction expansion did it), West
      first; French attraction names listed for Orinks's ear, copy to
      Orinks for approval.
      Baked 2026-11-22 after Orinks approved all of them ("I approve all
      billboards."): the Alaska roads sheet
      (`alaska-roads-2026-11-22.md`, 33 placed) and the northern Ontario
      sheet (`northern-ontario-2026-11-22.md`, 51 placed, with corridor 3's
      park bans and the North Shore Scenic Drive ban on the legs), and the
      Atlantic Canada sheet (`atlantic-canada-2026-11-22.md`, 30 placed,
      with corridor 4's government park bans on the legs), the northern
      west sheet (`north-west-2026-11-22.md`, 16 placed) and the northern
      east sheet (`north-east-2026-11-22.md`, 18 placed, with corridor 5
      east's park, reserve and ZEC bans on the legs). The approved Cité de
      l'Or board also stands on the road from Chibougamau.
- [ ] (Found along the way) New Brunswick is read attractions only
      province-wide because its freight routes are Level I and II
      highways; its ordinary highways license commercial boards. A per-leg
      law would let a pool line stand on those.

### Named bridges (November 22)

- [x] Big bridges on the map by name (2026-11-22): `corridor.bridges`,
      built by `cargo tools osm-bridges` from the 2026-11-16 planet and the
      curated sheet in `docs/bridges/curated.json` (27 border, Canadian,
      Alaska and Keys bridges with citations). The 2026-11-23 targeted
      reconstruction leaves 353 bridge records on 239 legs, 332 marked as
      over water (some inherited associations are not reverified). The truck
      says "Crossing the X Bridge." once as it
      drives onto one (the rivers and bridges chatter switch), hears joints
      at each end and the river bed for the bridge's real length, and the
      river's own line gives way inside the span. One name per 5 route
      miles, the longer bridge keeping it; a toll that names the bridge
      within 3 miles before (or on it, or a mile past) speaks for it, so
      the tolled border bridges and the Confederation Bridge leaving the
      island are named by their toll. The bar for an uncurated bridge is
      3,000 feet, calibrated on the sheet (no US or Canadian standard
      defines a major bridge by total length). The Seven Mile Bridge and
      Alexandra Bridge landmark lines moved into the layer. A bridge the
      pavement layer measured for less than half its length takes its own
      joints at its real ends; the I-90 floating bridges each name only
      the direction they carry.
- (Found along the way, 2026-11-23) The current-base reroute check carries no
  span for Peoria–Springfield / Murray Baker (the nearest OSM carrier vertex
  is 317.6 m from the archive) or Lafayette–Baton Rouge / Atchafalaya Basin
  (one vertex on each carrier is 80.2 m and 83.8 m away, beyond the unchanged
  80 m gate). Verified spans on other routes remain.
- [ ] (Found along the way) Water under a bridge is read from river,
      canal, tidal channel and coastline lines only, so a bridge over a
      lake or bay (Nisutlin Bay, the W. R. Bennett floating bridge) plays
      no water unless the sheet says so. Reading `natural=water` areas
      would catch them.
- [ ] (Found along the way) No leg drives the Baudette-Rainy River,
      Ambassador, Alex Fraser or Angus L. Macdonald bridges, so they are not
      on the sheet; a leg over any of them gets its bridge from the next
      `osm-bridges` run. The Peace, Seaway International, Ogdensburg-Prescott
      and Fort Frances-International Falls bridges were placed on 2026-12-09.

### South Jersey roads (missing roads brief 1, November 22)

- [x] Carneys Point and Cape May are cities. Carneys Point has the
      Chemours Chambers Works, McLane New Jersey and Amazon's Carneys Point
      building, and two Pilot travel centers; Cape May has the Schellenger
      Landing fishing docks and Lund's Fisheries. Both keep only those sites.
- [x] Eight new legs, routed by the truck router over the OpenStreetMap
      planet of 2026-11-16 and built with every layer: Newark to Carneys
      Point (New Jersey Turnpike), Trenton to Carneys Point (I-295),
      Carneys Point to Wilmington (I-295 and the Delaware Memorial Bridge),
      Carneys Point to Baltimore (I-95), Carneys Point to Vineland (US-40),
      Toms River to Trenton (I-195), Vineland to Cape May (NJ-55) and
      Atlantic City to Cape May (Garden State Parkway). Newark to Trenton
      re-routed onto the Turnpike.
- [x] Atlantic City to Philadelphia is the Atlantic City Expressway (43 of
      its 63 miles); Allentown to Trenton is PA-313, not US-22, which it
      never touches (PA-313, PA-413 and PA-309 carry 30 of its 59 miles).
- [x] New Jersey stops list (`docs/stops/new-jersey.json`): the Turnpike's
      service areas on the side they serve, the Parkway's median plazas,
      Petro Bordentown, TA Paulsboro, the two Flying Js and the I-95
      Maryland plazas. On a leg stored one way, a one-sided stop is now
      placed for the direction that passes it (`osm-stops`).
- [x] Tolls: the Turnpike from the NJTA 2026 class 5 schedule, charged
      once at the exit booth each way; the Parkway's Barnegat, New Gretna,
      Great Egg and Cape May barriers; the Delaware Memorial Bridge
      southbound only. A route's toll quote now counts a one-way booth only
      in the direction it collects, as the drive charges it.
- [x] (Found along the way) About 24 Canadian border-crossing legs have
      no counties on their US side. `census-counties` now takes `--only`;
      run it for those legs on their own. Checked 2026-12-11: all 54 border
      legs have counties, and a whole-map run changes no leg.
- [x] (Found along the way; landed 2026-12-12, brief 13) An exit with no number cannot be the
      destination exit. Toms River to Trenton leaves NJ 29 at the unnumbered
      exit for NJ 129 into Trenton, but the call names I-295's exit 1A-B,
      3.4 miles out, which the truck drives past. Part landed 2026-12-11: a
      signed unnumbered exit (not a rest area, weigh station or a ramp onto
      another freeway) can be the destination exit once the facility has a
      street chain from that exit's ramp end, and the street chain bake now
      builds one from the nearest such exit when it is nearer the city than
      the nearest numbered one. The NJ 129 exit was added to the leg. Brief 13 baked the 95
      cities. A new unnumbered-exit chain is stored only where every
      single-leg trip that would take it is no slower than today, highway
      and streets together at relaxed pacing. That keep rule is an estimate,
      not a measurement. Streets are priced by `facility-wheel-seconds`; the
      highway is priced from the posted limit and the pacing, times 1.016;
      and leaving the highway costs a mean per kind, measured from 31
      drives: numbered exit 111 s (n 15, 82 to 216), unnumbered exit 108 s
      (n 7, 83 to 151), ending in town 101 s (n 9, 56 to 144). Of 487 new
      unnumbered chains at sites that already had a row, 150 were kept.
      331 chains were left out as slower by the estimate (327 unnumbered,
      4 numbered; `exit_chains_left_out_slower_than_today`) and 18 that no
      trip takes (`exit_chains_left_out_no_trip_takes`). Seven kept chains
      were checked by the wheel against today's route: six were equal or
      faster (Moose Jaw to Regina 340 s against 430, Brooks to Medicine Hat
      188 against 393). Philadelphia to Trenton's unnumbered NJ 33 exit was 17 s
      slower on two pairs of drives (220 s against 203), so its five
      Trenton chains were left out too
      (`exit_chains_left_out_slower_by_the_wheel`). A re-baked chain slower
      than the stored one stays as stored. Over 6,725 trips into these
      cities, 211 change exit, 585 are faster and none is slower on the
      estimate. Toms River to Trenton, the case above, still calls exit
      1A-B: its NJ 129 chains were slower by the estimate and were left
      out. It waits on the nearer-exit bullet in the 2.0 list (Carlisle,
      410 facilities).
- [ ] (Found along the way) The speed limit screen folds a real posting
      on a leg that rides several roads under one label: Vineland to Cape May
      is labelled NJ-55 and loses NJ-47's 45 near Heislerville (1.3 miles).
- [x] (Found along the way) The merge and location lines take a road's
      direction from its number's parity; I-195 (east and west) and I-295
      over the Delaware Memorial Bridge are corrected by table. Checked
      2026-12-11 against OpenStreetMap's route relations for every leg on a
      three-digit Interstate: 16 legs said the wrong axis (I-190 and I-390
      in New York, I-270 in Maryland, I-380 in Iowa, I-476 in Pennsylvania,
      I-530 in Arkansas, I-680 and I-880 in California are signed north and
      south; I-495 on Long Island east and west). The table in
      `trip_route_helpers.rs` names each relation.
- [x] (Found along the way) orinks.net's Career 2.0 catalog export
      (`data/freight-fate-profile-invariants-career-2.json`) lists 651
      cities against the branch's 805; refresh it before 2.0 cloud saves.
      Done: alpha publishes regenerated it. On 2026-12-11 the site's copy on
      `dev` and `main` matched this branch byte for byte (863 cities, 69
      carriers).

### Florida and Georgia roads (missing roads, Florida and Georgia region, November 22)

- [x] Four new cities. Port Canaveral has the Canaveral Cargo Terminal,
      Seaport Canaveral's fuel terminal, Heidelberg Materials and Morton
      Salt; Gainesville, Georgia has Kubota's plant, Fieldale Farms and
      Eskimo Cold Storage. Sebring and Crystal River take the template
      market: no freight site there could be sourced yet.
- [x] Fifty new legs, routed by the truck router over the OpenStreetMap
      planet of 2026-11-16 and built with every layer, posted limits last.
      West Palm Beach to Palm Bay split at Port Saint Lucie: the new piece
      is West Palm Beach to Port Saint Lucie on Florida's Turnpike, the
      other piece was already a leg, and a save on the old leg resumes on
      the chain.
- [x] Five legs re-routed and nineteen renamed to the road they ride, with
      their checkpoints' roads.
- [x] Florida and Georgia stops list (`docs/stops/florida-georgia.json`),
      seeded from the stops the region's legs already carry, plus the
      Brunswick truck stops, Love's at Evergreen and Mims, the Thomasville
      Travel Center, Circle K at Waycross and the rest areas on I-65 and
      I-85.
- [x] Tolls from the authorities' 5-axle tables: the Suncoast Parkway,
      the Turnpike from Wildwood to Orlando, Lantana and West Palm Beach to
      Port Saint Lucie, the Sawgrass Expressway, the Beachline, GreeneWay
      and East-West Expressway, and Alligator Alley, one plaza each way.

### California and the Southwest roads (missing roads brief 3, November 22)

- [x] 35 new legs in California, Arizona and Nevada, routed by the truck
      router over the OpenStreetMap planet of 2026-11-16 and built with
      every layer, among them CA 46 from Bakersfield to San Luis Obispo,
      CA 91 from Riverside to Santa Ana, US 395 to Ridgecrest, US 6 and US
      95 into Tonopah, US 89 from Page to Saint George, AZ 95 along the
      Colorado River, CA 20 and CA 36 across the northern Coast Ranges and
      US 50 from Carson City. No new cities.
- [x] 16 legs split at the cities on their road (decision 2), each with a
      `RETIRED_LEGS` chain so a trip saved on it resumes on the chain: Los
      Angeles to San Diego at Santa Ana and Oceanside, the Fairfield legs
      (Sacramento, San Francisco, Santa Rosa, San Jose and Stockton), the
      Valencia and Mojave legs, Redding to Klamath Falls at Mount Shasta,
      Ridgecrest to Bishop at Lone Pine, Visalia to Santa Maria at San Luis
      Obispo, Prescott to Flagstaff at Camp Verde and Yuma to Phoenix at
      Buckeye. Stops, checkpoints, tolls (Carquinez and Bay Bridge) and
      billboards moved by coordinate. Chains are within 4 miles of the old
      leg except Yuma to Phoenix (7 over) and Prescott to Flagstaff (5 over).
- [x] Re-routed onto their road: Prescott to Phoenix, El Centro to Yuma,
      Sacramento to Portland, San Diego to Riverside, Visalia to
      Bakersfield, Austin to Fallon, Elko to Wells, Ely to Tonopah, Fallon
      to Fernley, Las Vegas to Alamo, West Wendover to Salt Lake City,
      Winnemucca to Battle Mountain, and Payson to Winslow (now AZ 87, 90
      miles; it ran AZ 260 through Holbrook, which the new Payson to Show
      Low leg keeps).
- [x] Renamed to the road they ride: Cottonwood to Sedona AZ-89A, Kingman
      to Lake Havasu City I-40, Lake Havasu City to Yuma AZ-95, Tucson to
      Sierra Vista I-10, Chico to Fairfield and Chico to Redding CA-99,
      Riverside to Lancaster CA-138, Sacramento to Yuba City CA-70,
      Valencia to Victorville CA-14, Alamo to Ely NV-318.
- [x] Stops list `docs/stops/southwest-california.json`: the stops the
      region's legs already carried, plus 39 travel centers and state rest
      areas read from OpenStreetMap (23 with truck access read, 16 assumed).
- [x] An exit nearer the city being left is never the destination exit:
      Flagstaff to Sedona would have ended at I-17 exit 337, 24 miles short.
      Dispatch is unchanged: Tonopah now relays from its new nearest towns
      (Bishop, Austin, Mammoth Lakes) by the nearest-first rule, and its
      test was re-pinned to that.
- [x] (Found along the way) A trip whose last leg leaves a freeway and runs
      on a two-lane road to the town can end at the freeway exit, up to 25
      miles short: the destination exit is the last exit within 25 miles of
      the end. 120 of 3,558 single-leg trips end over 8 miles short (6 of
      them new here: Casa Grande to Globe 24, Barstow and Blythe to Bullhead
      City 23, Salinas to Merced 25, Yuma to Buckeye 16, Chico to Willits
      14). Fixed: a signed exit is the destination exit only inside the last
      8 miles of the trip; past that the trip runs on to town and leaves the
      road a mile from the end, as routes on two-lane highways always did.
      All 122 trips that ended over 8 miles short had open highway after the
      exit (39 to 75 mph posted on average), none of it town streets. The
      choice is one value now, `DestinationArrival` (exit or in town), which
      the agent server's `status` reports as `arrival`.
- [ ] (Found along the way) The destination exit's progress on a drive
      (announced, answer window open, taken, missed) is still four fields on
      the driving state; it could move into the `DestinationArrival` enum
      with a `next(event)` and a transition table.

### Great Lakes roads (missing roads brief 3, November 22)

- [x] Joliet, Alpena, Ashtabula and Sandusky are cities. Joliet has the
      Union Pacific, BNSF and CN intermodal yards and the Pilot on Laraway
      Road; Alpena the Amrize cement plant and Alro Steel; Ashtabula Pinney
      Dock and R.W. Sidley; Sandusky LEWCO and Huron Cement. Each keeps only
      those sites.
- [x] 61 new legs between neighbours the map routed far around, routed by
      the truck router over the OpenStreetMap planet of 2026-11-16 and built
      with every layer. The detours that shrank most: Chillicothe to
      Parkersburg (425 miles to 106), Columbus to Parkersburg (377 to 111)
      and La Crosse to Waterloo (404 to 139).
- [x] Five long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: Chicago to St. Louis through Joliet,
      Bloomington and Springfield; Bloomington to Chicago at Joliet; Eau
      Claire to Wausau at Chippewa Falls; Indianapolis to South Bend at
      Kokomo; Ann Arbor to Fort Wayne at Jackson.
- [x] Re-routed onto their roads: Kokomo to Lafayette, Peoria to
      Springfield, Springfield to St. Louis (the straight line near mile 49
      is gone) and Cleveland to Toledo. Fourteen legs renamed for the road
      they ride, and their towns' roads read again.
- [x] Great Lakes stops list (`docs/stops/great-lakes.json`), with Love's
      Monmouth, the Superior rest area and Eagle Express on legs that had
      no truck stop.
- [x] Tolls: the Ohio Turnpike from its 2026 class 5 schedule on Mansfield
      to Toledo and Cleveland to Toledo, charged at the exit booth each way;
      the Mackinac Bridge on Alpena to Sault Ste. Marie and Escanaba to
      Traverse City.
- [x] Youngstown to DuBois (I-80) is built in the Northeast roads below.

### Northeast roads (missing roads brief 3, November 23)

- [x] Newburgh, Lancaster, Reading, Gloucester, DuBois, Elmira, Hanover,
      Ithaca, Johnstown, Lexington Park, Pittsfield, Riverhead and Cranberry
      Township are cities, each keeping only the plants, warehouses and
      stores read from the map for it. Ithaca and Lexington Park show only
      stores, so freight is delivered there and none starts there.
- [x] 63 new legs between neighbours the map routed far around, Youngstown
      to DuBois among them, routed by the truck router over the
      OpenStreetMap planet of 2026-11-16 and built with every layer. The
      detours that shrank most: Williamsport to Scranton (184 miles to 102),
      Baltimore to Winchester (119 to 98) and Worcester to Portsmouth (102
      to 89).
- [x] Nine long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: New York to Albany, Buffalo to New York and
      Rochester to New York at Newburgh; Allentown to Baltimore at Reading
      and Lancaster; Newport to New Haven at New London; Albany to
      Montpelier at Rutland; Meadville and Youngstown to Pittsburgh and
      Pittsburgh to Cleveland at Cranberry Township.
- [x] Legs renamed for the road they ride, among them Albany to Bridgeport
      (CT-8), Burlington to Albany (VT-22A), Boston to Hartford (I-90) and
      the Newburgh pieces of the Thruway.
- [x] Northeast stops list (`docs/stops/northeast.json`), 368 stops.
- [x] Tolls: the Pennsylvania Turnpike on the new Turnpike legs from its
      2026 schedule; the Gateway and Eastgate plazas and the Ohio Turnpike
      on the Cranberry Township legs; the Delaware Water Gap,
      Newburgh-Beacon and Chesapeake Bay bridges, charged the way they
      collect; Hampton on the roads into Portsmouth; the Garden State
      Parkway on Toms River to Vineland. Thruway fares on the Newburgh
      pieces are the old fare shared by Thruway miles, marked estimated.
- Two chains run longer than the legs they replaced, and they are right:
      Allentown to Baltimore by 16 miles and New York to Albany by 14 (the
      Thruway puts exit 17 at mile 60 and exit 24 at mile 148, before the
      Bronx). The old legs were short; do not shorten the chains.

### Mountain and Northwest roads (missing roads brief 3, November 23)

- [x] Aberdeen, Washington is a city, pinned where US 12 meets US 101,
      with the Port of Grays Harbor's Terminal 4, AGP's soybean meal
      export terminal, the Sierra Pacific sawmill, Olympic Gateway Plaza
      and the Westport cold store. It keeps only those sites.
- [x] 45 new legs between neighbours the map routed far around, routed by
      the truck router over the OpenStreetMap planet of 2026-11-16 and built
      with every layer, among them US 89 from Cedar City to Page, US 84 from
      Pagosa Springs to Santa Fe over Chama, US 50 over Monarch Pass, US 12
      over Lolo Pass, US 82 over Cloudcroft, US 287 into Lamar, US 85 and
      US 18 through Lusk, US 20 from Bend to Corvallis and US 97 from Bend to
      The Dalles. The detours that shrank most: Pagosa Springs to Santa Fe
      (435 miles to 153), Carlsbad to Van Horn (380 to 119) and Burlington
      to Lamar (375 to 119).
- [x] Seven long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: Astoria to Olympia at Longview, Roswell to
      Lubbock at Clovis, Denver to Albuquerque at Alamosa and Santa Fe,
      Trinidad to Pueblo at Walsenburg, Burlington to Denver at Limon,
      Billings to Cheyenne at Casper and Wheatland, and Eugene to
      Tri-Cities at The Dalles. Each chain is within 4 miles of its old leg.
      Their billboards moved onto the pieces by coordinate; the San Luis
      Valley boards on CO 17 (UFO Watchtower, Colorado Gators, Great Sand
      Dunes) came off, because US 285 does not pass them.
- [x] Re-routed onto their roads: Carlsbad to Odessa (US 285 by Pecos),
      Tri-Cities to Seattle, Corvallis to Eugene, Newberg to McMinnville,
      Portland to Salt Lake City, Salem to Albany, Glasgow to Wolf Point,
      Shelby to Havre, and Wenatchee to Everett, which now runs US 2 over
      Stevens Pass (123 miles, was 169 by Blewett Pass and I-90) instead of
      getting a second leg. Its Snoqualmie Falls billboard stays on the
      other I-90 legs. 23 legs renamed for the road they ride, among them
      Casper to Billings I-90 and McMinnville to Salem OR-99W, and their
      towns' roads read again.
- [x] Stops list `docs/stops/mountain-northwest.json`: the stops the
      region's legs already carried, plus 46 travel centers and state rest
      areas read from OpenStreetMap (18 with truck access read, 28 assumed),
      among them Love's Madras, Pilot Orla, Pilot Lolo, ONE9 Tucumcari and
      the Independence Rock, Mule Creek Junction and Kane Springs rest areas.

### Forks and the Olympic Peninsula loop (December 22)

Liam Erven asked on his 2026-12-20 stream why Forks, Washington was missing.
US-101 now runs all the way round the Olympic Peninsula.

- [x] Forks is a city, pinned on US-101 at Division Street. Two new US-101
      legs close the loop: Port Angeles to Forks (57 miles, by Lake
      Crescent and Sappho) and Forks to Aberdeen (108 miles, by the Hoh
      River, Kalaloch, Queets, Lake Quinault, Humptulips and Hoquiam).
      Both were routed by the truck router and keep its miles. A load from
      Port Angeles to Aberdeen now goes round by Forks, the shorter way.
- [x] Every layer was read for both legs: bends, USGS 3DEP grades, HPMS
      terrain, lanes, traffic and pavement, NBI bridge decks (19 of 23
      matched), counties, posted limits, water crossings, park and forest
      landmarks, and the towns on the road. Forks to Aberdeen crosses
      Clallam, Jefferson, Grays Harbor, Jefferson again and Grays Harbor.
      "Passing Lake Crescent." is spoken beside the lake, far enough from
      the park line before it to be heard at time compression.
- [x] Real freight in Forks and Port Angeles, which had none of its own.
      Forks: the Riverside Forest Products sawmill (ships lumber and bulk)
      and Forks Outfitters Thriftway. Port Angeles: Interfor's sawmill, the
      Port's Terminal 3 and log yard, a Safeway and a Walmart. McKinley
      Paper is left out; it has been idle since August 2024. Both cities
      are curated markets now, so no stand-in sites remain there.
- [x] No standing truck restriction on either leg. The Hoh River bridge
      has carried an oversize restriction since 2010, and in July 2026
      WSDOT put it under one-way work at 25 mph. Neither binds a legal
      load, so neither is modelled. The 12-foot width limit at Lake
      Crescent in 2005 was temporary.
- [x] No roadside billboards outside the towns. US-101 here is on
      Washington's scenic system (RCW 47.42.020 and 47.42.025), so both
      legs carry a sign ban span outside the city limits of Port Angeles,
      Forks, Hoquiam and Aberdeen, as the other Olympic Peninsula legs do.
- [x] Three Twilight billboards stand inside the Forks city limits on the
      Aberdeen side, in Orinks's own wording: the Forever Twilight in Forks
      Collection 1.9 miles before town, and, as a truck leaves for Aberdeen,
      Bella Swan's red pickup at the visitor center or the September
      festival. Those two share one slot: boards placed at one milepost take
      turns, and the trip's seed picks which one a trip hears. None stands
      on the Port Angeles side: its only legal stretch sits between the Sol
      Duc and Calawah crossings, too close to both to be heard.
- [x] Street chains reach two of the six sites: the Riverside sawmill in
      Forks and the Safeway in Port Angeles. The other four end at the
      highway. The nine Port Angeles stand-ins that were removed had three
      chains, so the map has one fewer chain than before.
- [ ] (Found along the way) Street chains for Interfor's sawmill and the
      Port's Terminal 3 in Port Angeles. The street-approach run refused
      both because their mapped objects fell outside the extract it was
      given; re-run it on a wider cut of the town. Forks Outfitters
      Thriftway sits on a stand-in endpoint, and Walmart's site type is
      outside the road-snap set, so neither gets a chain yet.
- [x] The street-approach tools keep the figures other passes measured
      (the street limit run, the brief 13 chain audit). The Forks run had
      erased them on 2026-12-22; they are restored as recorded. A run
      limited to a few towns still replaces the file's last-batch record
      with its own, as the endpoint and local-approach files already do.
- [ ] (Found along the way) A truck delivering into Forks from Aberdeen
      does not hear the Collection board: it stands 1.9 miles out, inside
      the last mile before the destination exit, where roadside lines wait
      out the countdown. Trucks passing through Forks hear it. The city
      limits leave no earlier legal place; hearing it on arrival needs a
      rule change for boards inside the destination town.
- [ ] (Found along the way) No fuel stop on either leg. Stores at Queets,
      Lake Crescent and Burnt Mountain show no diesel in OpenStreetMap, and
      the one Humptulips fuel point has no name. Add a stop when a source
      shows truck diesel.
- [ ] (Found along the way) SR-112 to Neah Bay, SR-113 to Clallam Bay and
      SR-110 to La Push were not surveyed. Look for real freight there
      before adding the roads.
- [ ] (Found along the way) The Riverside sawmill in Forks has its air
      permit (March 2026) and was hiring at the mill in October 2026, but no
      source gives its first day of production. Check it is running before
      the 2.0 stable release.
- [ ] (Found along the way) `reroute-enrich` and the layer tools after it
      drop a leg's top-level `terrain`, so the loader then refuses the
      leg. It was set by hand from HPMS here.
- [ ] (Found along the way) `local-geometry` lists `--city` in its usage
      but refuses it; it ran by province, and the rows for other towns
      were kept as they were.

### Upper Midwest and Northern Plains roads (missing roads brief 3, November 23)

- [x] 35 new legs between neighbours the map routed far around, in Iowa,
      Minnesota, Nebraska, the Dakotas and across into Wisconsin, Illinois,
      Missouri, Kansas and Wyoming, routed by the truck router over the
      OpenStreetMap planet of 2026-11-16 and built with every layer. No new
      cities. The detours that shrank most: Bemidji to St. Cloud (368 miles
      to 159), Aberdeen to Jamestown (348 to 104), Fort Dodge to Sioux City
      (322 to 118) and Burlington to Quincy (308 to 87).
- [x] Three long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: Hibbing to Minneapolis at Grand Rapids,
      Mankato to Rochester at Owatonna, Des Moines to Chicago at Aurora.
      The chains run 2, 6 and 6 miles over the old legs, because Owatonna
      and Aurora sit off the through road.
- [x] Re-routed onto their roads: Aberdeen to Pierre, Rapid City to Sioux
      Falls, Willmar to Watertown (US-12, 139 miles to 111) and Scottsbluff
      to Sidney (US-385, 87 to 81). Twelve legs renamed for the road they
      ride, and their towns' roads read again.
- [x] Upper Midwest and Northern Plains stops list
      (`docs/stops/upper-midwest-northern-plains.json`), 391 stops.
- [ ] (Found along the way) Coming into Aberdeen from Jamestown, the
      destination exit sits 0.8 miles out on US-281 inside town, where the
      road drops from 45 to 30 and then a 15 mph street; cruise is down to
      31 a mile before the exit, and the roll past the ramp's sign stops at
      15. The exit tests now start from the city's longest leg. Check where
      a destination exit belongs on a two-lane road into a town.
- [x] (Found along the way) The miles before a leg's first posted limit
      read that first posting, even inside the town the leg leaves
      (`posted_sample_at` takes the first sample for any mile before it,
      and the urban 55 applies only where a leg has no posting at all).
      440 of 1,624 US legs have no posting in their first 2 miles; on 314
      the first posting is 55 or more, and 222 of those have a bend advised
      25 or less in that stretch (counted at each leg's start only).
      Marshalltown to Ottumwa reads 65 through two 20 mph turns a quarter
      mile out of the yard: the keeper takes the truck to 42, "Sharp right,
      a quarter mile. Advise 20 miles per hour. Cruise paused for the
      bend." comes at mile 0.42 for a bend at 0.77, and cruise only coasts.
      A firm brake on the call makes it; a one-second brake rolls the
      truck. Fixed by the town-limit screen (2026-11-23) and the
      first-posting rule (`limit_gaps::first_posting_caps`, 2026-12-10).

### Alabama, Mississippi and South Carolina roads (missing roads brief 3, November 23)

- [x] Pascagoula and Beaufort are cities. Pascagoula has the Chevron
      refinery, Ingalls Shipbuilding, Omega Protein's Moss Point plant and
      the Walmart on Denny Avenue; Beaufort the Walmart and Lowe's on Robert
      Smalls Parkway and Norman USA's distribution centre in the Commerce
      Park. Each keeps only those sites.
- [x] 25 new legs between neighbours the map routed far around, routed by
      the truck router over the OpenStreetMap planet of 2026-11-16 and built
      with every layer. The detours that shrank most: Florence, Alabama to
      Jackson, Tennessee (284 miles to 116), Columbus to Grenada (248 to
      108) and Clarksdale to Stuttgart (216 to 95).
- [x] Jackson to Baton Rouge split at Hammond, where I-55 meets I-12; a
      save on the old leg resumes on the chain (183 miles against 175).
- [x] Re-routed: Columbus to Tupelo onto US 45, Tupelo to Memphis onto
      I-22 and I-269. Renamed for the road they ride: Dothan to Albany
      (GA-62), Dothan to Tallahassee (I-10), Florence to Tupelo (AL-24),
      Oxford to Memphis (US-78), Sumter to Florence (I-95).
- [x] Alabama, Mississippi and South Carolina stops list
      (`docs/stops/alabama-mississippi-south-carolina.json`), with 23 truck
      stops new to the map, among them Love's at Tuscumbia, Lucedale, Lake
      Village and Pine Bluff, Pilot at Rising Fawn and ONE9 at Wildwood on
      legs that had none.
- [x] Grenada to Oxford is labelled "I-55 / MS-7", as the Northeast did for
      Newport to New London: it starts with 20 miles of I-55 and 15 of MS 32
      before MS 7, so "Merge onto MS-7" was untrue for its first 35 miles.
      Heard: "Merge onto I-55 / MS-7 North toward Oxford, then 59 miles on it."
      osm-speed-limits now reads a combined label as an interstate only
      where its interstate runs, so the 30 and 20 posted into Oxford stay.
- [ ] (Found along the way) A leg labelled for an Interstate it rides for
      only part of its miles (Tacoma to Yakima, Newberg to Woodburn) loses
      real postings under 45 mph on its other miles and on the town streets
      at its ends: osm-speed-limits treats the whole leg as an interstate.
      HPMS traffic reads the label the same way (its own starts-with-"I-"
      test). Both are left for the fix thread on false open-road limits
      leaving town. Speed limits fixed (checked 2026-12-11): the Interstate
      floor holds only where the Interstate is in the corridor, so Newberg
      to Woodburn keeps its 25, 35 and 45 at both ends and Tacoma to Yakima
      its 30 and 40. HPMS traffic still reads the whole label.

### Texas and Louisiana roads (missing roads brief 3, November 23)

- [x] 61 new legs in Texas and Louisiana, routed by the truck router over
      the OpenStreetMap planet of 2026-11-16 and built with every layer,
      among them US 87 from Dumas to Raton, US 281 from Stephenville to
      Waco, US 190 from Killeen to Lampasas, US 277 from Del Rio to Ozona,
      US 59 from Houston to Victoria and the Indian Nation Turnpike from
      Paris to McAlester. Six new cities: Denton, Galveston, Freeport, Point
      Comfort, Port Fourchon and Venice, each pinned where a truck arrives.
- [x] Five legs retired for chains (decision 2), each with a
      `RETIRED_LEGS` entry: Dallas to St. Louis now rides Denton, Ardmore
      and the existing I-44 legs (713 miles against 720), Fort Worth to
      Oklahoma City, Wichita Falls to McKinney and Ardmore to Dallas go
      through Denton, McKinney to Waco through Dallas. Jacksboro to McKinney was not built: the road
      runs through Denton and the two legs there are shorter.
- [x] Re-routed onto their road: Houston to Lake Charles, Longview to
      Shreveport, Midland to Odessa, Lafayette to Baton Rouge and Lafayette
      to New Orleans. Renamed to the road they ride: thirteen legs, among
      them College Station to Houston TX-249 and McKinney to Fort Worth
      TX-121.
- [x] Tolls from the authorities' five-axle tables: Indian Nation Turnpike
      (estimated, 2024 table), LA 1 at Leeville, Chisholm Trail Parkway,
      Sam Rayburn Tollway, SH 249 and the Tomball and Sam Houston tollways
      (HCTRA's 2015 schedule, estimated), SH 45 Southeast.
- [x] Stops list `docs/stops/texas-louisiana.json`: 266 stops the region's
      legs carried, plus 76 read from OpenStreetMap (41 with truck access
      read, 35 assumed). QuikTrip stores are left out: the stop access
      rule screens them as convenience stations.
- [ ] (Found along the way) The South Central region: Galena and the Big
      Blue Whale billboards on the I-44 legs, and the Dallas to St. Louis
      chain legs (Oklahoma City to Tulsa, Tulsa to Joplin, Joplin to
      Springfield, Springfield to Rolla, Rolla to St. Louis, Oklahoma City to
      Ardmore) are not to be split again.

### Appalachia and Mid-South roads (missing roads brief 3, November 23)

- [x] Morehead City, Pinehurst and Reedville are cities, each keeping only
      the port, plants and stores read from the map for it.
- [x] 61 new legs between neighbours the map routed far around, routed by
      the truck router over the OpenStreetMap planet of 2026-11-16 and
      built with every layer.
- [x] Three long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: Johnson City to Pikeville at Kingsport,
      Asheville to Winston-Salem at Hickory, and Charleston to Richmond at
      Beckley, Staunton and Charlottesville.
- [x] Four legs re-routed onto the truck router's road (Knoxville to
      Atlanta, Charlotte to Greensboro, Charlotte to Knoxville, Paducah to
      Clarksville) and seven renamed for the road they ride.
- [x] Appalachia and Mid-South stops list
      (`docs/stops/appalachia-mid-south.json`).
- [x] The routing truck weighs 80,000 lb exactly; at 3 kg over, every
      bridge posted at 40 short tons refused it.
- Hazard to Morehead is not built: KY 205 is posted at 62,000 lb in
      Kentucky's truck weight classes.
- Bristol to Hickory rides US 421 over Holston and Iron Mountain (The
      Snake, a 46 ft switchback at mile 24.7) and stays: checked 2026-11-23,
      OpenStreetMap has no maxlength, maxweight or truck ban on its ways
      (hgv=destination only on King Street in Boone, which the leg does not
      ride), and TDOT's restrictions page and its one curve-road length
      limit (30 ft on US 129, The Dragon, 2014) do not name US 421. The next
      legal roads run 126 miles (via Elizabethton and Mountain City) and
      142 (I-26 and US 19E) against 102. If TDOT or NCDOT posts a truck
      length limit there, the leg comes out.

### South Central roads (missing roads brief 3, November 23)

- [x] Sikeston, Missouri is a city on I-55 at US 60, keeping only the
      warehouse, plant and store read from the map for it.
- [x] 50 new legs between Oklahoma, Kansas, Missouri and Arkansas towns the
      map routed far around, five of them from Sikeston, routed by the truck
      router over the OpenStreetMap planet of 2026-11-16 and built with
      every layer. The detours that shrank most: Boise City to Raton (523
      miles to 126), Garden City to Lamar (444 to 100) and Coffeyville to
      Lawrence (400 to 148).
- [x] Six long legs split at a city they pass, with saves on the old leg
      resuming on the pieces: Altus to Wichita Falls at Vernon, El Dorado to
      Monroe at Ruston, Garden City to Amarillo at Liberal, Stratford and
      Dumas, Dodge City to Salina at Great Bend, Poplar Bluff to Cape
      Girardeau at Sikeston, and Little Rock to Oklahoma City at Henryetta.
- [x] Legs renamed for the road they ride, among them Tulsa to Muskogee
      (OK-351), Enid to Wichita (I-35), Lawrence to Kansas City (the Kansas
      Turnpike) and Jonesboro to Little Rock (US-63); Dodge City to Hays
      re-routed onto US 183 (116 miles to 105).
- [x] South Central stops list (`docs/stops/south-central.json`), 426
      stops. QuikTrip and Buc-ee's are left out of it.
- [x] Tolls: the Turner, Chickasaw, Cimarron, Indian Nation, Will Rogers
      and Muskogee turnpikes on the legs that ride them, from the Oklahoma
      Turnpike Authority's 2024 rates (marked estimated), and the Kansas
      Turnpike from the per-mile rate the map already uses.
- Dodge City to Salina runs 15 miles shorter over Great Bend than the leg
      it replaced (182 to 167): the old leg went north to I-70. The
      chain is right.

### Roadhouse radio for 2.0 (November 25)

- [x] The Roadhouse airs hiring ads for fifteen carriers (Northstar, Prairie
      Link, Summit Value, Great Lakes Training, Winterset, Double Springs,
      Open Hearth, Longspur, Great Shield, Chehalis, Tehachapi, Lone Mesa,
      Androscoggin, Chatanika and Olentangy Valley). The country, classic
      rock, gospel, Tejano, blues and jazz stations carry them beside their
      own ads; Meridian stays off the Roadhouse.
- [x] New Roadhouse host breaks and legal ID, two spoken liners
      (`id_roadhouse_09`, `_10`) and the sung Coast to Coast ID (`_08`). The
      clips are kept in `assets/radio-2.0/pack-overlay/` as the source of
      the music pack rebuild (`music-9f4c05a1.pak`).
- [x] Sleeper Berth, a 13.8 second loop, plays while the player sleeps
      through a co-driver's shift and stops on waking; riding along is
      unchanged (2026-11-28). The clip is `music/sleeper_berth` in the
      pinned pack, `music-9782a9ba.pak` (442 entries), and in no repo
      folder.
- [x] A test holds every host, ID and ad duration in the tables to its clip
      in `music.pak` within 0.25 s, since the break timer reads the table.

### Canadian radio stations (November 27)

- [x] Canada is on the radio directory. `data/radio_imported_canada.json`
      holds 574 Canadian stations, built by `cargo tools
      import-canada-stations` from a Radio Browser snapshot (stream
      addresses only, never fetched by the game) joined to ISED's
      Broadcasting Database (export of 2026-11-24). A station is matched by
      the call sign in its name or CBC stream mount (692 directory rows), or
      by the one dial position in its name plus its province when exactly
      one operating main transmitter there matches (10 rows; a name that
      writes a call sign ISED does not list must also name the
      transmitter's community). An AM record whose first site is zero
      (CJAD, CHIN, CFTR) is read at its second site. Rows that
      contradict ISED on province (6) or frequency (8) are left out.
      Position, frequency and community are read from ISED; range is
      derived from licensed ERP through the US tier's table, AM a flat 25
      miles. One row per station, at its main transmitter. 117 of the
      map's 150 Canadian cities have a Canadian station in range
      (`tests/it/radio_canada.rs` holds a floor of 114).
- [x] Suggest a station asks for the state or province; the site takes
      the ten provinces and three territories and Newfoundland's VO call
      signs, and places a Canadian suggestion from a checked-in ISED table
      written by `import-canada-stations --transmitters`.
- [ ] (Found along the way) 33 Canadian map cities have no Canadian
      station in range: Ashern, Cache Creek, Carmacks, Dawson Creek, Dease
      Lake, Fort Nelson, Fort Providence, Fort St. John, Golden, Grand
      Rapids, Haines Junction, Hay River, Hearst, High Level, Hope, Ignace,
      Jasper, Kitimat, Longlac, Marathon, McBride, Meziadin Junction,
      Osoyoos, Prince Rupert, Princeton, Revelstoke, Smithers, Stewart,
      Thompson, Valemount, Vanderhoof, Wandering River and Watson Lake.
      Several have a local station whose directory name carries no call
      sign, and rebroadcasters would cover others.
- [ ] (Found along the way) Streams that refuse listeners outside Canada
      stay off the dial: Corus (`leanstream.co`, HTTP 404 or 500 from the
      US) and Cogeco (StreamTheWorld, HTTP 426), 33 stations,
      Toronto's Q107 and The Edge, Vancouver's CFOX and Rock 101, Calgary's
      Country 105 and Montréal's CKOI among them.
- [x] (Found along the way) Canadian directory names reached the dial in
      the editor's shape ("CHBM "Boom 97.3" Toronto, ON", the province
      code read as the word "on", every rebroadcaster). A station is now
      named by its quoted brand, with the dial position added when the
      brand has none, or else by what is left once the call sign, editor's
      notes, province and rebroadcasters come off ("News Talk 1010
      Toronto"). Sixty-five names the rule cannot derive are set by hand
      in `data/radio_imported_canada_overrides.json`;
      `import-canada-stations --names FILE` writes the review table.
- [x] (Found along the way) 85 Canadian stations whose streams are on a
      port other than 80 or 443 could not be checked from a cloud session
      (its proxy refuses those ports). Swept from a Windows desktop on
      November 27 instead: all 570 Canadian streams answered (439 audio,
      131 playlists). `check-radio-streams` now passes its OpenSSL cipher
      string only to an OpenSSL curl, since Windows' Schannel curl refused
      it and failed every HTTPS probe.

### The Sticky 89.9, an optional pack (November 30)

- [x] The Sticky 89.9 (WSTK, catalog id `wstk-sticky`, host `sticky`,
      playlist `rap`), a nationwide rap station hosted by Tasha V, plays
      from its own pack, `radio-rap.pak`: 34 songs, 8 host breaks and 7
      IDs (62,431,838 bytes, SHA-256 `4e54e204...`). The pack is
      downloaded into the player's data folder and never shipped in a
      release archive. The clips, their kinds and durations come from
      `assets/radio-rap/tracks.json`; `cargo tools pack-radio-rap` builds
      the pack from it, and the release build verifies the pinned copy and
      refuses an archive that carries it. Optional packs are a table
      (`assets_pack::OPTIONAL_PACKS`: name, prefix, pin), so another can
      join.
- [x] Breaks follow the hosted stations' pattern. The format has no ads,
      so the ad slots fall back to a host break: host, ID, host, host, ID,
      host. No other station can reach the pack's host breaks or IDs.
- [x] The download is one state machine (`ff_core::radio_rap::install`,
      `RapPack::next`) with a transition table. The update asks once
      before it restarts; the download runs after the restart. Settings,
      Audio has a row that adds or removes the station and reads its
      state. A wrong digest, a dropped connection or a full disk leaves the
      installed copy alone. The agent server's `status` reports the pack,
      and `scenario` stages one from a local file (`rap_pack`).
- [x] With no pack, or a clip that will not read, the station is off the
      dial and a favorite or last station falls back; a clip that goes
      missing mid-drive is skipped.
- [x] (Found along the way) Publish the pack at its pinned address before
      the branch merges, or release builds fail at the verify step.
      Published 2026-11-30. On 2026-12-11 every pack the branch pins (the
      two music packs, nine station packs, The Sticky and Channel 3000)
      downloaded at its pinned address with its pinned size and SHA-256.
- [ ] (Found along the way) The manifest marks 17 of the 34 songs
      explicit, and nothing in the game reads the mark; no station handles
      explicit songs today.
- [ ] (Owner, 2026-11-30) Move every station into its own pack, splitting
      `music.pak` by format, in a later change. Under way: see Station
      packs below.

### Station packs, the list and the radio rule (December 1)

- [x] Ten station packs in one table (`ff_core::radio_packs`): the
      Roadhouse, Country, Classic Rock, Blues, Jazz, Oldies, Gospel,
      Tejano, Synthwave and Rap, each with its stations, playlists and the
      clips it holds, derived from the station tables (counts match the
      measured split). A pack is either still in `music.pak` or a pinned
      download; today only Rap is a download. A `music/` clip of a
      downloaded pack reads from that pack's slot and never falls through
      to `music.pak`.
- [x] One install machine per pack (`radio_packs::install::PackState`,
      one `next`, a transition table) with a FIFO queue, so packs download
      one at a time, and an update that keeps the old copy playing until
      the new one is verified. The choice is saved per pack
      (`radio_pack_choices`; The Sticky keeps `radio_rap_pack`). One
      service runs them all, with a test server override, offline
      sandboxes, and a two-second shutdown bound.
- [x] Settings, Audio, Radio stations: one row per downloadable pack, and
      Download all first when the list has two or more. Results are spoken
      once no drive is running; a launch download or an update says
      nothing.
- [x] A downloaded pack's stations are off the dial without it, and come
      and go mid-drive as the pack does. Without its pack the Roadhouse
      stays on the dial only with Synthesized music or streamer-safe mode, and
      plays synthesized music; the Night Line leaves with the pack.
- [x] A lost station goes to the strongest receivable terrestrial
      station, then The Eagle, then the synthesized Roadhouse; Synthesized
      music and streamer-safe mode go to the Roadhouse. A terrestrial landing
      that will not open goes straight to The Eagle.
- [x] The agent server's `status` reports every pack, and `scenario`
      stages any pack installed, absent or from a file (`radio_packs`).
- [x] Brief 2 (December 1): `cargo tools split-music-pack` cut the 2.0
      music pack into a 41 MB `music.pak` (menus, sleeper berth, ads, the
      eight songs the menus borrow) and nine station packs, entries copied
      byte for byte; all ten packs are pinned downloads. A message at the
      first start without the stations says where to add them. Release
      builds check each pack's published size, `verify-radio-packs` checks
      digests and clips nightly, and a source checkout plays packs fetched
      into `assets/` (`fetch-radio-packs`). A player updating from an older
      alpha downloads the whole archive once, for the new `music.pak`.
- [x] (Found along the way) Channel 3000 as a download in the same list:
      the eleventh station pack, `channel3000.pak` (114 MB), last in
      Settings, Audio, Radio stations. 87.7 is on the dial only while the
      pack is installed, and builds no longer carry it. A copy an older
      build left beside the game is moved into the packs folder when it
      matches the pin.
- [ ] (Found along the way) Resume a cut-off download instead of starting
      it again.

### Radio app usability (December 22, Liam Erven's stream)

Liam Erven found the radio awkward on his December 20 stream, about 1:44
into it. The audit drove twelve tasks through the agent server near
Chicago and Aberdeen, Washington. The measured table is in the build
report (`liam-stream-feedback/report-e.md` in the project files).

- [x] Search lists stations in range in dial order, so a local station
      comes before the web streams that are in range everywhere. Before,
      "country" near Chicago gave 25 web streams on page 1, and the
      terrestrial WBEZ came fourth of four.
- [x] Shift+M (the "Radio app" control, no controller default) opens the
      Radio app at the wheel, and Escape returns to driving. It is also in
      Driving commands under Radio and CB. Before, the round trip took nine
      presses through the Status menu and Driver apps.
- [x] The app's front page leads with the favorite row, Favorites, Search
      stations, Local stations, Browse by category and Stations in range.
      The streamer-safe, music source and playlists folder lines follow.
- [x] Stations in range pages 25 at a time; it was one list of 3,862 rows
      near Chicago.
- [x] A plain tune that crosses into another dial category names it
      first, as a category jump does. A station saved as a favorite during
      a sweep keeps its old category for that sweep, so the next press
      names nothing. A category holding one station on the sweep is not
      named, so streamer-safe's two-station dial and a lone favorite tune
      with the plain line.
- [x] The favorites list drops "favorite" from each row. Coming back from
      search results says the field and its text, not the whole field
      instruction.
- [x] The radio help stopped naming the Tab radio screen removed in 1.9.7,
      and the Status menu help stopped listing a Radio report.
- [ ] (Found along the way) Save or remove a favorite from a list row
      without tuning it first. The game's menus have no second action on a
      row yet, so this waits for one.
- [ ] (Found along the way) Keep the last radio search for the next visit
      to the search field.
- [ ] (Found along the way) The imported catalog lists some stations
      twice under one name. KBRD appears twice near Aberdeen, Washington,
      as two rows that read the same. Merge the duplicates in the import.
- [ ] (Found along the way) Controller: no button for the Radio app or
      for removing a favorite, and search needs a keyboard. The pad
      reaches both through Driving commands.
- [ ] (Found along the way) A stream that fails twice stays off the dial
      until the next session (owner rule, 2026-08-22). Decide whether a
      player's own pick from search may try it again.

### Winter cab, wipers and ice roads (designed November 22)

The owner asked for heat and air that do something (frost with the heat
off in the cold), windshield wipers, and trucks for Alaska ice and frozen
lakes, on Canada's roads too (2026-11-22). The design is
`docs/winter-cab-design.md`; it builds on the July wiper notes in
`docs/weather-wiper-audio-notes.md`. Six steps, each its own PR. Only the
first is wanted before the first alpha; the rest follow as alpha updates,
before 2.0 goes stable. Five questions for the owner are at the end of the
design, each with the director's pick.

- [x] Step 1, before the alpha: real winter temperatures for Alaska and
      Canada. Alaska, Yukon and British Columbia borrowed the Pacific
      Northwest's climate, so the coldest moment of the year in Fairbanks
      or Deadhorse was about minus 3 Celsius; the prairies borrowed
      Missouri's. Built 2026-11-22: fifteen climate rows apart from the
      freight regions (`data/climate.rs`), each derived from a named
      station's 1991 to 2020 normals (NOAA for Alaska, Environment and
      Climate Change Canada for Canada), with a test that each row's
      January and July means land within 1 °C of the station's. The BC
      coast, southern Ontario and the Thunder Bay to North Bay belt keep
      a lower-48 row that the normals match within 2 °C. Simulated weather
      only: a live reading still decides the temperature.
- [ ] (Found along the way) Cattle have heat stress and no cold stress, so
      a January load to Fairbanks at minus 30 costs them nothing. Wind
      chill on an open livestock trailer is the real risk.
- [x] (Found along the way) The route forecast at the shipper names the
      freight region, so an Alaska or Yukon route is read as "pacific
      northwest". Name the place instead. Done 2026-12-11: the simulated
      forecast names each state, province or territory in route order.
      Neighbours with the same weather share one part, and at most four
      parts are spoken.
- [x] (Found along the way) The simulated day's warmest hour is 3 PM on
      the career clock, which is Eastern time, so out west and in Alaska
      the afternoon peak lands near 11 AM and the coldest hour near
      midnight local. Read the hour in the place's own time zone. Done
      2026-12-11: the drive, the Weather app, the route forecast and the
      cattle dock read the place's own clock. Fairbanks, Seattle,
      Whitehorse and Chicago peak at 3 PM local. Live weather is
      unchanged.
- [ ] (Found along the way) A climate line is a step: driving from
      Whitehorse toward Watson Lake on a January morning, the temperature
      fell from -13 to -16 Celsius within a minute at the line between the
      two rows.
      Blend across a few miles of each line.
- [x] (Found along the way) A drive staged by the agent server's
      `start_at` read the temperature for the career's own hour of day,
      not the staged hour. Fixed 2026-11-22: the weather's clock moves to
      the staged hour with the trip's.
- [ ] (Found along the way) Terrace, BC reads January -3.3 against its
      row's -7.8 (Prince George). The Skeena valley is milder than the
      rest of the north-central interior; a row of its own if Terrace
      gets freight.
- [x] Step 2: the windshield and wipers. One clarity state; rain and wet
      snow lower it, wipers (off, intermittent, low, high on one key)
      restore it; a glass that is not clear blurs the lane sound and, if
      the owner agrees, shortens sight as fog does. A driving assistance
      row runs the wipers for a driver who wants help.
- [x] Step 3: frost, fog and the heat. Frost below freezing (accelerated below 0 °F) and cold-wet interior fog below 10 °C lower clarity and speak onset/clear cues gated by driving speech verbosity; Heat (window up) clears frost, Heat or AC clears fog, wipers clear exterior wet only, parked cold starts begin frosted, and Automatic climate clears it on All assists.
- [ ] Step 4: resting in the cold. A rest in the truck in hard cold or
      heat idles the engine and the fuel is charged, said once at waking.
      A winter package upgrade (block heater, bunk heater, heated glass).
      The two northern catalog trucks are not for 2.0 (owner, 2026-12-09).
- [x] Live weather for Canada (2026-11-27). Canadian road miles and
      cities read current conditions and weather alerts from Environment
      and Climate Change Canada's MSC GeoMet service (api.weather.gc.ca,
      free, no key; `sim/real_weather_canada.rs` and
      `sim/real_weather_alerts_canada.rs`). The state the road is in picks
      the service (`WeatherService`, `Trip::live_weather_service`); the
      National Weather Service path is unchanged for the United States and
      Alaska. A site with no present-weather sensor is walked past for the
      next one within 60 miles (assumed); with none, the nearest site's
      hourly forecast for the hour stands in, logged as derived. Crossing
      the border changes service without dropping to simulated weather.
- [x] Canadian live weather reads the real weather stations
      (2026-11-27). The station list (`swob-stations`, 938 stations) is read
      once a session; a point reads its nearest stations' newest
      observations (`swob-realtime`), at most three within 60 miles, else
      the single nearest. The sky comes from a present weather code
      (decoded from section 6.5.7 of the SWOB-ML guide, read), then the city
      page text, then the gauge (adds precipitation, never removes it; heavy
      rain at 7.6 mm an hour, read from the AMS Glossary, MANOBS not
      checked), then cloud amount, then the hourly forecast. A gauge below
      freezing gives freezing rain only when Environment Canada says so.
      Measurements come from the nearest fresh station; visibility, when
      it measures none, from the station that gave the code.
      The Weather app names the station and its distance, and gives wind
      direction, gusts, visibility, snow on the ground and, in Canada, the
      forecast ahead; the US report gets the same lines from fields the
      Weather Service already sent. The agent server's status reports the
      station and how the sky was decided.
- [x] (Found along the way) The Canadian city page carried no measured
      visibility on 2026-11-27, so Canadian fog was judged from the
      condition words alone. The real stations now supply visibility where
      they measure it (airports mostly); elsewhere the words still decide.
- [ ] (Found along the way) Measured visibility and gusts only feed the
      Weather app; the sky condition alone still sets the drive's
      visibility and wind strength, in both countries. Let the readings
      change the drive.
- [x] (Found along the way) Simulated weather's conditions line speaks
      metric visibility unrounded ("visibility 2.41402 kilometers"), a
      figure pinned from the Python port; round it like the Weather app's
      Visibility line. Done 2026-12-11: it is rounded the same way as the
      Weather app's line ("visibility 2.4 kilometers").
- [ ] (Found along the way) The imperial conditions line says "visibility
      1 miles" in a thunderstorm. It was left byte for byte, as pinned from
      the Python port.
- [ ] (Found along the way) Cloud layer codes 35 to 39 appear at Toronto
      Pearson and are not in the SWOB guide's table 6.5.15; they are
      ignored, so that station's cloud amount never decides the sky.
- [ ] (Found along the way) A Canadian alert is spoken by its English
      product name in title case; its own short name
      (`alert_short_name_en`) is unused.
- [x] Live weather rides out a passing network fault (Liam Erven's
      stream, 2026-12-20: "The latest live weather check failed" near the
      border, live again five minutes later). A check is a chain of
      requests (three to five for the Weather Service at a new place, up
      to eleven for Environment Canada), and one failed link could fail
      it. Now a
      timeout, a dropped connection, 408, 429 or a 5xx is asked again up
      to three times, 2 and 5 seconds apart, inside a 30 second budget per
      check (measured 2026-12-22: every link answered in under a second).
      A `Retry-After` up to 10 seconds is waited out; a longer one ends the
      check and delays the next one, capped at 15 minutes. A 400 or 404 is
      never asked again. Where a place's checks stand is one enum
      (`sim/real_weather/check_state.rs`), reported by the agent server's
      status as `weather_check`. The failure line is still said once per
      outage, and only after the retries. After a cell change or the
      border, the held reading's age stays in the Weather app instead of
      "unavailable".
- [x] (Found along the way, agent drive 2026-12-22) Southbound from
      Abbotsford, the first Washington weather cell asked the Weather
      Service about 49.0097, -122.3280, a point in British Columbia, and
      every check there answered 404 until the next cell. The bake starts
      a state at the first route point past the line (0.7 miles north of
      the border here; 0.3 miles south of it northbound). A straddling
      cell's weather point now sits 2 miles into its state (assumed,
      `STATE_LINE_MARGIN_MI`).
- [ ] (Found along the way) The baked state change on the Sumas to
      Huntingdon legs sits 0.3 to 0.7 miles off the 49th parallel, and the
      route crosses near -122.34 rather than at the port (-122.265). Check
      the crossing's geometry and where the bake puts state lines.
- [ ] (Found along the way) Each drive builds its own live weather
      provider, so the first check of every trip starts cold (the NWS
      point and station lookups, the Canadian site search), and the
      reading the city screen warmed is not shared with the drive.
- [ ] (Found along the way) The NWS weather alert feed is read without
      the retry the observation checks now have; a failed alert read waits
      for the next cycle.
- [ ] Headlights as a control, on the same clarity model (July notes).

### Personal conveyance and duty-purpose correction

Regulatory baseline: [FMCSA personal-conveyance guidance](https://www.fmcsa.dot.gov/regulations/hours-service/personal-conveyance)
and [FMCSA ELD recording guidance](https://www.fmcsa.dot.gov/hours-service/elds/if-driver-permitted-use-commercial-motor-vehicle-cmv-personal-reasons-how-must).

- [x] **Commercial bobtail duty corrected in 1.9.** Driving empty to another
      city's dispatch board records driving/on-duty repositioning. Bobtail
      still means a tractor without a trailer; deadhead with an empty trailer
      remains a separate physical configuration.
- [x] **Relaxed hours-of-service default, safe-parking grace, and bureaucracy scope cut.**
      New installs default to `Relaxed` hours of service (`hos_mode = "relaxed"`,
      `hos_planning_hints` on, and `Road hazards` split out to its own setting
      defaulting to `Normal` while migrating legacy `relaxed` HOS profiles to
      `Rare`), enforcing daily driving limits and the 30-minute break without a
      14-hour shift window or 70-hour weekly cycle cap. `SafeParkingGrace`
      (`sim/hos/safe_parking.rs`) grants automatic post-unload grace when
      receiver unloading puts the driver out of hours, ending on rest,
      commercial dispatch, or passing a sleep-capable stop. Explicit scope cut
      for unbuilt ELD/DOT bureaucracy: no personal-conveyance ELD menus or
      officer audits, daily log certifications, carrier log-edit prompts,
      paper-log ELD malfunction days, extra DOT/MC filing waits, CDL
      reinstatement fees/paperwork, written multiple-choice endorsement exams,
      or billing training courses against the 14-hour clock.
- [x] **Destination requests and off-duty personal road trips.**
      Any driver can pick a reachable city on the terminal as a
      `DestinationRequest` (`DestinationGoalState`, boosted via `FitReason::TowardDestination`
      and `"This load works you toward <City>."` / `"This load takes you to <City>."`
      notes) and take 1–3 days off on arrival (`TimeOffState`; two or more days
      complete the 34-hour or 36-hour restart). Leased and own-authority
      owner-operators also unlock `Browse by region` on `BobtailDestState` plus
      `Personal road trip (off duty)` (`PersonalTravelState`: no deadline, no
      hours of service spent or earned, open scales still apply; the dispatch
      board, on-duty empty moves and another road trip wait until a sleep or
      time off in town; `PERSONAL_ROAD_TRIP_MAX_MILES` caps a trip at 600
      route miles, derived from the 11-hour driving limit at 55 mph, so the
      truck cannot cross the map off the clock; under Canadian rules the
      first 75 km are personal use and the rest of the trip is driving time
      on the driver's hours, `PersonalTravelState::RoadTripOnHours`, READ from
      SOR/2005-313 s.2),
      with no ELD toggles or logbook paperwork. Board rows drop the destination
      note when every row shares it or the recommendation already says it.
- [ ] **A multi-day course ends at 4 PM on its last class day.** Course
      fatigue scores the last class day as 8 AM to 4 PM local, but the
      clock still moves ahead a flat course length: the 24-hour course
      started at 9 PM ends at 9 PM the next day, not at 4 PM. End the clock
      at 4 PM local on the last class day.

### Signalling a street turn

Deferred out of 1.9 (owner call 2026-08-10) rather than bolting a blinker
onto exit signalling.

- [ ] **A blinker for surface-street maneuvers.** X signals an announced
      highway exit and starts the blinker; nothing signals a street
      corner. The map is not the blocker -- baked tier-1
      maneuvers already carry direction and distance, which is what feeds
      the `events/turn_left` and `turn_right` earcons. What is missing is
      the turn as a continuous act. `LaneKeeping` has carried a heading
      since 2026-09-18, which closes the gap that killed the quick-time
      turn in July. Still needs a held tick that self-cancels at the corner and a
      rule about signalling before one, alongside whatever turn geometry
      the surface-intersection work (1.9, `docs/surface-roads-plan.md`
      phase 4) leaves behind. The self-cancel half of that now exists:
      `_update_steering_lane_cue` holds a cue on the audio clock's dead
      man's switch and ends it with a centred, quieter
      `vehicle/turn_signal_off`, the stalk clicking back (2026-09-29).
      Borrow it rather than building a second one.
- [ ] **Delete the orphan `vehicle/lane_drift` in the same change.** It is
      dead because the edge ladder took its job. (`vehicle/turn_signal`, the
      other asset this bullet once named, has been wired since 2026-09-10.)

### Street traffic controls

The street signals and signs baked for 1.9, and road stops' streets, are
switched off for the 1.9 release (`fix/street-lights-live`,
`STREET_CONTROLS_IN_PLAY` and `STOP_STREETS_IN_PLAY`). Both flags are still
false on the audited 2.0 head; the timing work is
parked on `feat/street-lights-2-0`. Detail in
[September 24](#september-24-realistic-interstate-exit).

- [ ] **Turn street traffic controls back on.** Lights and signs on the
      approach chains play again in the first 2.0 nightly, under the
      Facility streets setting, with the timing items below still open
      (owner, 2026-10-26; streets slice 1).
- [ ] **Turn road stops' streets back on.** The ramp terminals are
      re-baked both ways (`osm-exits`, 14,548 of 19,109 exits; I-20 exit
      307 at Baird now ends both ways). Still to do: the stop approaches
      and facility exit chains from the same OSM set, so the Love's at
      Baird gets its westbound street chain. Until then about 30 arrivals
      whose nearest exit is new to the map (Abilene from the east now takes
      exit 290, Loop 322) end at the gate instead of on their streets.
- [ ] **The light speech.** Approach, change and bar lines on the event
      channel: brief, no line that repeats what the driver knows.
- [ ] **Check the timing against the Signal Timing Manual 2nd ed. (NCHRP
      812).** Its text could not be fetched; the cycle, splits and band
      come from FHWA-HOP-08-024 and TTI 0-6402-P1 (PR #232).

### December 22 career menus and road noise (Liam Erven's stream)

Liam Erven streamed Freight Fate on 2026-12-20. Two of the six items the
owner listed from it on 2026-12-22 are here.

- [x] A new career picks its country first. Home country lists the United
      States and Canada. The United States keeps the region list, with
      Alaska on its own row. Canada lists one row per province or
      territory with a home city, and each row's help says which it is.
      The old groups (Atlantic provinces, Saskatchewan and Manitoba, Yukon
      and Northwest Territories) are gone. Inside a province the city row
      is the city name alone. Destination request and Drive empty list the
      same province rows, with no country step.
- [x] Road noise, the steady `vehicle/road` loop, has its own volume,
      "Road noise volume" (default 80 percent). It rode Gameplay cues
      before; an older settings file starts it at that player's Gameplay
      cues level, so no mix moves. It never ducks under speech, and the
      closed window still muffles it. Learn game sounds has a "Road noise"
      entry before "Where you sit in the lane". The Gameplay cues and
      Engine sounds help name what those rows really move, the window wind
      included.
- [ ] (Found along the way) Newfoundland and Labrador and Nunavut have no
      home city, because no carrier hires there; Canada's row counts 9
      provinces and 2 territories. Recorded, not a fault.
- [ ] (Found along the way) Steady textures a new player hears have no
      Learn game sounds entry: the turbo, the rear axle's whine, the grate deck
      hum, the concrete bridge deck and the distant freeway traffic. The catalog leaves them out as
      "texture, not a decision". The stream showed players look a steady
      sound up by name; the owner decides whether they get entries.
- [ ] (Found along the way) Road surface volume also moves the hollow
      concrete bridge deck, which its help leaves out.

### Found along the way in 1.9, moved to 2.0

Open work found during the 1.9 gate that does not cost the drive, moved
here 2026-09-25. Details stay in the linked dated sections.

- [x] A lane change is called a sideswipe when a vehicle in the new lane is
      anywhere within a third of a mile ahead, not only alongside. Contact
      needs a vehicle alongside (owner, 2026-12-09). Fixed 2026-12-09
      ([September 24](#september-24-realistic-interstate-exit)).
- [ ] Price curve signs by the MUTCD's ball-bank criteria, once the bake's
      minimum radii are re-measured
      ([September 24](#september-24-realistic-interstate-exit)).
- [ ] Catch an axle over while the gross is legal: needs load placement and
      an axle check at the scale house
      ([September 19](#september-19-keyless-public-data-sources-surveyed)).
- [ ] Street controls on the way out: a departure chain drops the signals
      and signs, which face the inbound truck (PR #232).

### Lanes and maneuvering

[Read this section in the detailed roadmap](docs/roadmap-details.md#lanes-and-maneuvering).

### Maneuvers, enforcement, and the working day

[Read this section in the detailed roadmap](docs/roadmap-details.md#maneuvers-enforcement-and-the-working-day).

- [x] **Suspended and disqualified CDL guidance.** Landed in
      [PR #259](https://github.com/Orinks/Freight-Fate/pull/259): the terminal
      points to the status-specific wait-out action and days remaining;
      lifetime disqualification has no driving objective. Owner-operator
      bobtail starts are refused, including from an already-open destination
      menu. Targeted `states_city.rs` tests pass in the audited head's CI.
- [x] **A CDL pulled mid-drive ends the run.** Merged in
      [PR #261](https://github.com/Orinks/Freight-Fate/pull/261): the
      fatigue-runoff/work-zone-strike stop path, loaded-departure and
      saved-trip backstops, and truthful dispatch-trust/relief-driver text.
- [x] **Remaining location and pickup wording.** Merged in
      [PR #256](https://github.com/Orinks/Freight-Fate/pull/256): the
      felony-stop location, the article in The Dalles freight-market text,
      and pickup-manual wording.

### Career, dispatch, and business

[Read this section in the detailed roadmap](docs/roadmap-details.md#career-dispatch-and-business).

- [x] **Offline call dispatch groundwork.** A stopped driver can send a
      structured delay, hours, road, truck or load request and receive an
      immediate trip-specific local answer.
- [ ] (Found along the way) **Call Dispatch timing is lower-48 timing
      everywhere.** The delay answer assumes 50 mph to the destination, and
      an authorized roadside repair always takes the 1.5-hour mobile-mechanic
      wait. Neither holds on the Dalton Highway or other remote Alaska and
      Canadian roads, where a callout takes far longer; scale both by road
      and remoteness.
- [x] (Found along the way) **A 1.9 career copied into 2.0 can carry a
      home terminal its carrier does not run.** Shipped as the carry-over
      (`models::carryover::Carryover`: native, settled, carrier choice due,
      saved as `carryover`). The copy takes the home from the first
      delivery's city when the save has one (written to `home_city`), else
      the truck's city (left blank), and never borrows another carrier's
      terminal. A copied driver whose carrier is not national in 2.0 (today
      Prairie Link alone) gets a one-time, no-fault "Choose a carrier" row in
      place of the dispatch board once no load is in hand: stay (moving home
      to the nearest terminal when out of range) or take any carrier hiring
      where they live. Nothing on the driving record moves. Careers an
      earlier 2.0 build copied take the same path once on load (R1 review,
      2026-11-22; built 2026-11-25).
- [ ] (Found along the way) **Ask carried careers where they live.** 1.9
      never saved the home city, and the first delivery's city is only a
      good guess. Once home time lands, ask a carried career once.
- [ ] (Found along the way) **The same no-fault choice for any carrier 2.0
      later retires or shrinks.** A `CarrierReshaped` event on `Carryover`
      would offer the same "Choose a carrier" menu to every driver whose
      carrier stops running where they live.
- [ ] (Found along the way) **Employment is an implicit state machine.**
      `carrier_key`, `carrier_name`, `business_status`,
      `sufferance_carrier_key` and `let_go_by` move together across hiring,
      being let go, applying and own authority. Make it one `Employment`
      enum in `ff-core` (hired, on sufferance, unassigned, own authority)
      with one `next(event)` and a transition table, reported by the agent
      server's `status` (R1 review, 2026-11-22).
      `BusinessStage` (below) now covers the ownership ladder; Employment
      should sit beside it, not inside it. `Carryover` (above) sits beside
      both and only records whether a carried career still owes a choice.
- [x] **The buy-in buys a tractor the driver chooses, at its price.** The
      flat 35,000 dollar buy-in handed over whatever dispatch had assigned,
      and first pick of the yard comes at level 17, so every driver up the
      ladder bought a 176,000 to 216,000 dollar flagship for 35,000. The
      buy-in now lists every priced sleeper, cheapest first (from 31,000),
      at its catalog price with 10,000 working capital left over, and asks
      twice. `buy_in_paid` records the price; a first tractor from a 1.9
      buy-in (no `buy_in_paid`) keeps the 35,000 hand-back cap. Nobody's
      equipment or money changes (2026-11-23).
- [x] **The heavy hauler costs 78,000 dollars,** up from 52,000, in line
      with the heavy sleepers around it; its stats are unchanged. Dealer and
      buy-in rows read miles per gallon at a steady 60 mph with the reference
      load (`TruckState::rated_mpg`), and the dealer lists the free standard
      rig only to a driver who owns it (2026-11-23).
- [x] **`BusinessStage` is the ownership ladder as one state machine**
      (company driver, company by choice, leased on, leased on prepared, own
      authority), stored in the three old profile fields so saves are
      unchanged. `Profile::apply_business_event` is the only writer; the
      agent server's `status` reports `business_stage` and `scenario` sets it
      (2026-11-23).
- [ ] (Found along the way) **Public profile net worth still counts a
      tractor from a 1.9 buy-in at its full catalog price,** though it goes
      back for 35,000 at most.
- [x] (Found along the way) **Dealer and buy-in rows stay in US units under
      kilometers:** the tank reads gallons and economy miles per gallon while
      fuel elsewhere reads liters. Under kilometers they now read the tank
      in liters and the economy in liters per 100 kilometers (2026-11-28).
- [ ] (Found along the way) **`update_fuel`'s comment says it is calibrated
      for about 6.5 to 7 mpg at 60 mph;** with the reference load on level
      road the standard rig works out to about 7.3.
- [x] (Found along the way) **The destination approach has a limit in
      force.** Off the destination exit the ramp to the facility goes by the
      number S speaks, the approach's 45 (never above the corridor's): the
      ramp cap the assists hold, the dash overspeed warning past the
      deceleration lane, and the pacer's posted limit all read it. The
      gate's 15 stays off the ramp, because its half mile reached back over
      the stop sign a plain ramp ends with; it is back on the map once the
      ramp ends. Cruise was already paused for the whole destination ramp
      and stays so; the ramp stays unpatrolled (R1 follow-up, 2026-11-22).
- [ ] **Partial: reopen and finish driving school.** The sandboxed
      practice-road foundation and one Rolling Basics lesson exist, with
      profile restoration, stage progression, and manual-start tests in
      [`states_driving_menus_tablet.rs`](crates/freight-fate/tests/it/states_driving_menus_tablet.rs).
      Those tests pass, but `DRIVING_SCHOOL_ENABLED` is still `false` on
      this 2.0 head. The terminal entry, remaining curriculum, and broader
      availability/refresher integration are not complete.

### Radio

[Read this section in the detailed roadmap](docs/roadmap-details.md#radio).


### World and narration

- [x] **Two map tools from nromey, report-only (landed 2026-08-18).**
      `tools/analyze_route_gaps.py` asks the local ORS for real alternatives
      per city pair we already serve, samples each every 2 miles, and scores
      how far it strays from the corridor we ship -- a ramp wiggle scores
      near zero, a genuinely different road scores high. The 2026-07-30
      completeness audit measured ZERO same-pair parallel alternates in the
      network, so route selection at dispatch has nothing to choose between;
      this is the measurement that would tell us what to build first. It
      needs a self-hosted ORS at `ORS_BASE_URL` and writes nothing to world
      data. `tools/build_map_pack.py` builds full and diff map packs with a
      manifest and a verify pass. Cherry-picked from `nromey/map/gap-analyzer`
      onto this line (briefly on 1.9 on 2026-08-18, reverted the same day in
      `3fd292a2`) because route selection at dispatch is 2.0 work and the
      tools are report-only.

[Read this section in the detailed roadmap](docs/roadmap-details.md#world-and-narration).

### Deferred from 1.9: live feeds that need a key

Moved here 2026-09-24. Both need a registered API key, and a key shipped in
a public build leaks.

- [ ] Colorado's live traffic and construction are dead (CARS GraphQL
      retired; COtrip's WZDx feed wants a registered key, as do Ohio,
      Oregon, Texas, Virginia, Michigan and Illinois). PARKED for 1.9 Oct 4
      (owner): keyed WZDx states out of scope; keyless statewide feeds stay.
      The 2026-09-12 FHWA registry sweep put every keyless statewide feed
      in: 29 states carry live construction now, 15 of them new that day.
- [ ] Deferred for needing a key: Colorado, Illinois, Massachusetts, Michigan,
      Ohio, Oregon, Pennsylvania, Virginia, statewide Texas, California's WZDx
      feed, and EIA fuel prices. Not in the registry at all: Alabama,
      Arkansas, Montana, Nebraska, Rhode Island, South Carolina, South Dakota,
      Tennessee, West Virginia, Wyoming, DC.

## Shipped in 1.6.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-160).

## Realism and polish pass (1.7.0 shipped, 1.8.0 in flight)

[Read this section in the detailed roadmap](docs/roadmap-details.md#realism-and-polish-pass-170-shipped-180-in-flight).

### Player feedback round (accessibility/UX)

[Read this section in the detailed roadmap](docs/roadmap-details.md#player-feedback-round-accessibilityux).

### Driver economics

[Read this section in the detailed roadmap](docs/roadmap-details.md#driver-economics).

### Fatigue and driver responsibility

[Read this section in the detailed roadmap](docs/roadmap-details.md#fatigue-and-driver-responsibility).

### Driving feel

[Read this section in the detailed roadmap](docs/roadmap-details.md#driving-feel).

### Speed limits and speeding

[Read this section in the detailed roadmap](docs/roadmap-details.md#speed-limits-and-speeding).

### Realism north star (ongoing)

[Read this section in the detailed roadmap](docs/roadmap-details.md#realism-north-star-ongoing).

## Local city service drives (built for 1.8, releases with 1.9)

[Read this section in the detailed roadmap](docs/roadmap-details.md#local-city-service-drives-built-for-18-releases-with-19).

## Timed facility work and stop-menu settling (built for 1.8, releases with 1.9)

[Read this section in the detailed roadmap](docs/roadmap-details.md#timed-facility-work-and-stop-menu-settling-built-for-18-releases-with-19).

## In-cab logbook, Record of Duty Status (built for 1.8, releases with 1.9)

[Read this section in the detailed roadmap](docs/roadmap-details.md#in-cab-logbook-record-of-duty-status-built-for-18-releases-with-19).

### Design sketch

[Read this section in the detailed roadmap](docs/roadmap-details.md#design-sketch).

## State troopers and law enforcement

[Read this section in the detailed roadmap](docs/roadmap-details.md#state-troopers-and-law-enforcement).

### Design sketch

[Read this section in the detailed roadmap](docs/roadmap-details.md#design-sketch-1).

## Shipped in 1.5.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-150).

## Shipped in 1.4.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-140).

## Shipped in 1.2.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-120).

## Shipped in 1.1.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-110).

## Shipped in 1.0.0

[Read this section in the detailed roadmap](docs/roadmap-details.md#shipped-in-100).

### Driving mechanics (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#driving-mechanics-done).

### Weather system (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#weather-system-done).

### Route planning (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#route-planning-done).

### Economy and progression (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#economy-and-progression-done).

### Accessibility (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#accessibility-done).

### Technical (done)

[Read this section in the detailed roadmap](docs/roadmap-details.md#technical-done).

## Future ideas (post-1.0)

[Read this section in the detailed roadmap](docs/roadmap-details.md#future-ideas-post-10).

### Gameplay depth

[Read this section in the detailed roadmap](docs/roadmap-details.md#gameplay-depth).

### World

[Read this section in the detailed roadmap](docs/roadmap-details.md#world).

### In-cab radio (1.8 / 1.9 candidate)

[Read this section in the detailed roadmap](docs/roadmap-details.md#in-cab-radio-18--19-candidate).

### Business

[Read this section in the detailed roadmap](docs/roadmap-details.md#business).

### Platforms and community

[Read this section in the detailed roadmap](docs/roadmap-details.md#platforms-and-community).

## Updater and local save protection

- [x] Add stable, beta and alpha subscriptions and configurable branch builds for alpha.
- [x] Keep Alpha subscribers on Alpha until they switch channels. A player who installed Beta with Alpha selected can return on the next newer Alpha (2026-12-27).
- [x] Default automatic update offers to Remind me later and suppress held activation.
- [x] Provision and back up the persistent sealing key; enable sealed careers in future release builds.
- [x] Verify packaged migration before release. Checked 2026-11-13 on the Linux x64 packages: a career made in the 1.9.5 release opened in the beta snapshot of 2026-11-12, was sealed, saved and reopened, and its backup matched the 1.9.5 file byte for byte.
- [x] Verify a production cloud backup and restore from a sealed release build. See [release integration](docs/updater-and-sealed-saves.md). Run on production with the desktop tester build on 2026-11-18; it led to PRs 682 and 690.
- [x] Careers an older release set aside come back. 1.9.5 cannot read a sealed career and renames it on its save scan, so one start of 1.9.5 on a 1.9.6 saves folder left 1.9.6 with no careers to list (found in the packaged check of 2026-11-13). The save listing now puts a set-aside sealed career back under its own name when no career holds that name and the file opens there.
- [x] A career made by 1.9.5 or earlier in a saves folder that a sealed release has already used is refused as unverified, because it cannot be told from a hand-edited file. A cloud restore is the way back; the message says why, in one line (owner, 2026-12-09). Done 2026-12-09: the refusal says the career was saved by version 1.9.5 or earlier, or was edited.
