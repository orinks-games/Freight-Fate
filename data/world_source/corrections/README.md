# Map corrections ledgers

Each file here pins what a check against the road's owner decided about a
value in our copy of the map. A later map refresh reads OpenStreetMap again,
then applies the ledger, so a checked value is not lost and a rejected
reading does not come back.

`docs/map-corrections.md` says how a wrong value is found and checked.
This file says what a record holds. Each ledger has its own section.

## speed_limits.jsonl

One JSON record per line. Each record is one span of one leg, in the
direction the leg is stored. Keep the file sorted by `leg`, then `from_mi`.
Two records on one leg may not overlap.

| Field | What it holds |
|---|---|
| `leg` | The leg, as `"from_id:to_id"`. |
| `from_mi`, `to_mi` | Where the span starts and ends, in leg miles. The span covers `from_mi` up to, but not including, `to_mi`. |
| `start`, `end` | `[lat, lon]` of the span's two ends. The command checks that each sits within 150 m of the leg's road at its mile. |
| `mph` | The limit, in mph. A multiple of 5. |
| `kmh` | On a span in Canada only: the number on the sign. `mph` is then its reading rounded to 5, as the map carries it (100 km/h is 60, 90 is 55, 80 is 50, 70 is 45). |
| `hgv` | `true` when the value is a truck limit. |
| `truck_limit_stands` | Optional, `false` when left out. A car value never overwrites a truck limit, so a car record over a truck posting is refused. Once that collision has been reviewed, `true` lets the record apply its value around the truck postings read inside its span, which stay as read. Changed miles, `confirmed` and `--check` then count the car parts only, and the command prints each truck limit that stands. |
| `kind` | `"read"` when the agency publishes the value. `"assumed"` when no agency does and the statute default stands in. `"derived"` when two sources disagree and a stated rule picks the number, such as the lower of a state's layer and a recently edited OpenStreetMap: `dataset` names both inputs and the rule, and `note` says why. |
| `agency` | Who owns the road, for example "Arizona Department of Transportation (ADOT)". |
| `dataset` | The layer or document the value came from. |
| `url` | Where to find it. |
| `date_read` | The day it was read, as `YYYY-MM-DD`. |
| `replaced` | What the span replaced, each entry as it stood in the map: `at_mi`, `mph`, `kmh` if any, `hgv`, `source`. An empty list means the span lies on miles the map had no posting for, before a leg's first posting: it replaced the game's unposted rule, not a posting, and it writes the first posting there. |
| `origin` | `"audit"`, `"player report"` or `"refresh flag"`. |
| `verdict` | `"corrected"`: our map was wrong and this value replaces it. `"rejected"`: a re-read offered another value and it was refused. Our value stays, and `replaced` holds the refused reading. `"confirmed"`: the agency reads the map's own number. The number stays, the posting's source becomes the agency reading, and `replaced` holds the rows as they stood. Only a `read` record can be confirmed. |
| `note` | Optional. Anything a later reader needs: the road's name, a gap in the agency data, how old the data is. |

A `read` or `derived` record must have `agency`, `dataset`, `url` and
`date_read`. A `derived` record must also have a `note`, and cannot be
`confirmed`.

A span may start on miles the map has no posting for, but it must end at a
posting or where another span of the same leg starts. A step function cannot
go back to "no posting", so a span that would end on unposted miles is
refused.

### The source an applied posting carries

The command writes each span into the map as one posting. Its `source`
starts with one of three prefixes, then names the agency, the dataset and the
day read:

- `Agency read: ` for a `read` record.
- `Derived (lower of two sources): ` for a `derived` record.
- `Assumed (statute default): ` for an `assumed` record.

`Agency read: ` and `Derived (lower of two sources): ` postings take the
game's shorter bar for how long a posting must hold to be played: both
sources read a sign there. Only an `Agency read: ` posting counts as an
agency's own number (`sim_limit_baseline` leaves those miles out).

