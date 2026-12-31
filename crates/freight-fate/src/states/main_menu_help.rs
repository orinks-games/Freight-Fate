//! The spoken manual: `HELP_PAGES` and the page-by-page, line-by-line
//! [`HelpState`] reader (port of `freight_fate/states/main_menu_help.py`).

use crate::app::GameContext;
use crate::bindings::Action;
use crate::bindings::MenuCommand;
use crate::states::base::{InputEvent, Key, State};
use crate::states::main_menu::ShortcutDevice;

use super::main_menu_help_moved::touch_line;
use super::main_menu_help_phone::{render_phone_touch, touch_page, PHONE_LINES};

/// Control names in the page text are `{{id}}` placeholders (`{{engine}}`,
/// `{{pad:fuel}}`, `{{key:horn}}`) resolved at render time against the
/// player's own shortcuts. A bare id follows the device in use: the pad
/// button when a controller is active and the control has one, else the
/// keyboard key. `pad:` and `key:` pin a device (the Controller page
/// describes the pad whatever you are holding). See
/// [`crate::bindings`] for the ids.
pub static HELP_PAGES: &[(&str, &[&str])] = &[
    (
        "Main menu",
        &[
            "Welcome to Freight Fate. Start a trucking career and learn the road sounds.",
            "Choose New career to create a driver.",
            "Learn game sounds plays each road cue and explains it.",
            "Settings changes driving assistance, sound, speech, and controls. Report a problem opens the report form in your browser, with your game log attached. Quit closes the game.",
            "In Achievements, choose a saved career to see which achievements you've earned and which are still locked.",
            "Online has driver profiles, account achievements, sharing, and private cloud backups.",
            "Once you have a saved career, Continue returns to your newest saved trip. Choose career switches to another driver.",
            "Manage careers resets or deletes a career. Both ask you to confirm first.",
            "Map data © OpenStreetMap contributors, available under the Open Database License. See openstreetmap.org/copyright.",
        ],
    ),
    (
        "Your first delivery",
        &[
            "Choose New career and enter a name. Pick your home country, region and city, then choose your career start.",
            super::main_menu_career::TERMINAL_HINT,
            "A company driver uses carrier equipment. An owner-operator owns the truck and pays its operating costs. Both begin at level one.",
            "Read the first-day briefing at the terminal, then open dispatch and accept a load.",
            "Drive empty to the shipper. Stop at the gate, check in, and load or hook the trailer.",
            "Company drivers follow dispatch's route. Owner-operators choose a route after loading.",
            "Deliver before the deadline and keep the cargo undamaged. At the receiver, stop and choose Dock and deliver.",
            "Read your settlement, then continue from the destination terminal. Career plan explains your next step as you gain experience.",
            "For a first drive, All assists steers for you while you learn the sounds. Change it under Settings, Gameplay, Driving assistance.",
        ],
    ),
    (
        "Menus and message review",
        &[
            "Up and Down choose an option. Enter or Space selects it. Escape goes back. Home and End jump to the first or last option.",
            "Page Up and Page Down move ten options at a time.",
            "Type a letter to find an option starting with it. F1 explains the selected option.",
            "Comma repeats the latest message, then steps backward. Period moves forward. Control with either jumps to the oldest or newest message.",
            "The brackets choose all, general, or driving messages. Control C copies the selected message. Control Shift C copies the last thing the game said. Review keys type normally inside text fields.",
            "In How to play, Left and Right or the Page keys change pages. Up and Down read one line at a time. Enter or Space reads the whole page. Either Control key or F1 stops speech.",
            "Learn game sounds plays road cues and explains their meaning. It is available on the main and pause menus.",
            "Practice keys and buttons names what each key or controller button does while driving, without moving the truck. Shift F1 opens it from any screen. On a controller, hold Back and press Start. It is also on the main and pause menus. Press Escape or Start twice to leave.",
        ],
    ),
    (
        "Starting and stopping the truck",
        &[
            "{{engine}} starts the engine. It stops the engine only below five miles per hour.",
            "Wait for air pressure to reach 100 psi, then {{parking_brake}} releases the parking brake. Repeated hard braking uses air.",
            "Hold {{accelerate}} to accelerate and {{brake}} to brake. Hold {{emergency_brake}} for the hardest stop.",
            "In automatic, stop fully, release {{brake}}, then press and hold it again to reverse. A quick tap or a brake held through the stop keeps the truck stopped.",
            "While reversing, stop with {{accelerate}}, release it, then press and hold again for forward.",
            "With Latching brake on, tap the brake, then press and hold again for half a second. A click and announcement confirm the latch.",
            "Press the brake again or accelerate to release the latch. The throttle never latches.",
            "Set the parking brake when stopped. Applying it at speed causes a hard stop and tire damage. Parked with the parking brake set, {{cruise}} runs the engine at a fast idle.",
            "For manual clutch, hold either Shift key on a keyboard or left bumper on a controller. Then {{shift_up}} shifts up, {{shift_down}} down, {{neutral}} selects neutral, and {{reverse}} selects reverse.",
            "{{transmission_mode}} switches automatic and manual shifting. {{horn}} sounds the horn while held.",
        ],
    ),
    (
        "Cruise and hills",
        &[
            "{{cruise}} turns cruise on. On open roads it follows traffic. On low-speed roads it follows local limits, queues and corners.",
            "Cruise normally leaves a three-second gap in clear weather and more in poor weather. It does not steer.",
            "Plus and Minus, including keypad keys, move the cruise speed to the next multiple of five. Hold Control to change it by one.",
            "Cruise slows early for a sharp drop in the posted limit, and never holds more than five over it. {{speed}} reads the active speed-control mode and cruise speed.",
            "The target keys change the open-road cruise speed, even while cruise holds a lower limit.",
            "Press {{cruise}} again or touch the brakes to cancel. {{cruise_resume}} resumes the previous target. Cruise pauses at the pickup and comes back on after you leave with the load.",
            "Before a descent, reduce speed and choose a lower gear. Hold speed with the engine brake. Use the brakes in short presses, with time to cool between them.",
            "{{engine_brake}} enables the engine brake. While enabled, {{jake_stage_1}}, {{jake_stage_2}}, and {{jake_stage_3}} choose its stage. {{auto_jake}} switches between automatic and manual stages.",
            "Hot brakes lose stopping power. {{safe_speed}} gives a safe speed for the load, grade, weather, and bend. Strong engine braking can break traction on ice.",
            "Towns that restrict engine braking warn you before they fine it. Downhill grades and emergencies are exempt.",
        ],
    ),
    (
        "Driving information keys",
        &[
            "{{speed}} speaks your speed, gear, and speed-control mode. With a manual transmission it adds RPM. It also adds air or brakes when they need attention, and the distance to an exit you signaled for.",
            "{{speed_limit}} speaks the posted speed limit, zone, and how far over you are. {{safe_speed}} gives the current safe speed. {{grade}} reads the current and next relevant grade.",
            "{{fuel}} reads fuel and range. {{clock}} reads the clock, deadline, and nearest hours limit.",
            "{{hos_wheel}} reads how long you have driven since your last rest. {{hos_break}} reads when the break is due. {{hos_drive}} reads what ends your shift, what clears it, and the rest stops you can reach.",
            "{{route}} speaks how far along you are, distance remaining, and your location. A planned stop changes the distance to that stop.",
            "{{place_state}} reads the state, {{place_road}} the road, {{place_town}} the town or nearest town, {{place_direction}} the direction, and {{place_county}} the county or, in Canada, the regional district or municipality. Keypad equivalents work too.",
            "{{weather}} reads weather. {{lane}} reads lane position and whether the lane beside you is open.",
            "{{take_exit}} signals for an announced exit or cancels the signal. {{rest}} plans rest while moving or opens a nearby stop when fully stopped.",
            "{{upcoming}} reads what is coming up: your signaled exit, the light or stop sign at the end of the ramp, the next lower speed limit, the next stop, and the next bend you need to slow for.",
            "{{last_announcement}} repeats the last driving announcement. {{cb}} repeats the last CB chatter with its current distance.",
            "{{status}} opens Route, Driver, and Map reports, plus Driver apps.",
            "Left or Right Control stops the driving event voice. Escape pauses. F2 lists driving commands by name. Enter runs the selected command.",
            "Most driving keys can be changed under Settings, Gameplay, Controls, then Keyboard shortcuts or Controller buttons. These pages follow your assignments.",
        ],
    ),
    (
        "Steering and curves",
        &[
            "Full lane keeping centers the truck, follows bends, and takes route exits including the destination. Tap {{steer_left}} or {{steer_right}} to change lanes.",
            "Partial follows bends with gentle drift. Off leaves steering to you unless curve assistance is enabled. Hold a steering control across the lane line to change lanes.",
            "With the default steering guide, steer toward the side the engine sound moves to. Road noise tells you position: sound to the right means the truck sits right of center.",
            "With lane keeping off and curve assistance off, hold toward a called bend to follow the road. Letting go straightens the truck with the road.",
            "Hold {{straighten}} to straighten while another control stays held. Your position within the lane remains yours to correct.",
            "The curve call gives direction, distance, and advisory speed. Brake to that speed before the bend. A tone marks the bend's side.",
            "Rumble-strip and gravel sounds come from the edge you reached. Correct gently. Crossing an undivided centerline puts you in opposing traffic.",
            "{{lane_locator}} turns the lane locator on or off: a soft tock that follows your place in the lane, with lane keeping partial or off. The Steering guide setting can reverse which way to steer, and Lane guide sound can use a soft tone instead of the engine.",
            "Curve assistance slows and steers through mapped bends. If you brake, it stops slowing for that bend but keeps steering.",
        ],
    ),
    (
        "Exits, ramps, and arrival",
        &[
            "While rolling, {{rest}} asks what the stop is for: fuel, a break, sleep, fuel and sleep, or food. With hours-planning hints on, a break or sleep plan takes the recommended stop. Press {{rest}} again to cancel the plan.",
            "{{take_exit}} separately signals for the announced exit or cancels the signal. Planning a stop does not signal for it.",
            "Unless lane keeping is on full, move to the right lane, then steer right into the exit lane when it opens.",
            "Keep road speed until the exit lane. Brake to the announced exit speed before its curve. Full lane keeping makes the lane moves for you.",
            "Most ramps end at a light or stop sign. Stop at red; stop safely for yellow if possible. At a stop sign, wait for a clear gap after stopping.",
            "The sensor tick speeds up near the stop bar. Cross traffic can hit a truck that runs the light.",
            "When clear, pull ahead as instructed. Facility stopping assistance can take the pedals to the gate. Pressing the brake ends it.",
            "Follow the local street and yard guidance, stop at the gate, then confirm arrival. At the receiver choose Dock and deliver.",
            "If you miss the destination exit, follow the safe turnaround. Exits you have no reason to take are not announced.",
            "Fully stopped at a route stop, {{rest}} opens its services. Fully stopped elsewhere, {{rest}} offers emergency sleep on the shoulder. A nearby stop always comes first.",
        ],
    ),
    (
        "Traffic, weather, and enforcement",
        &[
            "GPS announces state lines, towns, route changes, traffic, work zones, and useful stops. Grades and terrain come from the route. Weather and traffic vary by place and time.",
            "Nearby vehicles merge, slow, pass, and queue. {{lane}} tells you which neighboring lanes are available. Check before changing lanes or returning after a pass.",
            "A passing vehicle grows louder alongside you, then fades ahead. Listen for which side it is on, but use the lane check before moving over.",
            "Mainline traffic stays to your left on an on-ramp. The distant freeway sound follows traffic activity, so busy and quiet stretches sound different.",
            "When you hear Brake now, slow down right away. Change lanes or brake means something is in your lane: move to the side it names, or slow to 30 and take it. Rockfall or a stopped car needs a stop.",
            "Tire debris is called out and driven over. Nothing brakes for it. Full lane keeping moves over for debris and slow vehicles when a lane is open, and avoids starting a pass near an exit.",
            "Leave a coned lane when warned. Driving through barrels causes damage, a citation, and a serious violation.",
            "Weather changes grip, visibility, safe speed, following distance, and fuel use. {{weather}} reports conditions. Snow and ice need gentler braking and steering.",
            "The calendar starts in spring and advances with driving and rest. Live weather can follow the real date or an independent career calendar.",
            "When a trooper signals you, use {{take_exit}} and brake to a stop for a license and logbook check. Ignoring the lights escalates to a forced stop or pursuit.",
            "CB chatter is what other drivers say they saw, and it is not always right. It can be stale and never claims the road is clear. {{cb}} repeats it with updated distance.",
            "Citations cost money and affect your record. Serious violations can suspend your CDL and remove driving work. Fleeing is a major offense.",
            "The dash overspeed chime is a free warning. Tickets already paid on the road are not charged again at settlement.",
            "At an open scale, slow into its lane, signal with {{take_exit}}, stop, then use {{rest}} for inspection check-in.",
        ],
    ),
    (
        "Hours, fatigue, and rest stops",
        &[
            "Hours of service limit your driving. On Relaxed, the default, you may drive 11 hours after a 10-hour rest. A 30-minute break is due after 8 hours of driving. Canada and Alaska have their own numbers, and the game says them when you cross.",
            "Any 30 minutes in a row away from the wheel count as that break, including loading or an inspection.",
            "Realistic adds two limits. Your work day ends 14 hours after your last rest, however much of it you drove. Weekly hours allow 70 hours of work in 8 days, and a 34-hour restart resets them.",
            "Relaxed also brings lighter fines, fewer inspections, and rare road hazards. A warning comes before each limit: at one hour left on Relaxed pacing and two hours on Standard. Real time warns at two hours, one hour and thirty minutes. No warning comes for a limit you will not reach before the trip ends.",
            "{{hos_wheel}} reads time driven, {{hos_break}} the break, and {{hos_drive}} what ends your shift and the rest you can reach. Check again as traffic or weather changes.",
            "A 10-hour sleep is the simplest reset. Sleeper parking also offers 2, 3, 7 or 8 hours. Pair 8 with 2, or 7 with 3, for a split rest. Under Realistic the long part pauses your work day, and the short part does not until the pair is done.",
            "A nap that is not part of a split does not reset your hours.",
            "Fatigue rises faster at night and reduces reaction time. Work at a stop, such as fueling, a dock or an inspection, builds it at a third of the driving rate. Respond to nod-off warnings by steering or braking. Repeated misses can force you off the road.",
            "Job details and the departure line say how many hours of a run fall at night, between 9 PM and 5 AM.",
            "Fueling, the walk-around, chain work and pulling into a stop take longer at the worn, drowsy and severe fatigue levels. The menus give the time in minutes.",
            "If your fatigue is severe at an inspection or traffic stop, you get a ten-hour fatigue out-of-service order. On Relaxed pacing the first one is a warning.",
            "If you're drowsy or your fatigue is severe, choose Call dispatch, then Too tired to drive safely. You can do this once per load. The appointment moves for a night's sleep and the load pays its base rate, with no on-time bonus. A third call in a week costs dispatch trust.",
            "Meals ease fatigue, and a half-hour meal counts as a break. When coffee or an energy drink wears off, the fatigue returns. A second drink before then gives no extra lift. Proper sleep takes off 8 points of fatigue an hour, so ten hours clears 80. A legal reset with poor rest can leave you tired.",
            "A stop offers only its listed services. A full parking lot can still sell diesel. A motel may offer full rest at your expense.",
            "Sleeping 10 hours in the lot gives poor rest: 5 points an hour, never below 30. Ten hours in sleeper parking is proper sleep.",
            "Away from route points and fully stopped, {{rest}} or the pause menu offers emergency sleep on the shoulder. Ten hours pass with poor rest, and you may get a parking ticket or minor damage.",
            "The deadline keeps running during all rest. Logbook at the terminal and the ELD app show your hours and limits.",
        ],
    ),
    (
        "Career, equipment, and money",
        &[
            "New company hires get an assigned load. Load choice opens at level eight. Declining costs reputation. Low dispatch trust can remove load choice again.",
            "Jobs name cargo, weight, pay, deadline, facilities, and equipment requirements. F1 reads the details. Fuel adds weight, so check the weight before filling up on a load near the limit.",
            "Walk around a dropped trailer before leaving. A defect can be refused at the yard or found later at inspection.",
            "Company drivers receive wages and bonuses. Owner-operators earn more per load but pay fuel, repairs, reserves, trailer charges and fees.",
            "Settlement lists the pay for the load, charges the carrier covers, your own costs, and what you take home. On-time and undamaged freight pays better.",
            "Unpaid charges become a balance owed. Later settlements use one quarter for debt and advances together, leaving three quarters as take-home.",
            "There is a limit to how much you can owe. At that limit, a company driver changes carrier or an owner loses tractors and returns to company driving.",
            "You keep career level, experience, endorsements, and record. Career stats reads debt and trust; Business status explains ownership requirements.",
            "The garage refuels, repairs, replaces tires, and services brakes and engines. Company routine costs use the carrier account. Owners can buy partial service when cash is short.",
            "At eighty percent component wear, arrange service. At one hundred, that component puts the truck out of service. As damage builds, the truck loses power, then goes into limp mode, then out of service.",
            "Owners buy tractors, upgrades, and trailer programs. Each truck keeps its condition; upgrades apply across the fleet.",
            "Licenses and training opens refrigerated, heavy-haul, high-value, liquid bulk, doubles, hazardous, port, and long-combination freight as you meet the requirements.",
        ],
    ),
    (
        "The garage and freight markets",
        &[
            "Each metro represents a wider freight area with many shippers: rail and intermodal ramps, parcel hubs, farms, grain elevators, chemical terminals, and other facilities.",
            "Facilities determine local cargo. Dispatch routes include stops for fuel and legal rest. F1 reads the load's requirements before you accept it.",
            "Owners can add reefer, flatbed, and bulk programs. Company trailers cover the equipment requirements of approved loads.",
            "An engine tune adds pulling power. An aerodynamic kit reduces highway fuel burn. A long-range tank adds fifty gallons. Reinforced brakes resist fade longer.",
            "Company equipment improves with seniority. Low trust can hold it back until your record and finances recover.",
            "Terminal garages offer repair, tires, brakes, engine service, and washing. Road stops offer only the services listed for that location.",
            "Damage above fifty percent reduces power. Above seventy-five brings limp mode and a forty-five mile per hour cap. Above ninety puts the truck out of service.",
            "A roadside mechanic can help during a trip. Stop safely and use the pause menu or Call dispatch for help.",
        ],
    ),
    (
        "Winter equipment",
        &[
            "Winter tires improve snow and ice grip. Chains are carried in the truck. To put them on, stop and use the pause menu.",
            "Chain laws require chains on a truck at every chain-law level. Winter tires don't count for a semi. There are two exceptions at level one. Colorado and Oregon require chains only on single-drive-axle trucks, and Wyoming accepts snow tires. Signs announce the requirement before the chain-up area.",
            "Chain work takes time and adds fatigue, especially at night. Keep under chain speed, 30 miles per hour or 48 kilometers per hour, and remove chains on a bare road before they break.",
            "Worn tires and strong engine braking make slippery roads harder to control. Stop for rest or safer conditions when necessary.",
        ],
    ),
    (
        "Driver apps",
        &[
            "Open driving status with {{status}}, then choose Driver apps. Up and Down choose an app. Enter opens it. Escape returns.",
            "In a report, Up and Down move through the information and Enter repeats what you selected. Escape returns to Driver apps, then to driving status.",
            "The Radio app turns the radio on or off, tunes, and keeps favorites. {{key:radio_app}} opens it from the wheel too. You can also suggest a station there. Search by part of a name, call sign, or format, then choose a result. Out-of-range stations cannot be tuned here.",
            "Navigation reads your next guidance, progress, and next listed exit. Map under driving status gives a broader view of the route and stops.",
            "Weather gives conditions, suggested safe speed, how old the report is, and any active live weather alerts. Simulated weather includes a forecast. A live report may not.",
            "The Traffic app gives the distance and speed of vehicles reported ahead. Even with no slowdowns reported in the next twenty miles, the road may not be empty.",
            "Truck stops lists up to three route stops in the next hundred miles, with distance and services. Check for fuel, repairs, and parking before choosing a stop.",
            "Road chatter gives informal driver reports that may be stale. With hours enforcement off, there are no enforcement reports. {{cb}} repeats the last chatter with its distance updated.",
            "ELD gives your hours and guidance about reachable legal rest. Check again if traffic or weather slows your trip.",
        ],
    ),
    (
        "Radio and playlists",
        &[
            "With the engine running, {{radio}} switches the radio on or off. Page Down or apostrophe tunes forward. Page Up or semicolon tunes backward.",
            "Hold Control with a tune key to jump between categories, including route music, Freight Fate stations, your playlists, favorites, and broadcast or web stations.",
            "Hold Shift to change volume in ten percent steps: Page Up or semicolon raises it, Page Down or apostrophe lowers it.",
            "{{key:radio_favorite}} saves a favorite. {{key:radio_remove_favorite}} removes it. {{radio_status}} reads station, favorite status, reception, volume, and streamer-safe status. {{radio_now_playing}} reads available song information.",
            "{{key:radio_app}} opens the Radio app, to search, browse the stations in range, and choose a favorite.",
            "Regional stations fade as you leave their range. Favorites play from anywhere and never fade. If reception fails, the radio tries a clear local station, then a fallback. A stream that fails is off the dial until you restart the game. Roadhouse and Night Line are available across the map.",
            "Put M3U, M3U8, or PLS playlists in the Playlists folder inside your saves folder. The Radio app gives the folder location and reloads the playlists when opened. Entries can be audio files, network paths, or stream addresses.",
            "Personal playlists normally play in order and resume where you left them. Shuffle plays every track once in a random order, then chooses a new order. Unreadable entries are skipped.",
            "Original uses the licensed menu and Roadhouse tracks. Synthesized plays music the game composes plus the three original tracks, and takes Freight Fate's regional stations and voiced breaks off the dial. Real streams and personal playlists remain unless streamer-safe mode hides them.",
            "Streamer-safe mode keeps built-in safe stations. With Synthesized music, only the synthesized Roadhouse remains. Radio power, volume, and now playing still work; other station controls do nothing.",
            "Suggest a station in the Radio app asks for its type, name, and stream address. AM and FM suggestions also need a call sign and state or province. City and frequency are optional. Connect an account and enable Online services first.",
            "Suggestions are checked for playback and duplicates before review. Accepted stations can appear at a later launch without a game update.",
        ],
    ),
    (
        "Settings and accessibility",
        &[
            "Settings save as you change them. Choose a setting with Up or Down, then Right or Enter for its next value, or Left for the previous value.",
            "Gameplay holds driving assistance, difficulty and hours, world and traffic, and controls. Audio, Speech, Updates, and Problem reports have separate choices where supported. F1 explains the selected setting.",
            "Realistic leaves lane keeping off. Balanced adds partial lane keeping and facility stops. All assists adds full lane keeping and a fifty-five mile per hour descent ceiling. Adjusting assistance yourself changes the preset name to Custom.",
            "Presets leave driving pace, legal hours, transmission, world sources, latching brake, and cue volumes as they are.",
            "Relaxed pacing passes about ten minutes of road and clock each real minute, with more response time and gentler consequences. Standard moves twice as fast. Real time follows the computer clock at real speed.",
            "Change pacing mid-drive from the pause menu. It begins when the truck next stops. Legal hours and time remaining on a deadline stay intact.",
            "Choose simulated or available live weather, traffic, and parking separately from online sharing. Fuel prices can use the weekly national diesel average with regional differences or simulated regional prices.",
            "Adjust music, radio, engine, road noise, weather, and gameplay cues separately if one covers another. Lower game sounds during speech turns the engine, weather, and radio to half volume while the road voice speaks.",
            "Set Driving speech to Standard, Quiet, or Urgent only. Your readout keys work at every setting. Place names and roadside chatter have separate controls.",
            "Speech and braille sends messages to both. Braille only requires NVDA or JAWS. Speech returns if the screen reader closes. You can also choose a separate driving event voice.",
            "For a problem report, use Where the game log is saved to find the session record, including spoken messages. It stays on your computer unless you share it.",
        ],
    ),
    (
        "Online sharing and backups",
        &[
            "In Online you can browse driver profiles and account achievements, connect an account, choose what you share, and manage private backups. Viewing drivers shares nothing about you.",
            "Drivers on duty refreshes about once a minute. Enter opens a driver's public profile. Driver directory includes drivers who are not currently playing; Check again refreshes it.",
            "Use an activation code in your browser to connect an existing account and enable profile sharing and backup. You can turn either off afterward.",
            "Profile sharing includes your activity, achievements, and road journal. Public profiles omit current cash, full saves, coordinates, and precise location. Career statistics need an accepted private backup.",
            "Cloud backup keeps the last ten backups of each career, for up to ten careers. Restoring checks the backup first and keeps your replaced save as a spare copy. Back up this career now uploads immediately.",
            "Discord shows broad activity and clears it after half an hour idle.",
            "Online services switches sharing services off together while remembering your choices. Live weather, traffic, and parking keep their separate settings.",
        ],
    ),
    (
        "Common questions",
        &[
            "Do I have to buy a truck? No. The carrier assigns company drivers a truck and pays its fuel, repairs, and insurance. Buying trucks opens with the owner-operator buy-in from level 18. Business status lists what else it needs.",
            "What are the fleets on Career stats? Each is a set of carrier trucks that dispatch assigns by level: the yard standard, then the regional fleet at level 4, the long-haul fleet at 9, the premium fleet at 13, and first pick of the yard at 17. Moving up costs you nothing.",
            "Why am I in a different truck on some loads? Until level 9, dispatch matches a spare truck to each load. From level 9 you keep one truck for every load until dispatch moves you up to the next fleet.",
            "Why am I not in the truck my level earns? Low dispatch trust, a suspended CDL, debt, or your driving record can hold equipment back. Career stats names the reason and what brings the truck back.",
            "What is the difference between reputation and dispatch trust? Reputation is a score from your deliveries, lowered by your driving record: Outstanding, Well regarded, Established, Unproven, Shaky, Damaged, or Ruined. New drivers start at 50, Unproven. A trust line shows it as, for example, Dispatch trust: full. Reputation 85 out of 100. Dispatch trust is what the carrier lets you do right now. Your CDL, your record, and what you owe count toward it too. Settings, Speech has Score display: both, percentage only, or description only.",
            "Why can I not accept a load? It may need a certificate, endorsement, or trailer you do not have. F1 on the load reads its requirements, and Licenses and training offers the courses.",
            "Why did I get a citation at a weigh station? When an open weigh station is called, every truck must pull in. Signal with {{take_exit}}, stop at the scale, then press {{rest}} to check in.",
            "Why is the limit 55 on a fast highway? Some states hold trucks below the car limit. {{speed_limit}} names the state when it does.",
            "I missed my exit. What now? Keep driving and follow the turnaround guidance. {{route}} reads the distance left.",
            "The truck will not move. What should I check? Fuel, the engine, air pressure, and the parking brake. Damage, worn parts, or a suspended CDL can also stop you.",
            "How do I know when a hill ends? {{grade}} reads the grade under the wheels and the next one worth planning for.",
            "How do I change stations or play my own music? With the engine running, {{radio}} switches the radio on, and Page Up or Page Down tunes. Put playlist files in the Playlists folder inside your saves folder. The Radio app gives its location.",
            "Can I hear a weather warning again? With live weather on, the Weather app under Driver apps lists active alerts. Comma also steps back through recent messages.",
            "Can I steer myself? Yes. Choose the Realistic preset, or set lane keeping to off, under Settings, Gameplay, Driving assistance.",
            "Can I play in braille only? Set Output to braille only under Settings, Speech. It needs NVDA or JAWS.",
        ],
    ),
    (
        "Controller",
        &[
            "Controllers work alongside the keyboard. Button names use the Xbox layout. Change button assignments under Settings, Gameplay, Controls.",
            "On newer Xbox controllers, Back is the View button, left of the Xbox button, and Start is the Menu button on its right. On Windows, the Xbox button opens the Game Bar; press it again to return.",
            "In menus, D-pad moves, A confirms, B returns, and Back reads help. During driving speech, Back stops the voice. Otherwise it reads help. Start pauses.",
            "Right trigger accelerates, left trigger brakes, and fully pressing the left trigger gives emergency braking. The left stick steers. With lane keeping on full, push it left or right to change one lane.",
            "To reverse in automatic, stop, release the left trigger, then press and hold it again. Use a fresh right-trigger hold at a standstill for forward.",
            "Hold left bumper for manual clutch. {{pad:shift_up}} shifts up and {{pad:shift_down}} down, past first into neutral and then reverse. {{pad:cruise}} starts speed control. {{pad:speed}} reads speed.",
            "{{pad:horn}} sounds the horn. {{pad:engine_brake}} enables the engine brake. {{pad:route}} reads location, {{pad:weather}} weather, and {{pad:clock}} clock and hours.",
            "Hold the right bumper for a second layer of buttons. {{pad:engine}} controls the engine, {{pad:fuel}} reads fuel, and {{pad:speed_limit}} reads the limit.",
            "{{pad:parking_brake}} controls the parking brake. {{pad:take_exit}} signals for an exit. {{pad:rest}} opens route-stop actions or emergency shoulder sleep when fully stopped.",
            "{{pad:cruise_down}} and {{pad:cruise_up}} change the cruise target. {{pad:status}} opens driving status, where Driving commands lists every command, including those with no button.",
            "{{pad:radio_tune_prev}} and {{pad:radio_tune_next}} tune the radio, and {{pad:radio_volume_down}} and {{pad:radio_volume_up}} change its volume. {{pad:radio}} turns it on or off.",
            "To practice the buttons, hold Back and press Start on any screen. Press Start twice to leave.",
            "If the controller does nothing, check that Controller is enabled under Settings, Gameplay, Controls. The game uses the first controller it finds, so unplug other controllers and close Steam. If the Xbox button opens Steam Big Picture, press B to close it.",
        ],
    ),

];

