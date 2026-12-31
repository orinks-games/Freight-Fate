# Trains along the road: design

Written 2026-12-30 for the owner's review. Nothing in this file ships in
2.0. The work lives on its own branch and merges only on the owner's word.

## Summary

The trucking map gains the railways near its roads. A simulated train can
run on a real track beside the truck, pass over or under the road where the
real track does, and stop the truck at a real grade crossing. Each train is
placed in the world and heard from where it is, the way traffic is.

Train traffic is simulated. The game never claims a real train is at a real
place at that moment. How often trains run on a line comes from published
counts where they exist.

Three rules hold everywhere:

1. A train blocks a road only at a crossing the data says is at grade and on
   that road.
2. The truck always has room to stop.
3. A train is heard, not announced. The one spoken call comes only when
   the truck must stop.

## Where the facts come from

Railway facts come from the rail map that Freight Fate: Locomotive builds.
The proposed file format is in
[rail-road-export-proposal.md](rail-road-export-proposal.md). The trucking
game reads that format and nothing else, so a region can be added whenever
the Locomotive map worker delivers it.

Until the first real region arrives, two files stand in:

- A synthetic fixture, `crates/ff-tools/fixtures/rail-road-export/v1/`. It
  describes no real place.
- A small real sample for Nebraska and Kansas, built by the trucking side in
  the same format from two public federal layers: the FRA crossing inventory
  and the North American Rail Network lines.

## What was found before designing (2026-12-30)

The federal crossing inventory was read along twelve Nebraska legs. Raw
output is in the project files under `train-activity/probes/`.

- US-30, Columbus to Grand Island, runs 35 to 80 metres from the Union
  Pacific main line for about 35 miles. Forty inventory crossings lie within
  80 metres of the highway. None is on US-30. A match by distance would put
  forty false crossings on one leg.
- The same leg starts on a bridge over that line. The inventory lists the
  bridge as a crossing, with position "RR Under".
- One county road crossing sits 3 metres from the line of US-385, a road it
  is not on. Inventory coordinates are approximate, and the trucking map's
  leg lines are simplified to within 30 metres.
- Real crossings on a leg's own road do exist. US-77 crosses the Union
  Pacific main line at grade (crossing 813785H: gates, 60 mph, 35 trains a
  day).

Distance cannot decide. The matching rule below follows from that.

## Matching a railway to a road

`cargo tools rail-layer` reads the export and writes `corridor.rail` on each
leg. It attaches three kinds of record.

**A crossing at grade** is attached only when all of these hold:

- The record says `at_grade` and `public`.
- The segment's traffic is `freight`, `shared` or `passenger_only`.
- The record's road is the leg's road: its route number equals the leg's
  highway at that mile, or its OpenStreetMap way is one the leg follows.
- The segment's line crosses the leg's line within 60 metres of the
  crossing point.

**A separation** (the track passes over or under the road) is attached when
the record says `rail_over` or `rail_under` and the lines cross. It never
blocks. A train there is heard above or below.