`osm-speed-limits` re-reads a leg with these postings like any other leg,
then applies the ledger again.

### Adding a record

For many spans at once, `cargo tools speed-limit-corrections --draft FILE --out FILE` takes one line per span (the fields above without `start`, `end`, `replaced` and `verdict`), fills those four from the leg's road and the map as it stands, refuses any span that fails a check or changes nothing, and writes the whole ledger to the `--out` file for review. A span may carry `"verdict": "confirmed"` when the map already reads its number all the way: it is drafted as a confirmed record, and refused if it would change a number.

By hand:

1. Check the value against the agency that owns the road. Write down the
   agency, the dataset, its link and the day you read it.
2. Find the leg and the posting in `data/world_source/legs/`. Copy the
   postings the span covers into `replaced`, as they stand.
3. Take `start` and `end` from the leg's road at `from_mi` and `to_mi`. The
   command prints the road's point when an end is more than 150 m off.
4. Add the line in sorted order.
5. Run `cargo tools speed-limit-corrections` and read what it would change.
6. Run it with `--write`. Then run `cargo tools index-world --check`.

The command refuses the whole run, and writes nothing, when a record names
a leg that does not exist, an end is off the road, two records overlap, a
car value would cover a truck limit, a span would end on unposted miles, or
a `read` or `derived` record lacks its agency, dataset, link or date.

`--draft` adds to the ledger as it stands: the `--out` file holds every
existing line unchanged, with the drafts sorted in. A candidate over an
existing record is refused as an overlap, and the existing record stays.

## restrictions.jsonl

One JSON record per line, one OpenStreetMap low clearance or weight limit
reading each, sorted by leg, then mile. `cargo tools osm-restrictions` reads it
on every run.

- `confirmed`: an agency record at that place agrees. The reading is written,
  with the agency record beside it.
- `rejected`: the low structure is over another road (`reason: "wrong road"`),
  or the agency has no structure there with a value near the reading
  (`reason: "no structure"`). The reading is not written. The tool skips it on
  later runs and prints it.
- `not checked`: the agency checked does not keep this kind of structure, so
  nothing could confirm or reject it. A railroad bridge is not in the National
  Bridge Inventory, and a road weight class is not a bridge posting. The
  reading is written as an OpenStreetMap reading, with the reason.

A United States reading with no record here is not written. The tool lists it
as needing a verdict. Canadian readings are written as OpenStreetMap readings
that no agency data confirmed.

### Fields

- `leg`: `from_id:to_id`, in the leg's stored direction.
- `at_mi`: the reading's mile on the leg when it was checked.
- `at`: `[lat, lon]` of the middle of the tagged way. A reading matches a
  record when it is on the same leg (either direction), has the same kind and
  value, and its way lies within 120 m of this point.
- `kind`: `low_clearance` or `weight_limit`.
- `feet` or `tons`: the posted value OpenStreetMap gives. A driver obeys the
  sign, so this is the value the map keeps.
- `osm_way`: the OpenStreetMap way id that carried the tag.
- `verdict`: `confirmed`, `rejected` or `not checked`.
- `reason`: required for `rejected` and `not checked`.
- `agency`, `dataset`, `url`, `date_read`: what was checked, and when.
- `record`: the agency record. For the National Bridge Inventory: `structure`
  (state code and structure number), `feet` (Item 54B under the bridge, or
  Item 10 or 53 on it, converted from metres), `where` (`under` or `on`),
  `carried` (Item 7), `over` (Item 6A), `off_m` (distance from the tagged way),
  and `national_network` (Item 110). A weight record gives `posting_status`
  (Item 41) and `tons` (the Item 64 operating rating, not the posted value).
- `origin`: `audit` for the 2026-12-09 check.
- `note`: free text, optional.

### Adding a record

1. Run `cargo tools osm-restrictions --pbf FILE --report readings.jsonl`. It
   lists each reading that needs a verdict.
