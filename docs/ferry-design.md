# Ferry passage

A ferry is a time jump (owner ruling, 2026-11-30: "All the ferries may need a
time jump. It's a truck sim."). The truck boards at one port and the career
resumes at the far port's ferry terminal when the ship docks. Nothing is
driven aboard.

This is a contributor document; `[skip changelog]` applies to it alone.

## Data: `data/ferries.json`

Loaded by `ff_core::data::ferries`, checked when the world loads (a broken
file stops the world loading, and the error names the operator, port or
route), baked into `world.ffdata` as a text section.

The file has the game truck's two lengths, then one block per operator:

- `tractor_length_ft`: day cab and sleeper lengths for the fare. Assumed:
  the game keeps no tractor length.
- `loaded_length_ft`: the overall length any truck under a load is booked
  and charged at (the WB-62 with a 48-foot trailer, read).
- `operators`: a list. Each block has:
  - `operator`: as spoken ("Alaska Marine Highway").
  - `currency`: `USD` or `CAD`, the currency its fares are published in.
  - `load_limits`: `max_trailer_ft` and `max_gross_lb`, each sourced.
  - `freight`: which freight its ships carry under a load, `road_list`
    (the default, the Alaska Marine Highway's rule below) or
    `all_but_placarded`. A route may name its own (`freight` on the route).
  - `border_loads`: whether a load may ride when its two ends, or its
    ports, are not all in one country. Off by default; whoever builds an
    operator's cross-border lanes checks the customs side and turns it on.
  - `ports`: the operator's code (BEL, HNS, ...), the map city key, the
    terminal's real name (spoken as where the truck is parked), and an
    optional sourced `position` (`lat`, `lon`) kept for later work; the
    drive parks at the port town and does not read it. A port code is
    unique across operators.
  - `routes`: one per direction, between two of the operator's own ports,
    with:
    - `check_in_minutes`: the operator's vehicle check-in before sailing.
    - `fare`, in the operator's currency. The vehicle part is either length
      `bands` (`up_to_ft`, `amount`) with `per_foot_over` past the last
      band, or a `length_rate` (`base`, `per_unit`, `unit` of `m` or `ft`,
      and `up_to`, the longest vehicle in that unit). The operator's own
      numbers and unit are stored; the game works the total out for the
      truck's length. The driver is `driver`, a separate charge, or
      `driver_included: true` when the vehicle fare covers the driver.
      `surcharge_percent` (its own source) is added to the whole fare.
    - Its timetable, in either or both of two shapes:
      - `sailings`: seasons on the 2026 calendar: `valid_from`,
        `valid_to`, `weekdays`, local `departs` time at the departure port,
        `crossing_minutes`, and `every_weeks` with an `anchor` date for
        alternate-week patterns. Each season has its own source and kind,
        so a month the operator has not published can be an assumed repeat
        of a read one.
      - `day_patterns` and `calendar`, for an operator that publishes a
        calendar of pattern days (BC Ferries). A day pattern has a
        `name`, its `departs` times, `crossing_minutes` and a vehicle limit.
        A calendar entry gives a pattern to the dates `from` to `to`, on
        every day or the listed `weekdays`, with its own source and kind
        (an assumed holiday says so). The first entry that holds a date
        decides it, so a holiday is listed before the season around it.
    - `no_sailing`: dated breaks (a ship in overhaul).
    - `gap_note`: why a seasonal route may go more than 14 days without a
      sailing.

Every record carries `source_url`, `access_date` and `kind`: `read`,
`derived` (the `note` names the input and the arithmetic) or `assumed` (the
`note` gives the reasoning). The loader rejects a derived or assumed value
with no note, a route with no sailing in some 14 days (over two laps of
the year, for each of the seven weekdays the year can start on) that is
neither a declared break nor explained, an unparsable time, a fare that is
not positive and rising, a fare with both bands and a length rate, a fare
with no driver charge that does not say the driver is included, a calendar
entry naming a pattern its route lacks, a port code listed twice, a route
between another operator's ports, and a port that is not a map city.

The terminal speaks a fare in the operator's currency ("Board for 420
Canadian dollars"), as a Canadian toll booth speaks its own price. The
career pays in US dollars: a Canadian fare is converted at the game's one
rate (`enforcement::CAD_PER_USD`), and a load's fare, its pay and its
settlement line are US dollars.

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
  Under Canadian rules at boarding, a passage whose crossing is over 5
  hours is logged as sleeper berth, the wait at the terminal with it
  (`passage_duty_status`, one table and its test). The rules at boarding
  are those of the boarding port's province or state (`boarding_rules`),
  not whatever the logbook last ran under. Assumed: the driver books
  the berth or cabin the rule asks for. A shorter crossing, and any crossing
  under US or Alaska rules, is off duty. The lines that say the span name
  which it is: "off duty" or "in the sleeper berth".

## Loads that ride a ferry (Brief C)

A ferry load is one job whose delivery is two drives with a passage between
them. The ferry edge is not a leg: nothing is added to the road graph, no
route holds a crossing, and every saved trip still rebuilds from its city
list.

### The route rule

`ff_core::models::jobs::ferry_lane` derives the ferry lanes for an origin
from `data/ferries.json`: the road to a port, one crossing, the road from the
far port. A route counts only when one of its sailing patterns carries a
truck at its loaded length and the route back does too
(`route_carries_loads`); the data decides, never a port name. Today that is
every Bellingham ship route between Bellingham, Ketchikan, Juneau, Haines and
Skagway, both ways. The day boats (Haines and Skagway, Juneau to Haines and
Skagway, Whittier and Valdez) take 60 feet, under the loaded 69, so they
carry none. Driven miles are the two road parts; the crossing counts none.

The lane law is the road board's (`LaneAuthority`, `cross_border::lane_kind`)
on the two ends' countries. With both ends in one country, the lane leaves
it when a road part does or when either port is in the other country, and
then it is a transit lane. So a Canadian carrier hauls between two
Canadian towns across the water at home, and a US carrier never does
(cabotage). An operator that does not carry border loads
(`border_loads`, off for the Alaska Marine Highway) has its lanes' two ends
and two ports all in one country; with it on, a load from the lower 48 to
Newfoundland is a border lane, with customs on the road part that crosses.

A lane joins two towns in one country, or two countries where the operator
allows it (Brief D, the ferry foundation). With a road between them, the lane
is built only when its driven miles are fewer than the road's
(`ferry_saves_road`, a row of `lane_mode`'s table), so a ship never stands
in for a road it would make longer: Haines to Skagway by way of Bellingham
is never posted. Where no road joins them,
because one end is a town with no road (Juneau, Ketchikan), the lane is the
only way. Of the lanes that qualify, the fewest driven miles wins, the
shorter crossing breaking a tie. The Alaska Marine Highway carries no
border loads, so a Canadian town is never an end of its lanes; the
Whitehorse to Juneau run through Skagway is left for later (ROADMAP).

"A town with no road" is derived in one place,
`FerryData::ferry_only`: a ferry port whose town has no road neighbours. The
board, the terminal rows and the agent server's `ferry_state` all ask it.

Islands with roads of their own (Newfoundland, Vancouver Island) are road
parts (`World::road_part`, `same_road_part`, `on_mainland`): the road
graph's connected parts, derived once per world, the mainland being the
part with the most towns. Two towns in different parts have no road
between them, so the board's road candidates, the reposition fallback and
"Drive to a nearby city" never cross; only a ferry lane joins them. No
carrier hires off the mainland (`hiring_terminal_city`), so no career
starts there and no home terminal is there; a town no road reaches is the
smallest such part. The agent server's `status` says "off the mainland" for
an island town, and names each route's operator.

`lane_mode` is the dispatch rule, one function with a test table: the road
when the road is permitted for the carrier and inside the level's mileage
cap, else the ferry when the ferry lane is permitted and its driven miles
are inside the cap, else the load is not posted. A load whose road is
permitted and inside the cap never goes by ferry.

Where the cap on the lane is the carrier's own run band (every lane but a
highway carrier's run out of its home state or home), the miles the freight
travels, the sea included (`FerryLane::freight_mi`), must also fit the run
band's longest run (`ferry_option`, director's ruling 5). A run band is the
area a carrier's trucks work in, and a crossing takes the truck out of it: a
local drayage carrier at Bellingham posts no load to Skagway. A highway
carrier's lanes out of Alaska and home are capped by the level alone and
keep the driven-miles test.

Every rule here asks the driver's lane authority (`LaneAuthority`), the same
one the road board asks: a company driver's or leased owner-operator's is
their carrier's, an independent's is their own. An independent has no run
band, so ruling 5 never applies to one, and crosses Canada only with
Canadian authority. Without it, no ferry lane opens from Anchorage or
Fairbanks, since the road to Haines and Skagway runs through the Yukon. The
ferry relay and ruling 3 ask the same authority.

Which freight rides is the route's freight rule
(`FerryData::route_freight`), on one trailer no longer than the operator's
`max_trailer_ft`, never placarded (`cargo_rides_ferry`). Under
`all_but_placarded` any freight the road lane takes rides. Under
`road_list`, the Alaska Marine Highway's rule, it is the road freight list
for loads between Alaska and the lower 48 (flatbed freight, food and
refrigerated freight). Every lane to or from a
town with no road counts as Alaska to the lower 48 for this list, Ketchikan
included, so Juneau and Ketchikan take and send the same freight as Haines.
Haines and Skagway gained a sourced grocery receiver each so that food has
somewhere to go; a town with no sourced store for a cargo gets none. The
mileage caps do not bend for a town with no road: the sea miles count against
a run band as anywhere else (ruling 5).

A load home ends where a road reaches (Brief D, ruling 1). Away from its
highway home state a carrier posts only loads home, and a load home never
ends in a home-state town no road reaches (`lane_cap_mi`): the two towns
took 45 to 78 of every 100 loads on Chatanika's lower-48 board, a board
that exists to bring the driver home. Where a run out asks whether a load
home waits (`run_out_has_load_home`), a run out from Juneau or Ketchikan
counts a load home to the home-state road towns its ship calls at (Haines
and Skagway), not to the town itself. Inside the home state nothing
changes: Chatanika hauls to Juneau and Ketchikan from Haines and Skagway as
in-state loads.

The in-state freight rule (`ships_in_state`, the 2026-11-25 ruling) treats
a lane to a town no road reaches like any other in-state lane: a marked
site's spread is the in-state candidates, and Juneau and Ketchikan are
candidates wherever a ferry lane reaches them. In practice no marked site
ships there, because the marked sites (the Port of Alaska, the Seward dock
and yard, the Kenai and Valdez terminals) ship container and general
freight, which is not on the ferry's freight list. Of the Haines and
Skagway sites, only Haines Packing Company ships to the two towns (food and
refrigerated, to the Safeway and Fred Meyer stores); Alaska Marine Lines
in Haines and Skagway ships general freight and Petro Marine fuel, neither
of which rides. Haines's road hinterland is the Yukon, so that fish
reaching Juneau's and Ketchikan's stores by sea is assumed, and the site's
source note says so.

### Limits, with their source

- Trailer at most 48 feet, gross at most 70,000 pounds, 70 feet overall on
  the Columbia and Kennicott, 60 feet on the Aurora, LeConte and Hubbard:
  the AMHS policies page and its Vessel and Vehicle Weight Restrictions
  sheet, read, one vehicle limit per sailing pattern in `ferries.json`.
- Loaded overall length 69 feet: AASHTO Green Book 2018, Table 2-4a, the
  WB-62 design vehicle with a 48-foot trailer, read. Under 70, so a loaded
  truck fits the Bellingham ships and not the day boats.

### The booking and the deadline

The board books each ferry load on the first sailing the truck can make: the
pickup, check-in and loading, then the road to the port at the deadline
estimate's pace (`FerryLoad::to_port_h`, rests included). The deadline is the
booked sailing's docking time plus the road after it, slack in
(`after_road_h`). A cached board is rebooked when it opens, so an offer never
names a sailing that has gone by.

The first drive ends at the terminal; its destination is the terminal's
name and the receiver waits in `FerryLoad::final_stop`. Arrival checks in
(`check_in`): on time, the booking becomes `Waiting`; past the cutoff, the
truck is rebooked on the next sailing it can make. The deadline does not
move, so the load runs late. Boarding runs the passage through the shared core
(`apply_load_passage`), restores the final stop, takes the first drive's
hours and the span off the deadline, and starts the second drive at the far
terminal. Which drive is running is read off the passage: `Booked`,
`Missed` or `Waiting` is the road to the port, `Landed` the road from it.
The passage state is saved inside the job in `active_trip`, so a quit at
the terminal resumes there on the same sailing.

### The money

The shipper pays the fare inside the load's pay: the offer is priced on the
driven miles, with the fare for the loaded truck added. A company driver's
pay is the share of the pay without the fare, and the carrier buys the
ticket. Under a load the fare is never paid at the window (director's
ruling 4): it is settled with the load, as tolls are, on its own settlement
line, "Ferry fare" (`settlement::carrier_accessorial_charges`, once the load
has crossed). It is not a toll and never reaches the Tolls line or a toll
total. An owner-operator's cash pays it at settlement; a company driver's
settlement speaks the line and moves no money. With a port at both ends a
load drives under a mile: its pay is the hookup fee and the level's minimum
times the market, plus the fare, and the board names only the ferry.
Odometer, fuel, wear and pay miles count driven miles only.

### The ferry relay

A company driver whose board has nothing they can take, with no relay and no
town by road (`fallback_reposition`), gets the reposition the carrier makes
anywhere else: the truck goes empty to the nearest town with a load for it,
here across the water (`relay::ferry_reposition`). It is derived from the
ferry data, never from town names: a route from here that carries a loaded
truck, to a far town that passes the same load check. Where several routes
qualify (Juneau and Ketchikan have up to four), the shortest crossing wins
and the soonest sailing breaks a tie (Brief D). The carrier pays the
fare; the driver's pay follows the assigned-reposition rule, which pays empty
miles driven, and none are driven. Accepting boards at once on the next
sailing, through the same shared core, with the carrier as payer. The truck
crosses with no trailer, so it is booked at the tractor's length
(`FerryLoad::empty`): the route must still be one that carries loads, and
the sailing is the first that takes the tractor, a day boat included
(Skagway to Juneau leaves the same afternoon instead of waiting for the
Bellingham ship).

### What a ferry load says (Brief D, ruling 2)

Job details say the two drives apart, in place of the trip line: "To the
ferry: about {hours} driving hours." with the trip line's endings (break,
one sleep, several sleeps, the co-driver for a team load), then "After the
ferry: about {hours} driving hours.", planned on a rested clock with no
ending. A part under a tenth of an hour has no line. Dispatch's fit is
unchanged. The settlement's route names the crossing: the road to the port,
"the ferry to" the far port town, then the road after it without that town.
The first drive's towns ride across in `FerryLoad::to_port_cities`, so a
save and Continue speak the same line.

### Towns with no road (Brief D)

Juneau and Ketchikan are on the map with no road leg. Each is a city record
with its sourced sites (diesel, a grocery receiver, a seafood shipper, and in
Ketchikan a building-materials yard), and each site's approach starts at the
ferry terminal: a plain approach record in `local_approaches.json` whose
miles are measured along the OpenStreetMap roads from the terminal and
labelled derived. Facility streets are not built for them, since that tool
routes Canadian towns only (ROADMAP).

No carrier hires in a town with no road (`carriers::hiring_terminal_city`),
so neither is a home terminal, a new career's start, or a carrier move
opening. A company driver there still gets dispatch's assignment below level
8 and, with nothing to take, the ferry relay. The terminal hides "Drive to a
nearby city without a trailer" there, since no road leads anywhere.