**A stretch beside the road** is attached where a segment with trains runs
within 800 metres of the leg for at least half a mile. It stores the side
(left or right in the leg's forward direction), the distance, and the
public crossings on the track along it. The train sounds its horn for those
crossings. They never block the truck.

Where the lines cross and no record says how, nothing is attached. The tool
lists the place in its report. A crossing is never assumed at grade.

Every stored value carries its kind: `read`, `derived` or `assumed`. The
tool prints the share of assumed values and stores it in the layer's
`meta`. Records are screened when the game loads the layer, not deleted by
the tool.

Street chains (the streets between an exit and a facility) take crossings
the same way. A crossing becomes a control on its street segment, beside
stop signs and signals.

### Reading Locomotive's export

Locomotive's map worker published `ff-rail-export` 1.0.0 on 2026-12-30
(`orinks-games/freight-fate-rail`, commit `72fa7eb`). Its sample covers New
Jersey and Philadelphia: 7,492 level crossings and 14,557 track segments.
It is built from OpenStreetMap through Overture Maps, under the ODbL. The
game must show the credit "© OpenStreetMap contributors, Overture Maps
Foundation".

The table says what the matching rule needs, what version 1.0.0 gives, and
what the trucking game does about each gap.

| The rule needs | Version 1.0.0 gives | Until it changes |
|---|---|---|
| The crossing is at grade | Level crossings only (`kind: level`). Locomotive's own check found 10 of 711 in a Philadelphia test box (1.4 percent) are really at a bridge, a tunnel or a difference in level. | `level` alone is never trusted. A level crossing inside a bridge or tunnel part of its segment is treated as a separation and listed. A crossing blocks only where a second source says at grade as well. |
| The crossing's road is the leg's road | The road's Overture id, class and name. No route number and no OpenStreetMap way. | No crossing from this export blocks a road by itself. In the United States the federal inventory names the road. Elsewhere crossings wait. |
| Track over or under the road | No record. Each segment lists the parts of its length on a bridge or in a tunnel. | Derived: the leg's line is intersected with the segment's line. On a bridge part, the track is over. With no level crossing at the place, the two are separated. |
| Trains run on the line | `freight`, `shared`, `passenger`, `heritage`, `out_of_use` or `unknown`, from map tags | `unknown`, `out_of_use` and `heritage` lines get no trains. In the United States the federal layers say more. |
| Gates, lights, bell, quiet zone | Nothing | Read from the federal inventory in the United States. Elsewhere assumed passive, and labelled so. |
| How many trains a day | Nothing, by design | Read from the federal inventory where it has counts. Otherwise assumed from the line's kind, and labelled so. |

Three additions were asked of Locomotive: the road's route numbers and
OpenStreetMap ways on each crossing, the crossing's own OpenStreetMap node
with its warning tags and national crossing number, and sample squares for
Nebraska and Kansas.

The same check found wrong traffic tags on 4 of 88 lines sampled worldwide,
for example a busy shared line tagged passenger only. Traffic from map
tags is stored as assumed, never as read.

No train runs on Locomotive's word alone (director, 2026-12-30). Its
1.4.0 notes say that much of its "verified" freight rests on an operator's
statement about its whole network. A Locomotive track is treated as a
federal line outside the squares is:

- a federal row counts it: its read or derived trains;
- no counted row, but a federal line in service runs with it: the class
  count, assumed, which never makes a crossing block;
- neither: no trains, with the reason `locomotive_traffic_alone`, counted in
  the layer's meta.

A traffic, state or basis word the reader does not know runs no trains and
does not fail the read.

About a quarter of the sample's crossings are on lines whose traffic is
`unknown`, and another quarter are out of use. A third of its segments are
`unknown`.

### Train counts and heritage lines

These rules were set by the director on 2026-12-30.

- A grade-separated federal row reporting 0 through trains by day and by
  night is no count. It is stored with no trains per day.
- FRA counts passenger trains inside its through count. Its guide to the
  inventory form (Part II, Item 1.A) says "passenger and commuter rail
  train movements are considered to be thru train movements". So a line's
  total is its through count, and passenger trains count toward blocking
  once, never twice.
- A row whose passenger figure is above its through count contradicts
  itself. The passenger figure becomes its total, and the manifest lists
  it in `passenger_counts.rows_above_through`. The Northeast Corridor's
  531574F reads 0 through trains and 173 passenger trains a day. Its day
  and night split is assumed (an even split) and stored as `split=assumed`.
- A row at grade with no count of its own and only an assumed line count
  keeps 0, as before. The passenger rule does not raise it: a crossing's
  own row decides its own verdict.
- A line with no counted row on it or its subdivision takes assumed counts
  from a table by its class (main, passenger, branch, industrial, yard).
  The table and each figure's source are in the export manifest's
  `assumed_counts`.
- Passenger trains are counted apart from through trains, and never
  assumed. Each US row's figure is read from FRA's current crossing
  inventory (public domain), joined by crossing number. A line's figure is
  read where every row on it states one, derived where only some do or
  from its subdivision, and absent otherwise. A line with no figure runs no
  passenger trains. A figure on a line NARN marks with no passenger service
  is kept and listed in the manifest's `passenger_counts.screen`.
- The traffic word follows FRA's read or derived counts: no passenger
  figure is `freight`, a figure below the total is `shared`, and a figure
  equal to the total is `passenger_only`. Where NARN or Locomotive gave
  another word, the line keeps it in `traffic_conflict` (`narn_freight`,
  for example). The read count wins.
- An assumed count never makes a crossing at grade block. A crossing blocks
  only on its own row's count, or a count derived from counted rows on its
  line.
- A line that any source calls tourism, heritage or preserved runs no
  trains. Its records stay, out of use, with the source named in
  `conflict`. The mark spreads to every track of the same federal line.
- The layer's meta keeps the share of lines with assumed counts
  (`assumed_line_share`).

### OpenStreetMap readings

Every OpenStreetMap reading the layer keeps comes from one railway cut of
the planet file, not the live API (brief 04). The cut, its commands and
its checksums are in the project's `train-activity/osm-cut` folder.
`cargo tools rail-layer --osm-cut DIR` takes every reading again from it:
the track at each record, the level crossing nodes, and the `ref`, `name`,
`oneway` and `highway` tags of the legs' ways. The readings carry the
planet's date. Rebuilt from the cut of 2026-12-21, the six written regions
came out with every leg unchanged.

- A national inventory's row at grade blocks only where OpenStreetMap has
  a level crossing node within 60 m of it: Transport Canada's rows and,
  since brief 04, the FRA's. A federal row on track a source calls out of
  use is left as it is, since it cannot block. Rows without a node are
  listed in `data/rail_export/unconfirmed-crossings.md`.
- A crossing object may carry `conflict`, a record kept but never
  blocking, screened at load. `motorway_at_grade` is the first such
  reason (director, 2026-12-30). Where the leg's way at a crossing is
  `highway=motorway`, the crossing blocks only if its level crossing node
  lies on a road way whose ref or name is the leg's road there. The map
  then says this road and this track share the node. Otherwise the
  freeway bridges the track and a frontage road crosses: the record is
  kept, named, and screened. The road ways through every level crossing
  come from the cut's `crossroads.osm.pbf`, kept per row in
  `osm-railway.json.gz` (`level_node_roads`). In the six first regions all
  three crossings on a motorway share their node with the leg's road, and
  still block.
- A county road is a road class of its own: "CR 470", "CR-470",
  "CR470", "County Road 5" and "CNTY 12" all read as county road 470, 5
  or 12 (director, 2026-12-30, after the Wildwood row fra:625284K on
  CR 470 failed to match the CR 470 the leg follows). "CO" is never read
  as a county: it is Colorado's state route prefix. "Road" between a
  class and its number is filler, as "Highway" is ("State Road 100").
- Where the federal track is drawn off, its crossing of the leg's line can
  lie 60 to 150 m from a record that sits on the line itself. Then the
  road is read at the record's own place, and the crossing stands only if
  the leg's line crosses the map's track through the record's own level
  crossing node, within 60 m of the record (director, 2026-12-30: Broad
  Street in New Bern, fra:722701H, whose federal track crosses the line
  from Greenville 149 m away).
- A way's `ref` is a list ("16;20", "I 25 Business;US 20"). In Canada
  its items are bare highway numbers, read as the leg's own Canadian ways
  are, so "16;20" on Railway Avenue in Yorkton is Highway 16. A business
  route is a different road from its Interstate.
- A business, alternate, bypass, spur, truck or loop route is a
  different road from its parent, whether the kind is written before the
  number ("Business US 20") or after it ("US 20 Alt"). So is a lettered
  route written onto its number ("US 14A", "SH 64D", "I-35W", Oklahoma's
  "SH 3E"). It matches only a leg whose own ways carry the same kind.
  Colorado's federal rows are the exception: "US 385C" is the Colorado
  DOT's code for a piece of US 385, so the letter is taken off (derived
  from the department's route field, three digits and a letter).
- A crossing's road agrees by either of two tests (director, 2026-12-30,
  after the review of batch 1). By text: the row names the leg's own road
  at that mile, with a level crossing node within 60 m; a variant of the
  leg's route, or a name the leg carries only through the 0.2-mile slack
  across a gap in its way list, is not a text match. By the map: the leg's
  line passes a level crossing node within 30 m (the calibrated
  carriageway offset); that node lies on a road way carrying the leg's ref
  or name there, or a business or other variant of its route, never a
  frontage or service way; and a counted national inventory row at grade
  lies within 15 m of the node (the reviewer's reach). Then the row's road
  text does not matter, and `matched` says `road_text_disagrees`. On the
  first fourteen regions the rows the map's test placed lie 0.5 to 11.6 m
  from their node; rows placed by text, median 3.4 m, 90 in 100 within
  16 m. The road ways through every node (their tags) and its tracks
  within 150 m are kept per row in `osm-railway.json.gz`
  (`level_node_ways`), gzipped. Road shapes are read from the cut only for
  the batch reports' trace, never kept: no rule reads them.
- The map's test uses only the map: the leg's line must cross the map's
  own railway way through the node, where the node explains the crossing
  by the offset and the angle (as node placement does), and that way's
  own tags must not call it disused, abandoned, tourism or preserved. A
  row whose federal track never reaches the leg's line is placed at the
  node. A way carrying a business or other variant of the leg's route
  counts only where the leg's line runs through the crossing on it: its
  node within 15 m of the leg's line (`VARIANT_NODE_M`, calibrated: real
  variants 0.0 to 12.8 m, the two I-25 frontage nodes 16.8 and 24.2 m;
  the largest distance over 200 m each side did not separate them, since
  the leg often turns off the business route near the crossing), and
  never on a leg way tagged motorway. A way that
  carries the name the leg has here only through the slack, where the
  row names it too, counts as `name_by_slack`.