/// One line of the manual with its control names filled in for this
/// player and device. A placeholder that names nothing the table knows is
/// left as written, so a typo reads aloud in a test instead of vanishing.
pub fn render_help_line(ctx: &GameContext, template: &str) -> String {
    // A touch player hears the gestures their layout has, or the pause menu
    // path for driving commands and readouts that would otherwise be left out.
    let touch;
    let template = if ctx.touch_hints() {
        // Menu gestures first, then the driving ones: a line's driving
        // template can name a menu gesture too.
        let menu = ctx.bindings.menu_line(template);
        touch = render_phone_touch(&ctx.bindings, &menu).unwrap_or_default();
        touch.as_str()
    } else {
        template
    };
    // The page's own bumper words follow the Second layer bumper row before
    // any name is filled in; the swapped lines are in lang/extra.pot.
    let template = ctx.bumper_words(template);
    let mut out = String::with_capacity(template.len());
    let mut rest: &str = &template;
    while let Some(start) = rest.find("{{") {
        let Some(len) = rest[start..].find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        let token = &rest[start + 2..start + len];
        let (device, id) = match token.split_once(':') {
            Some(("pad", id)) => (Some(ShortcutDevice::Controller), id),
            Some(("key", id)) => (Some(ShortcutDevice::Keyboard), id),
            Some(("do", id)) => (None, id),
            _ => (None, token),
        };
        // `do:` is a touch line's instruction: the gesture that runs the
        // command, as a verb ("Tap", "Flick up with three fingers").
        let instruction = token.starts_with("do:");
        let name = match Action::from_id(id) {
            // Touch lines were filled in above; this is a desktop line's
            // instruction read off a touch screen, named by the command.
            Some(action) if instruction && ctx.touch_hints() => ctx
                .touch_instruction(action)
                .unwrap_or_else(|| action.label().to_string()),
            Some(action) => match device {
                Some(ShortcutDevice::Controller) => ctx.pad_name(action),
                Some(ShortcutDevice::Keyboard) => ctx.bindings.spoken(action),
                None => ctx.control_name(action),
            },
            None => format!("{{{{{token}}}}}"),
        };
        // A name opening the line opens a sentence: "the A button" reads
        // "The A button" there and nowhere else.
        if out.is_empty() {
            let mut chars = name.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
        } else {
            out.push_str(&name);
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// A page title as this build reads it: phones have no playlists, and a
/// touch page may carry its own title.
fn page_title_text(ctx: &GameContext, title: &'static str) -> &'static str {
    if !crate::device::phone() {
        return title;
    }
    if ctx.touch_hints() {
        if let Some((touch, _)) = touch_page(title) {
            return touch;
        }
    }
    if title == "Radio and playlists" {
        "Radio"
    } else {
        title
    }
}

/// The page's lines as this build and device read them, before control
/// names are filled in.
fn page_lines(
    ctx: &GameContext,
    title: &'static str,
    lines: &'static [&'static str],
) -> Vec<&'static str> {
    if !crate::device::phone() {
        return lines.to_vec();
    }
    let touch = ctx.touch_hints();
    if touch {
        if let Some((_, touch_lines)) = touch_page(title) {
            return touch_lines
                .iter()
                .map(|line| touch_line(&ctx.bindings, line))
                .collect();
        }
    }
    lines
        .iter()
        .filter_map(
            |line| match PHONE_LINES.iter().find(|(desktop, ..)| desktop == line) {
                Some((_, keyboard, by_touch)) => {
                    if touch {
                        by_touch.map(|line| touch_line(&ctx.bindings, line))
                    } else {
                        *keyboard
                    }
                }
                None => Some(*line),
            },
        )
        .collect()
}

/// The pages this player can turn to, as indexes into [`HELP_PAGES`]. On a
/// phone the Controller page is listed only while a controller is
/// connected.
pub fn visible_pages(ctx: &GameContext) -> Vec<usize> {
    let controller = !crate::device::phone() || ctx.controller.input().controller_connected();
    (0..HELP_PAGES.len())
        .filter(|&i| controller || HELP_PAGES[i].0 != "Controller")
        .collect()
}

/// One page, rendered: its title and lines.
pub fn help_page(ctx: &GameContext, page: usize) -> (&'static str, Vec<String>) {
    let (title, lines) = HELP_PAGES[page.min(HELP_PAGES.len() - 1)];
    (
        page_title_text(ctx, title),
        page_lines(ctx, title, lines)
            .into_iter()
            .map(|line| render_help_line(ctx, line))
            .filter(|line| !line.is_empty())
            .collect(),
    )
}

/// Every page this player can turn to, rendered.
pub fn help_pages(ctx: &GameContext) -> Vec<(&'static str, Vec<String>)> {
    visible_pages(ctx)
        .into_iter()
        .map(|i| help_page(ctx, i))
        .collect()
}

/// Index of the driving-keys page, so callers can open help straight to it.
pub fn controls_help_page() -> usize {
    HELP_PAGES
        .iter()
        .position(|(title, _lines)| *title == "Driving information keys")
        .unwrap_or(0)
}

/// Page-by-page, line-by-line spoken manual.
pub struct HelpState {
    pub page: usize,
    /// `-1` = page title.
    pub line: i64,
}

impl HelpState {
    /// `HelpState(ctx, start_page=0)`.
    pub fn new() -> Self {
        Self::at_page(0)
    }

    /// `HelpState(ctx, start_page=...)`: out-of-range requests clamp.
    pub fn at_page(start_page: usize) -> Self {
        Self {
            page: start_page.min(HELP_PAGES.len() - 1),
            line: -1,
        }
    }

    fn page_title(&self, ctx: &GameContext) -> String {
        let title = page_title_text(ctx, HELP_PAGES[self.page].0);
        let pages = visible_pages(ctx);
        let page = pages.iter().position(|&p| p == self.page).unwrap_or(0);
        format!("Page {} of {}: {title}.", page + 1, pages.len())
    }

    /// Turn to the next or previous visible page, wrapping, or to the first
    /// or last one.
    fn turn(&mut self, ctx: &mut GameContext, to: Turn) {
        let pages = visible_pages(ctx);
        let count = pages.len().max(1);
        let at = pages.iter().position(|&p| p == self.page).unwrap_or(0);
        let next = match to {
            Turn::Next => (at + 1) % count,
            Turn::Previous => (at + count - 1) % count,
            Turn::First => 0,
            Turn::Last => count - 1,
        };
        self.page = pages.get(next).copied().unwrap_or(0);
        self.line = -1;
        ctx.audio.play("ui/menu_move");
        ctx.say(&self.page_title(ctx));
    }
}

#[derive(Clone, Copy)]
enum Turn {
    Next,
    Previous,
    First,
    Last,
}

impl Default for HelpState {
    fn default() -> Self {
        Self::new()
    }
}

impl State for HelpState {
    fn enter(&mut self, ctx: &mut GameContext) {
        let menu_line;
        let controls = match ctx.controller.device() {
            ff_core::input_hints::TOUCH => {
                menu_line = ctx.bindings.menu_line("Flick right or left to read one line at a time. Flick up for the next page and down for the previous one. Double tap reads the whole page, and a flick down with two fingers goes back.");
                &*menu_line
            }
            ff_core::input_hints::CONTROLLER => "D-pad Left and Right change pages, Up and Down read one line at a time. A reads the whole page, Back stops speech, and B goes back.",
            _ => "Left and Right arrows or Page Up and Page Down change pages. Up and Down read one line at a time. Enter or Space reads the whole page, either Control or F1 stops speech, and Escape goes back.",
        };
        let page_title = self.page_title(ctx);
        ctx.say(&format!("How to play. {controls} {page_title}"));
    }

    /// The opening line again: the controls and the page.
    fn on_app_return(&mut self, ctx: &mut GameContext) {
        self.enter(ctx);
    }

    fn handle_event(&mut self, ctx: &mut GameContext, event: &InputEvent) {
        let Some((key, _, _)) = event.key_down() else {
            return;
        };
        let (title, lines) = help_page(ctx, self.page);
        match key {
            Key::Escape => {
                ctx.audio.play("ui/menu_back");
                ctx.pop_state();
            }
            Key::LCtrl | Key::RCtrl | Key::F1 => ctx.stop_speech(),
            Key::Right | Key::PageDown => self.turn(ctx, Turn::Next),
            Key::Left | Key::PageUp => self.turn(ctx, Turn::Previous),
            Key::Home => self.turn(ctx, Turn::First),
            Key::End => self.turn(ctx, Turn::Last),
            Key::Down => {
                self.line = (self.line + 1).min(lines.len() as i64 - 1);
                ctx.say(&lines[self.line as usize]);
            }
            Key::Up => {
                self.line = (self.line - 1).max(0);
                ctx.say(&lines[self.line as usize]);
            }
            Key::Return | Key::KpEnter | Key::Space => {
                ctx.say(&format!("{title}. {}", lines.join(" ")));
            }
            _ => {}
        }
    }

    /// Read it again reads the current line again.
    fn handle_menu_command(&mut self, ctx: &mut GameContext, command: MenuCommand) -> bool {
        if command != MenuCommand::ReadAgain {
            return false;
        }
        let (_, lines) = help_page(ctx, self.page);
        match usize::try_from(self.line).ok().and_then(|i| lines.get(i)) {
            Some(line) => ctx.say(line),
            None => {
                let title = self.page_title(ctx);
                ctx.say(&title);
            }
        }
        true
    }

    fn lines(&self, ctx: &GameContext) -> Vec<String> {
        let (title, lines) = help_page(ctx, self.page);
        let pages = visible_pages(ctx);
        let page = pages.iter().position(|&p| p == self.page).unwrap_or(0);
        let mut out = vec![
            format!("How to play - {title} ({}/{})", page + 1, pages.len()),
            String::new(),
        ];
        for (i, text) in lines.iter().enumerate() {
            let marker = if i as i64 == self.line { "> " } else { "  " };
            out.push(format!("{marker}{text}"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone rewrite keyed on a line the manual no longer has would
    /// quietly put the desktop wording back on the phone.
    #[test]
    fn every_phone_line_matches_a_manual_line() {
        for (desktop, ..) in PHONE_LINES {
            assert!(
                HELP_PAGES.iter().any(|(_, lines)| lines.contains(desktop)),
                "no manual line reads: {desktop}"
            );
        }
    }

    /// The ten-option jump is said once on each page that teaches menus: the
    /// Page keys on the desktop page, the three-finger flick on the touch
    /// page, which replaces the desktop page whole.
    #[test]
    fn the_ten_option_jump_is_taught_once() {
        let desktop = HELP_PAGES
            .iter()
            .find(|(title, _)| *title == "Menus and message review")
            .map(|(_, lines)| *lines)
            .expect("the menus page");
        let page_keys = "Page Up and Page Down move ten options at a time.";
        assert_eq!(desktop.iter().filter(|line| **line == page_keys).count(), 1);
        let (_, touch) = touch_page("Menus and message review").expect("the touch menus page");
        let flick = "Flick left or right with three fingers to move ten options back or forward.";
        assert_eq!(touch.iter().filter(|line| **line == flick).count(), 1);
    }

    /// A touch page keyed on a title the manual no longer has would quietly
    /// put the keyboard page back on the phone.
    #[test]
    fn every_touch_page_matches_a_manual_page() {
        for (desktop, _, _) in super::super::main_menu_help_phone::TOUCH_PAGES {
            assert!(
                HELP_PAGES.iter().any(|(title, _)| title == desktop),
                "no manual page is titled: {desktop}"
            );
        }
    }

    /// Spoken touch text keeps to the gesture words: no key names, no
    /// symbols a screen reader reads aloud.
    #[test]
    fn touch_pages_name_no_keys() {
        let keys = [
            "Enter",
            "Escape",
            "F1",
            "F2",
            "Page Up",
            "Page Down",
            "Control ",
            "Shift ",
            "arrow",
            "Comma",
            "Period",
            "press ",
            "Press ",
            "key",
            "(",
            ")",
            " - ",
        ];
        for (_, title, lines) in super::super::main_menu_help_phone::TOUCH_PAGES {
            for line in lines.iter() {
                for word in keys {
                    assert!(!line.contains(word), "{title}: {word:?} in {line}");
                }
            }
        }
    }
}
