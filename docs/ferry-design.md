# Ferry passage

A ferry is a time jump (owner ruling, 2026-11-30: "All the ferries may need a
time jump. It's a truck sim."). The truck boards at one port and the career
resumes at the far port's ferry terminal when the ship docks. Nothing is
driven aboard.

This is a contributor document; `[skip changelog]` applies to it alone.

## Data: `data/ferries.json`

Loaded by `ff_core::data::ferries`, checked when the world loads (a broken
file stops the world loading, and the error names the route), baked into
`world.ffdata` as a text section.

- `operator`: as spoken ("Alaska Marine Highway").
- `ports`: the operator's code (BEL, HNS, SGY, WTR, VDZ), the map city key,
  the terminal's real name (spoken as where the truck is parked).
- `tractor_length_ft`: day cab and sleeper lengths for the fare. Assumed:
  the game keeps no tractor length.
- `routes`: one per direction, with:
  - `check_in_minutes`: the operator's vehicle check-in before sailing.
  - `fare`: `driver_usd`, length `bands` (`up_to_ft`, `usd`) and
    `per_foot_over_usd` past the last band.
  - `sailings`: seasons on the 2026 calendar: `valid_from`, `valid_to`,
    `weekdays`, local `departs` time at the departure port,
    `crossing_minutes`, and `every_weeks` with an `anchor` date for
    alternate-week patterns.
  - `no_sailing`: dated breaks (a ship in overhaul).
  - `gap_note`: why a seasonal route may go more than 14 days without a
    sailing.

Every record carries `source_url`, `access_date` and `kind`: `read`,
`derived` (the `note` names the input and the arithmetic) or `assumed` (the
`note` gives the reasoning). The loader rejects a derived or assumed value
with no note, a route with no sailing in some 14 days (over two laps of
the year, for each of the seven weekdays the year can start on) that is
neither a declared break nor explained, an unparsable time, a fare that is
not positive and rising, and a port that is not a map city.

The timetable is read, and spoken, on the calendar the player hears
(`FerryClock`). A season, the overhaul and a break are met by month and day.
A pattern's weekday is met on the weekday the game names the day:
`weekday_name` on the career calendar, whose weekdays run on from 2001, or
the real weekday when live weather drives the calendar. In a live 2026
calendar that is the operator's timetable exactly; on the career calendar
"sails Friday" is the day the game calls Friday. Each week of the player's
calendar is read as the operator's week its Monday falls in, and each day as
the same weekday of that week, so a season, a break and the alternate weeks
move a whole week at a time: each week has one Bellingham sailing each way,
and the direct and by-Sitka weeks alternate. Where the two calendars name a
date differently, a season can start up to six days off its printed date.
Which week is which is assumed past the summer 2026 season.

What was read, derived and assumed for 2026 is in each record's note. In
short: seasons, ships and check-in
times are read; departure and crossing times are read by eye from the
operator's schedule graphs (derived, about half an hour either way); fares
are assumed, because the operator prices only in its booking tool.

Only owner-operators board without a load: the director's decision of
2026-11-30, following the owner's 2026-08-20 bobtail ruling.

## The passage: `ff_core::sim::ferry`

| State | Meaning | Leaves when |
|---|---|---|
| `None` | no ferry in play | `Book(sailing)`: Booked |
| `Booked` | a sailing is chosen; the truck is not at the dock | `ReachDock(t)`: Waiting if `t` is at or before the check-in cutoff, else Missed; `Cancel`: None |
| `Waiting` | checked in at the terminal | `Sail`: Aboard |
| `Aboard` | the sailing has left: the time jump | `Dock`: Landed |
| `Landed` | off the ship at the far terminal | `LeaveTerminal`: None |
| `Missed` | reached the dock after the cutoff | `Rebook(sailing)`: Booked; `Cancel`: None |

Any other event leaves the state where it is (`next` returns `None`).

From the terminal the whole walk happens inside one confirm
(`FerrySailingsState::board`), so nothing is saved between states and no
profile field was added. `apply_passage` is the one function that moves a
career across: cash less the fare, the clock to the docking time, the span
off duty in the logbook labelled "ferry crossing", fatigue rested as a sleep
of that length, the market advanced, `current_city` the far port,
`parked_facility` its terminal, hours rules for the far port's
jurisdiction, the board cache cleared. Nothing in it assumes the truck is
empty or owned.

The terminal menu's own page (`FerryMenuPage`: the sailings, or one
sailing's confirm) is a second small machine beside it.

The agent server's `status` prints `FERRY:` with the state and, at a port,
each route's next sailing (`departs_h`, `arrives_h` on the career clock) and
fare.

## Hours rules

- United States: FMCSA guidance on 49 CFR 395.2, question 12, "How should
  time spent in transit on a ferry boat be recorded?": "Time spent on a
  ferry by drivers may be recorded as off-duty time if they are completely
  relieved from work and all responsibility and obligation to the motor
  carriers for which they drive. This relief must be consistent with
  existing regulations of the ferry company and the U.S. Coast Guard."
  <https://www.fmcsa.dot.gov/regulations/hours-service/how-should-time-spent-transit-ferry-boat-be-recorded>.
  The driver rides as a passenger, so the whole span is off duty. It is
  never sleeper berth: no guidance lets a cabin count, and 395.1 question
  24 rules out sleeping quarters carried as cargo.
- Canada: SOR/2005-313 section 17 (current to 2026-11-12): on a crossing of
  more than 5 hours, the mandatory 8 consecutive hours off may be made up of
  sleeper berth rest while waiting at the terminal, in rest accommodations
  aboard and at a rest stop within 25 km of disembarking, recorded as
  sleeper berth, with the crossing and accommodation receipts kept.
  <https://laws-lois.justice.gc.ca/eng/regulations/SOR-2005-313/FullText.html>.
  No route here touches Canada; a Canadian crossing applies it.

## What Brief C adds

Loads that ride a ferry, company drivers included: the truck drives to the
terminal between `Booked` and `Waiting` and the career saves there, so the
passage state becomes a save field (regenerate
`profile_integrity_invariants.json`). The operator's limits apply then: no
trailer over 48 feet, no vehicle over 70 feet on the Bellingham ships or 60
feet on the Aurora and the day boats, 70,000 pounds gross on the ramps.