- A line a source marks tourist whose every train is a passenger train is
  a tourist railway: no trains, conflict `tourist_passenger_only` (the
  Durango and Silverton, which OpenStreetMap tags no tourism or heritage).
  The verdict spreads along the railroad, the segment's `operator`: every
  piece of it carrying the tourist mark runs no trains. A railroad with a
  piece whose read or derived count is above the passenger trains it
  states, on a piece with no tourist mark, runs freight, and nothing
  spreads there. A tourist-marked piece is no evidence of freight: Conway
  Scenic's one such piece (3 trains against 2 passenger, derived) is
  marked tourist, so Conway Scenic runs no trains. Railroads that keep
  their trains: BNSF, which lends two
  pieces near Duluth to the North Shore Scenic, and Delaware-Lackawanna,
  which runs Steamtown trips (8 trains against 4 passenger on a piece). A
  piece that states no passenger figure says nothing of the split: the
  Durango and Silverton's rows count 4 to 8 through trains and no
  passenger figure. A federal row at grade whose newest inventory
  revision states Freight among its types of train service is freight
  evidence too, on a piece with no tourist mark (director, 2026-12-30,
  batch 5 review). On a piece of its own, such a row means the piece is
  not tourist only, whatever its passenger figure. The Arkansas and
  Missouri runs excursions and freight, and its US 412 row at Springdale
  (fra:667177L, 2 trains a night) now blocks. Great Smoky Mountains,
  Knoxville and Holston River and CTSR keep their trains the same way;
  Conway Scenic and the Durango and Silverton state only Tourist/Other
  and stay silent.
- A federal row whose position lies on another state's line, more than
  50 km from every kept line of its own state, contradicts itself and is
  left out (`rows_off_their_state` in the manifest). In the 2026-10-09
  release, Michigan rows sit in Newark and Philadelphia and New Jersey and
  Pennsylvania rows sit in Detroit.
- A frontage or service road ("E I25 FRNTGE RD", "East Service Rd")
  matches the leg only by its own name, never by the freeway's number.
  Batch 1 found two I-25 frontage crossings in Colorado blocking the
  freeway that way.