2. Check the reading against the owner's data and write one line here.
3. Run the tool again with `--write`. Then run `cargo tools index-world`
   and `cargo tools index-world --check`.

## landmark_names.jsonl

One JSON record per line. Each record corrects a water name that
OpenStreetMap misspells. `cargo tools osm-water` reads it on every run and
renames every water element whose `name` tag equals `osm_name`. The
record's source goes into the landmark's `source`. When OpenStreetMap fixes
the name, the record matches nothing and can be removed.

### Fields

- `osm_name`: the name exactly as OpenStreetMap tags it.
- `name`: the name the game says.
- `osm`: the element where the misspelling was found, for reference.
- `leg`: a leg that crosses it, for reference.
- `agency`, `dataset`, `url`, `date_read`: the official record checked,
  and when. For a US name, the USGS Geographic Names Information System.
- `origin`: the work that added the record.
- `note`: free text, optional.

### Adding a record

1. Check the name against the official gazetteer.
2. Write one line here.
3. Run `cargo tools osm-water` with `--write`, then run
   `cargo tools index-world` and `cargo tools index-world --check`.

### Rejections

A record with a `reject` field instead of `name` rejects a landmark.
`reject` is the landmark's category, such as `mountain_pass`.
`cargo tools osm-landmarks` never places a feature of that category whose
`name` tag equals `osm_name` and that is the element `osm` names, so a
re-read cannot bring it back. A pass of the same name on another element
is still placed. A record with no `osm` rejects the name everywhere.
`osm-water` skips these records. Use a rejection for a feature that
OpenStreetMap tags as a landmark but that the road does not pass, such as a
peak tagged as a pass. The `agency`, `dataset`, `url` and `date_read` fields
name what was checked. When a rejection is added, delete the stored
landmark records it names from the legs in the same change.

## villages_across_water.jsonl

One JSON record per line, one village left out because it is across wide
water from the road, sorted by leg, then node. `cargo tools osm-villages`
reads it on every run: a village whose leg and node are here is not stored,
whether or not the run has the water files. So a re-read of the villages
layer cannot bring a dropped town back.

A run with `--water` judges the towns itself and rewrites the records of the
legs it ran from its own verdicts. Only such a run catches a new town across
water.

### Fields

- `leg`: `from_id:to_id`, in the leg's stored direction.
- `name`: the village name as stored.
- `osm_node`: the OpenStreetMap place node.
- `water_kind`: `sea`, `bay`, `lake` or `river`.
- `water`: the water's name in OpenStreetMap, empty when it has none.
- `width_mi`: miles of that water on the straight line from the road to the
  town.
- `nearest_bridge_mi`: miles from that stretch to the nearest road bridge or
  tunnel over the same water; `null` when none is within 15 miles.
- `planet`: the date of the OpenStreetMap planet the water was read from.
- `rule`: the rule that dropped it. `town-water-1` drops a town when a
  quarter mile of water is on the line, the land between road and town finds
  no way across by land or bridge, and no road bridge over that water lies
  within 4 miles.

### Changing a record

Do not edit records by hand. Run the water check over the stored villages
with the water cut of the 2026-11-30 planet (see
`/mnt/project-files/map-cleanup/water-cut/2026-11-30/README.txt` for how it
is made). Name every file: the three water parts go to `--water`, and the
bridges and places extract goes to both `--pbf` (the place nodes) and
`--bridges` (the bridges and tunnels):

```
cargo tools osm-villages --stored \
  --pbf bridges-places15.osm.pbf \
  --water water-only15-west.osm.pbf \
  --water water-only15-central.osm.pbf \
  --water water-only15-atlantic.osm.pbf \
  --bridges bridges-places15.osm.pbf \
  --extract-date 2026-11-30 --write
```