- A leg's way list comes from its lane segments, and a way with no
  `lanes` tag leaves a gap, often the short piece at a crossing (the
  reviewer's batch 2 misses: Marion, Fond du Lac, Muncie, Rockford). The
  archive holds the leg's line as points only, so the road there is
  derived from the line and the map (`follow.rs`): at each level crossing
  node within 15 m of the leg's line, the line is sampled every 5 m for
  100 m each side, and a sample follows a road way within 15 m of it that
  runs within 30 degrees of its heading. A road followed for 40 m or more
  is the leg's road within 0.05 mile of the node. Service, path and
  frontage ways never count, and a road that only crosses the leg counts
  for nothing. A match that holds only by such a road says
  `road_followed` and the metres followed, so it can be judged again
  without the planet cut. Calibrated on 4,070 nodes where the leg's own
  ways name the road (batch 3 report). Both bounds are calibrated, not
  assumed. At 40 m the follow names that road at 83 in 100 and names
  nothing at 7. The shortest real gains, Vineland's Wood and Elmer
  Streets, follow 40 m, and the next is 65 m, so any bound from 45 to
  65 m would drop only Vineland. Every row the follow makes block has a
  node naming its road within 12.3 m of the line, so the 15 m node bound
  moves no verdict, and the two I-25 frontage nodes that must stay off
  sit at 16.8 and 24.2 m. The follows are kept in `osm-railway.json.gz`
  (`leg_follows`) where they add a ref or name the leg's own ways do not
  give, so `--check` runs offline.
- Two records at one place: a record on this carriageway before one by
  the other, a text match before a map test, then a counted row before
  one with no trains, a road before a bike path, then the row nearer the
  leg's line, on the road the line drives (director, 2026-12-30:
  Mansfield keeps fra:502661F, Madison fra:391714S, Kenosha fra:176844Y).
- Stops sit at the crossing (director, 2026-12-30, `stops.rs`). A federal
  or Transport Canada row is first placed where the leg's line crosses the
  record's track, which the federal layer can draw tens of metres off. The
  record's own node is the level crossing node within 60 m of the record
  and 30 m of the leg's line nearest that first place, and the stop moves
  to the place on the line nearest it, looked for only within 0.15 mile
  of one pass. A line that passes one crossing twice attaches the record
  to the first pass the truck meets (director, 2026-12-30): Topeka to
  Lawrence, fra:813842U, moved from mile 23.31 to 18.97. That leg's line
  runs 4.3 miles out and back through Lecompton, a fault in the route
  itself, which this layer leaves alone. With no such node the stop stays
  on its pass, and a record by the other carriageway keeps the place its
  own rule gave it. No stop may lie
  more than 60 m along the line from its node, or from its record when it
  has none; one that does is kept as the conflict `stop_far_from_record`
  and never blocks. The move changed no verdict when it was made.
- A separation record of the same track at the same place makes a
  conflict with a row at grade only when it names the row's road or the
  leg's road, or names no road. One that names another road says nothing
  about the crossing (director, 2026-12-30: Hyannis Road in Barnstable,
  fra:536713R, blocks beside a farm road bridge 44 m off). Directions are
  left out when names are compared, so Marion's separations on State
  Street still hold its N State Street rows as conflicts.

- The way the leg's line follows across the track (director, 2026-12-30,
  batch 5 review, `across.rs`). At every level crossing node within 30 m
  of the line, the ways the line follows within 15 m, where it crosses
  that node's track, are read from the cut. Each holds the node, holds
  another level crossing node, or crosses the track with no node shared
  (a bridge, a tunnel, a layer, or nothing said). A crossing never blocks
  where every such way is separated from the track, or where the line
  follows ways of both kinds; the record is kept as the conflict
  `followed_way_separated` or `followed_way_both`. Where the line follows
  the way through the row's own node, within 15 m of the line, that way
  is the leg's road there, a frontage road or a ramp too, but never a
  service way or a path. The map test's node bound from the line is 15 m.
  At Westbank (fra:928816A) both legs ride the expressway bridge over the
  track, and the level crossing is on LA 23 below it.
- The leg's way list is the second source (director, 2026-12-30). The
  game names the road from the list, so a truck it calls I-10 is never
  stopped. Where a way of the list at the crossing's mile crosses the
  node's track separated, nothing blocks: the conflict
  `way_list_separated`. A place of both kinds blocks only where the list
  holds the way through the node and no separated way, and the way
  through the node is the nearer to the line; no threshold. On a
  motorway the road is the list's alone: a road only the line follows
  does not make the node's road the leg's. A gap in the list vetoes
  nothing. The list's way ids come from the legs' own map date, so a way
  split or renumbered since then reads as not listed.
- The way list is a lanes summary: one way id per run of equal lanes,
  and a run can name one way for 60 miles (Shreveport to Ruston, 9.5 to
  68.9, one I-20 way). So a listed way speaks for the road at a crossing
  only where it lies at the crossing, within 150 m of the node (director,
  2026-12-31). Elsewhere the list is a gap there. For the motorway rule
  a listed motorway also lies at the crossing where another way of the
  same motorway does, by route number, since a freeway's ways are split
  and renumbered (El Paso to Van Horn, fra:741614F, Missouri Avenue under
  I-10). This put back Vicksburg to Jackson (fra:310027P, US 51 South
  State Street) and Shreveport to Ruston (fra:302549S, Trenton Street).
- The map's test takes the row's node within 15 m of the row, or the
  node the stop rule links to it: the one nearest where the line crosses
  the track, within 30 m of the line (director, 2026-12-31: Madison to
  Chicago, fra:391714S, whose nearest node is on the other carriageway).
- A chord, a long straight piece of the archived line, can pass a level
  crossing by chance (Baton Rouge, a 3.4 km piece across the river). The
  piece's length was measured on the reviewer's labels: real crossings
  lie on pieces of 4 to 504 m, chords on pieces of 649 to 3,446 m. The
  bound does not separate the map, though: 133 blocking rows matched by
  the road the line follows lie on pieces over 575 m, most on straight
  rural highways drawn with few points (Hereford to Plainview,
  fra:275914J, on a 24 km piece of TX 194). No chord rule is applied.
- Route faults, where the way list and the archived line disagree at a
  crossing, left off and left for the leg's route to fix: New Orleans to
  Houston at the I-10 frontage (fra:762590C); Austin to San Antonio
  (fra:765743N, the I-35 frontage under the bridge its list names, which
  lies over the node); Laredo to San Antonio (fra:764341D); Muskogee to
  Fort Smith (fra:434513Y). Baton Rouge (fra:302924P) stays off by the
  motorway rule: I-10 lies within 150 m of its node. Kapuskasing's city
  point lies on the mill's private road, 580 m south of Highway 11, so
  the four legs from it start across the yard track (tc:7566); the
  private-way rule keeps that crossing from stopping the truck.
- An unjoined way says nothing (director, 2026-12-31). A way the line
  follows that crosses the track with no shared node, and no `bridge`,
  `tunnel` or `layer` tag, says nothing where it crosses within 30 m of
  a level crossing node on that track (the reach of a place): the map
  often leaves a level crossing unjoined. At Terrace (tc:14496) the
  Yellowhead Highway misses the Skeena Subdivision's level crossing node
  by 21 m, and Transport Canada lists the crossing at grade. Farther
  from any node, such a way stays separated.
- A private way is never the leg's road (director, 2026-12-31). A way
  the line follows that is tagged `access=private` or `access=no` counts
  neither as the road the line follows nor as the road through the node,
  unless `motor_vehicle` or `hgv` opens it (`yes`, `designated`,
  `destination`). Only the followed way is tested: Dothan's node
  (fra:733686N) is also on public Museum Avenue, and it blocks.
- A row that names a ramp ("Off Ramp - Hwy 15") loses its place to a row
  on the carriageway, unless the leg's line follows a ramp way there
  (Moncton, tc:49386 and tc:779262).
- A Transport Canada row with no count takes its line's median of the
  rows that have one, labelled derived (Huron Central, tc:49129).
- City track runs no simulated trains (director, 2026-12-31). The
  simulation has no light rail vehicle, so a record whose track the map
  tags `railway=light_rail`, `tram` or `subway` is stored with the
  conflict `light_rail` and never blocks. A main-line track within reach
  wins where the two share a corridor. The rule reads a crossing's own
  place only: a separation or a stretch beside the road is read at one
  point of a line that can run on for miles, and CN's line beside the
  Yellowhead out of Edmonton is read where the Capital Line runs with it. Edmonton's 82 Street crossing
  (tc:5272, 103 trains a day) is on the Capital Line, with no CN track.