Add `--only "from:to;from:to"` to judge some legs only. The run line says
how many road bridges and tunnels it read; on this cut it is 62,375. The
tool refuses `--water` without `--bridges`, and a `--bridges` file with no
road on a bridge or in a tunnel. Then run `cargo tools index-world` and
`cargo tools index-world --check`.

## structures.jsonl

Spans that the elevation mask in `cargo tools dem-profile` treats like a
bridge or tunnel, although OpenStreetMap tags nothing there. The mask
otherwise takes its spans from OSM `bridge` and `tunnel` tags alone. The
tool reads this file on every run, and `osm-refresh` never runs that tool,
so no refresh can drop a record. Each reading inside a span is replaced by
the straight line between the readings either side.

One JSON record per line.

| Field | What it holds |
|---|---|
| `road` | The road and the legs and miles it covers, in words. |
| `line` | `[lat, lon]` points along the road, from one end of the span to the other. A reading counts as inside when it is within 25 m of this line and runs within 30 degrees of its direction. |
| `kind` | `"bridge"` or `"tunnel"` for a structure OSM does not tag. `"not_ground"` for a stretch where the elevation model's ground is not the road, with no structure there. |
| `source` | Starts with `Derived: ` or `Read: `. Names the evidence and the checks made, with the day each was read. |
| `date` | The day the record was written, as `YYYY-MM-DD`. |

## exit_signs.jsonl

One JSON record per line. Each record pins what one exit's sign says, on one
leg, for one direction of travel. Keep the file sorted by `leg`, then
`exit_ref`. `cargo tools exit-sign-corrections --write` applies it, and
`--check` fails when the map no longer says what it pins.

| Field | What it holds |
|---|---|
| `leg` | The leg, as `"from_id:to_id"`. |
| `exit_ref` | The exit number as stored. A record that matches no exit on its leg is an error. |
| `ways` | `forward` (driving the leg from `from_id` to `to_id`) or `reverse` (driving it back). With no `ways`, the record is `forward`: every line written before 2026-12-24 pins the stored direction. The record matches only an exit signed for that direction, or one signed both ways. |
| `via` | The road the exit is for, as the sign names it, or `""` when the sign names only streets or towns. |
| `destinations` | The places and streets the sign names, in the sign's order. |
| `source` | What was read and where: the ramp way ids and the map extract's date. A value worked out from what was read is marked `derived:` with the reason. |

These exits signed a number that no nearby road carries, often because the
street the sign names sits in the ramp's `destination:street` tag, which the
exit tools do not read. Where no source names the number's road, the number
is dropped and the street or town the sign also names is kept.

## exits_kept.jsonl

One JSON record per line. Each record puts back one old exit record that the
exit tools dropped or renumbered, where no source settles the change. Keep
the file sorted by `leg`, then the kept exit's mile.
`cargo tools exit-keep-corrections --write` applies it, and `--check` fails
when a kept record is missing from the map.

| Field | What it holds |
|---|---|
| `leg` | The leg, as `"from_id:to_id"`. |
| `exit` | The whole interchange record as it stood before the read: mile, number, sign and ramps. |
| `ways` | `forward` or `reverse`, as in `exit_signs.jsonl`; no `ways` means `forward`. The kept record is signed for that direction only, and its ramp facts for the other direction are dropped. |
| `replaces` | The `exit_ref` the new read put at that spot, or `""` when it put nothing there. |
| `source` | Where the old record came from: the map extract's date, or the commit it was read at. |
| `reason` | Why no source settles the change, such as no agency exit list for the road. |

Applying removes the exit named by `replaces` within 1 mile of the kept
record, on the same direction, then puts the kept record in mile order. A `replaces` that matches no
exit within that reach is an error. A kept record already in the map is left
as it is.

The refresh applies this ledger after `osm-exits` and `osm-exit-routes`, and
before `exit_signs.jsonl`. So a sign pinned on a kept exit still goes on. The
refresh gate counts an exit-gone or sign flag at a kept exit's number as
pinned.