- A Transport Canada row whose own `Location` marks it for removal ("Hwy
  4 Sb - Remove", "Removed", "duplicate to be removed") is stored out of
  use with the conflict `tc_marked_remove`. At Milk River (tc:51126,
  tc:51127) no newer source shows trains on the spur.
- A Transport Canada row may name a route by its old number. Alberta's
  Highway 44 between Highway 16 and Westlock was Secondary Highway 794
  until 1999, and the Alcomdale row (tc:32795) still says "Hwy 794". The
  layer reads such a row by the current number, from a table of
  renumberings, each with its source (`FORMER_ROUTES`).
- Known and left as they are: the Alaska Railroad's counts on the Parks
  Highway (fra:868343G, fra:868348R) are read from FRA, 16 and 4 trains
  with 5 passenger trains, and look high for a line with one Denali Star
  each way in summer; they are kept as read, marked here as suspect.
  Stockton's East Fremont Street second track (fra:856731W) is a known
  miss, 9 m from the stored fra:842785L at the same place.
- Values derived along a whole line (a line's train count from the
  median of its rows, its passenger count, its speed) take in every row
  on the line that a written region holds. Writing a new region can
  change such a value in a region written earlier, as when a line runs on
  into the new state (batch 4: Quincy's passenger count from 2 to 4). They
  settle only when every region is written, so each batch report lists
  every one that moved.

### Size

The layer holds only what touches a leg. The budget is 6 MB in
`data/world_source` and 1.5 MB in the baked container for the United States
and Canada. The pull request reports the measured size.

`data/rail_export`, the reading the layer is rebuilt from, must stay under
15 MB for the whole map (director, 2026-12-30). At 38 regions it held
6.86 MB: the region files 4.39 MB, Locomotive's copy 1.58 MB, the map's
readings 0.87 MB, the manifest 18 KB. Projected by leg miles to the whole
map: 12.8 MB. The size plan (measured on those 38 regions) dropped what
the layer never reads: a segment's `country`, `electrification` (always
"none") and `gauge_mm` (always 1435), and the copies of a record's id in
`source.id` and `ids.fra`. The country is in the region id, and the ids
are in the record's own id; the manifest's `dropped` note says so. Each
record keeps `verified`, `licence`, `region` and its source key and
release. The manifest is gzipped. Brotli would save another 1.6 MB but
adds a dependency, so it waits until the projection passes 13.5 MB.

## The simulation

Three state machines in `ff-core`, each with one `next(event)` and a
transition test table. The agent server's `status` reports each state. A
`scenario` can set them and `start_at` can stage a drive at a crossing.

### The crossing signal

| From | Event | To | The player hears |
|---|---|---|---|
| `Idle` | a train is due | `Warning` | The bell starts. Gates lower where the crossing has them. |
| `Warning` | the train reaches the crossing | `Occupied` | The train. The bell keeps ringing. |
| `Occupied` | the last car clears | `Clearing` | The train leaves. Gates rise. |
| `Clearing` | gates are up | `Idle` | The bell stops, then the sound a green light makes. |
| any | the truck is placed (staged or resumed) | `Idle` | Nothing. |

A crossing with crossbucks only has no bell. The train's horn is its
warning.

### Where the signal sounds from

A crossing record may list its warning devices. Each device has its
position as the source gives it, its kind (gate, lights, bell, or signal
when the source says no more), the source and the day it was read. It
also has two numbers derived from the position and the road: how far
along the road it stands from the track, and how far to the right of the
leg's direction. A negative number is the left. A device farther than
50 m from its crossing contradicts its own record and is screened at
load.

- **No mapped device.** The signal sounds from the crossing itself, on
  the road at the track. This is labelled "approximate: crossing
  centre". It is never put on the right, the left or a random side.
- **A mapped device with its side.** The signal sounds from the device.
  A trip that drives the leg the other way turns the numbers: past the
  track becomes short of it, and right becomes left.
- **A mapped device with no side,** such as a gate node drawn on the
  road's centre line. The distance along the road is used, on the road's
  centre. The label says the side is unknown.
- **Several devices.** The scene carries one signal per crossing. The
  device nearest the cab is chosen when the signal comes on, and the
  signal stays there until it goes off. A device with its side is chosen
  over one without.

The device moves the bell and the gates' sounds only. The call, the stop,
the hold, the citation and the hit are the same with or without one. A
crossing beside the route, a bridge and a stretch beside the road keep
their places. The agent server's status line names the crossing, the
label, the device's source and position, and where the signal sounds
from.

### The train

| From | Event | To |
|---|---|---|
| `Scheduled` | within hearing of the truck | `Approaching` |
| `Approaching` | its head is level with the truck, or on the crossing | `Passing` |
| `Passing` | its last car is past | `Departing` |
| `Departing` | out of hearing | `Gone` |

The horn is a small machine inside it: long, long, short, long, begun 15 to
20 seconds before a public crossing and never more than a quarter mile out,
with the last blast held until the locomotive is on the crossing (49 CFR
222.21). The horn stays silent where the record says quiet zone. Canada
uses the same pattern (Canadian Rail Operating Rules, rule 14 l).

### The truck at the crossing

`Clear`, `Approaching`, `MustStop`, `Stopped`, `Released`, and `Ran` for a
truck that drove through an active crossing. It follows the customs booth
machine in `sim/booth.rs`.

### Rules that keep it fair

- **Room to stop.** A train is committed to a crossing only while the truck
  can stop short of it with ordinary braking, or is already past. Otherwise
  the train waits until the truck has cleared.
- **Warning time.** The bell starts at least 20 seconds before the train
  arrives, as 49 CFR 234.225 requires of a real crossing. Seconds are real
  seconds at the wheel.
- **Where the truck stops.** Between 15 and 50 feet short of the nearest
  rail (49 CFR 392.10).
- **How long.** A stop for a train lasts 15 to 45 real seconds. A long
  train is drawn already part of the way across.
- **How often.** The chance that a crossing is active when the truck
  arrives is the line's trains per day times the time one train blocks it,
  and never more than 12 in 100. No more than one stop for a train in 10
  real minutes. No train stops the truck within 2 real minutes of a customs
  booth, a scale or an inspection.
- **Its own random stream.** Trains draw from their own random stream, seeded by the
  trip, the crossing and the hour. No other system's draws move.
- **The clock.** Near the truck a train runs on the same clock as traffic
  (`sim/traffic_clock`), so a pass lasts as long as it sounds.
- **Saves.** A train is never saved. A resumed drive starts with every
  crossing idle and no train within warning time.
- **The assists.** Cruise, the speed keeper and All assists treat an active
  crossing as a red light. They stop the truck and pull away when it clears.
- **Traffic.** Vehicles ahead stop at an active crossing where the traffic
  code can hold them. Where it cannot, the train is committed only when no
  vehicle is between the truck and the crossing.
- **Driving through.** A truck that enters an active crossing after it was
  told to stop waits for the outcome. Nothing is said and nothing is
  charged as it enters. If the train hits it, the collision is the whole
  consequence. There is no citation and no fine. Otherwise the red light
  citation comes once, with its fine or its warning, at the first of these:
  the truck is off the rails on either side, or the signal goes off. A
  truck that backs off with the signal still on is held short again
  without another call. It can still be hit if it enters again, but it is
  not cited twice for one train.
- **Each train is its own activation.** When a signal goes off, the
  crossing forgets the truck. The next train's signal starts afresh: a
  truck short of the rails is called and held, and a truck on the rails is
  told to clear it (design rules, 2026-12-30).

### Which train

A train's kind comes from its line. Freight is the default. A passenger
train runs only where the record confirms passenger service. Consists come
from a small table by line type: intermodal, unit coal or grain, mixed
freight, a short local, and passenger. Where a Locomotive route pack covers
the line, its services choose the consist. Length sets how long the pass
lasts, inside the limit above.

Speed is the record's timetable speed. A missing speed takes a default for
the line type and is marked `assumed`.

## Sound

On 2026-12-29 the owner moved all train sound and audio work to Codex
Cloud: the sounds themselves, and the playback and mixing code. This
section is the intent. `docs/train-sound-handoff.md` is what the sound side
builds against: the interface, the file ownership, the sounds to make and
the licence check. Where the two differ, the handoff is right.

Every source is placed where the thing is and follows it, as
`driving_traffic_sounds.rs` does for traffic.

| Source | Where | Notes |
|---|---|---|
| Locomotive engine | head of the train | Level by notch: working uphill or pulling away, easing otherwise. |
| Horn | head of the train | The pattern above. One horn model per region. |
| Locomotive bell | head of the train | Near crossings. |
| Cars rolling | the point of the train nearest the truck | A line of sound: it falls 3 dB with each doubling of distance, a single source 6 dB. |
| Wheel clatter | the crossing, or the nearest joint | One hit per axle group, timed from car length and speed. |
| Crossing bell | the crossing | From the bell's start to its stop. |
| Gates | the crossing | One sound down, one up. |
| The truck's own tires on the rails | under the cab | Each axle group as it crosses. |

- **Pitch.** Doppler follows the real closing speed, to a limit of 12
  percent.
- **Direction.** With headphones, each source goes through the head model
  already used for traffic (`Insert::Headphones`), by its bearing from the
  cab. With speakers it is panned.
- **Things in the way.** The cab window state muffles a train as it muffles
  the outside beds. A train in a tunnel is silent. A train under the road
  is low-passed. Buildings and terrain are not in the data, so town
  stretches take a fixed extra loss, marked as assumed.
- **Volume.** A new row, "Trains volume", beside "Outside sounds".
- **Speech.** Train sounds sit under the speech duck like every other
  outside sound.

Loudness and feel are judged by ear, by the owner or a listening reviewer.
The build measures levels and renders captures. It does not claim a
listening result.

## What the player is told

Final wording. Canadian careers hear "railway" where these say "railroad".

- The truck must stop for a train: "Train at the crossing." In Standard
  speech it is always spoken. In Quiet and Urgent only speech the bell or
  the horn carries it, as the light's sound does at a red light.
- A signal comes on while the truck is already on the crossing: "Train
  coming. Clear the crossing." No train can reach the truck sooner than 20
  real seconds after that signal came on.
- The warning is never silent (owner, 2026-12-29). Both lines are spoken at
  every speech level unless the sound side has said, in this drive, that
  its output can be heard. They are also spoken when "Trains volume" or
  the master volume is at zero, and at a crossing with neither a bell nor
  a sounded horn. A lost sound device, a headless run and a build with no
  train sounds all fall on the spoken side, because nothing has said
  otherwise.
- The crossing clears: no line. The bell stops and the green light sound
  plays.
- The status key while stopped: "Waiting at a railroad crossing."
- The truck drove into an active crossing and the train did not hit it:
  the citation names "a railroad crossing signal". It is said, and the
  fine is charged, once the truck is off the rails on either side or the
  signal goes off, not as it enters.
- The train hit the truck: "The train hit the truck. Total damage N
  percent." It interrupts, so it is heard at the moment of the hit. A
  truck the train hit is not cited and pays no fine for the run.
- A train beside the road, over it or under it: nothing is said.
- Learn game sounds gains "Train horn", "Crossing bell", "Train passing"
  and "Crossing gates".

One setting, in the sound section: "Trains volume".

There is no train mode and no switch (owner, 2026-12-29). Trains are part
of ordinary driving: a truck waits where a real crossing at grade is
occupied, and a train over or under the road is heard and nothing more.
The driver's assists, difficulty and speech settings apply as they do
everywhere else. An earlier draft had a "Trains" selector with "On",
"Sounds only" and "Off". It was removed, with the simulation paths that
hung on it. A settings file that still holds its key loads as if the key
were absent.

No new key. The keyboard and the controller reach the volume through the
settings menu.

`docs/ontology.md` gains "railroad crossing" (Canada: "railway crossing")
and "train".

## Sounds: what exists and what is missing

Candidates in the Locomotive repository, by its `CREDITS.md`. The source
page of each was read on 2026-12-30. The result is in
`docs/train-sound-handoff.md`, "Locomotive's sounds: licence check".

| Locomotive key | Stated licence | Use here |
|---|---|---|
| `horn/nathan_k5la`, `release/nathan_k5la` | CC0 | Freight and passenger horn, United States |
| `horn/leslie_s3l`, `horn/leslie_s5t`, `horn/wabco_e2` | CC0 | Older and short-line power |
| `horn/nathan_k3la` | made for Locomotive with OpenAI Sound | Horn for Canadian power |
| `loco/bell` | public domain | Locomotive bell |
| `crossing/us_bell` | public domain | Mechanical crossing bell |
| `world/passing_train` | CC0 | A whole pass with its own motion. A far train only. |
| `engine/emd_power`, `engine/ge_power`, `engine/diesel_two_stroke` | CC BY 3.0 (Trains21) | Trackside engines. Attribution required. |
| `rolling/joints`, `rolling/flange_squeal` | public domain, CC0 | Clatter and squeal |

Sounds with no source yet. This is the list for the sound maker. All are
mono, 48 kHz, 24-bit WAV, recorded or made as heard from 50 feet beside the
track unless noted, with no motion and no pitch slide in the file. The game
adds distance, direction and Doppler.

| Key | What it is | Length | Start and end |
|---|---|---|---|
| `train/crossing_ebell_loop` | Electronic crossing bell, the steady two-tone ring at a modern gated crossing | 4.0 s | Seamless loop. Whole strikes only, level constant. |
| `train/crossing_gate_down` | Gate motor running and the arm coming to rest | 7 s | One shot. Starts on the motor. Ends on a soft stop with 0.3 s of tail. |
| `train/crossing_gate_up` | Gate motor raising the arm | 7 s | One shot. Ends when the motor stops. |
| `train/loco_idle_loop` | Road freight diesel at idle | 8 s | Seamless loop. No air release, no bell. |
| `train/loco_power_loop` | The same locomotive pulling hard at steady speed | 10 s | Seamless loop. Constant pitch. |
| `train/cars_slow_loop` | Freight cars rolling at 15 to 25 mph on welded rail | 12 s | Seamless loop. No single event a listener would notice repeating. |
| `train/cars_mid_loop` | The same at 30 to 45 mph | 12 s | Seamless loop. |
| `train/cars_fast_loop` | The same at 50 to 70 mph | 12 s | Seamless loop. |
| `train/axle_clack_1` to `_6` | One two-axle truck crossing a joint: two close hits | 0.35 to 0.5 s | One shots. Dry, cut 5 ms before the first hit. Six takes that differ. |
| `train/passenger_loop` | A passenger train rolling at 60 to 79 mph: lighter cars and the hum of head-end power | 10 s | Seamless loop. |
| `train/tire_rail_1` to `_3` | One truck axle crossing a rail, heard in the cab: a short double thump | 0.25 s | One shots. Three takes. |
| `train/overhead_loop` | A freight train on a steel bridge, heard from the road below | 8 s | Seamless loop. Low rumble and girder ring. |

The licence check is done. Whether a Locomotive sound already serves for a
row is the sound side's decision, by measuring and by a listening review.
The handoff names the rows that have a candidate.

Only finished, checked files go into the pack. The pull request lists
every sound still missing as an audio gap.

## Test places

Real pairs read from the federal inventory on 2026-12-30. Miles are along
the leg and approximate.

| # | Leg | Place | What must happen |
|---|---|---|---|
| 1 | US-77, Lincoln to Junction City | mile 73.2, crossing 813785H, Union Pacific, gates, 60 mph, 35 trains a day | A train can stop the truck. |
| 2 | US-183, Kearney to Hays | mile 35.7, crossing 076565C, BNSF, gates, 79 mph, 8 a day | A fast train in a small town. |
| 3 | US-275, Norfolk to Omaha | mile 0.7, crossing 188950R, gates, 10 mph, 6 a day | A slow train on a busy street. |
| 4 | US-20, Norfolk to Sioux City | mile 41.9, crossing 074597B, lights only, 1 a day | Rare. Lights and bell, no gates. |
| 5 | US-30, Columbus to Grand Island | miles 5 to 35, Union Pacific main line beside the road | Trains pass beside the truck and sound the horn for side roads. Nothing ever blocks US-30. |
| 6 | US-30, Columbus | mile 0.2, crossing 920350G, "RR Under" | The road is on a bridge. A train is heard below. No block. |
| 7 | US-385, Scottsbluff to Sidney | mile 80.4, crossing 089035A, "RR Over" | The track is on a bridge. A train is heard above. No block. |
| 8 | US-81, Norfolk to Grand Island | miles 44.0 to 44.7, three side-street crossings within 25 metres | No block. |
| 9 | US-385, Scottsbluff to Sidney | miles 62.7 and 63.7, county road crossings 3 metres from the leg's line | No block. |
| 10 | Any I-80 leg | whole leg | No crossing at grade. |

To add as regions arrive: a tunnel, a line with passenger trains, a quiet
zone, a street chain crossing, one mountain pair (Cajon or Tehachapi) and
one Canadian pair.

Each pair gets a data test (the layer holds the right record), a drive
through the agent server with Facility streets off, and, for pairs 1, 3, 5,
6 and 7, a recorded capture with a written description of the listener's
position and heading and of the output (headphones with the head model, or
speakers).

Also tested: a save and resume beside a railway, traffic stopped at a
crossing, a customs booth close to a crossing, "Trains volume" at zero,
each speech level, frame time with a train in hearing, and the existing
sound and speech tests unchanged.

## Order of work

1. Map data: the export reader, `cargo tools rail-layer`, the layer in
   `ff-core`, the Nebraska and Kansas sample, the data tests for the ten
   pairs.
2. Simulation: the three machines, the rules above, the assists, the
   spoken lines, agent server support.
3. Sound, by Codex Cloud on its own branch: the sounds, playback and
   mixing, Learn game sounds, captures and measurements. This project
   gives it the interface in `ff_core::sim::trains::scene` and the hooks
   named in `docs/train-sound-handoff.md`.
4. Drives of the ten pairs, the full test suite, the adversarial battery,
   and builds on Windows, macOS and Linux.
5. More regions as the Locomotive map worker delivers them.

## Not in this work

- A legal stop at every crossing for hazardous loads and buses (49 CFR
  392.10). Recorded for later.
- Rail yards, switching moves and trains standing on a crossing.
- Streetcars and light rail.
- Any claim about real trains at real times.
