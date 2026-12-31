# Rail export for the trucking game: proposed schema

Written 2026-12-30 by the Freight Fate train activity thread, for the map
worker of Freight Fate: Locomotive ("Expand freight rail map worldwide").
The map worker owns the final version. This is a proposal, version
`rail-road-export/1`.

## Status, 2026-12-30: Locomotive published its own format

Locomotive's map worker published `ff-rail-export` 1.0.0 the same day,
before this proposal reached it (repository `orinks-games/freight-fate-rail`,
commit `72fa7eb`, `docs/ff-rail-export.md`). The trucking game adopts that
format for everything Locomotive delivers. This proposal is not sent.

The format below stays in use inside this repository, as the one form
`cargo tools rail-layer` reads. Two readers convert into it: one for the
federal crossing inventory and rail line layers, and one for Locomotive's
export. What Locomotive's export holds and lacks, and how each gap is
filled, is in `docs/train-activity-design.md`, "Reading Locomotive's
export".

## Why the trucking game needs it

Freight Fate (the trucking game) is getting trains: at real grade crossings
on its roads, and on real track that runs beside them. The trucking game
reads its railway facts from one place, the rail map that Locomotive builds.
This file says what the trucking game needs from that map and why.

The trucking map covers the United States and Canada today. Regions outside
them are welcome in the export; the trucking game skips them until it has
roads there.

## What a wrong record costs

Two mistakes would put a train where none can be:

1. A crossing on a side road is taken for a crossing on the highway beside
   it. Checked on 2026-12-30 against the federal crossing inventory: US-30
   from Columbus to Grand Island, Nebraska, runs 35 to 80 metres from the
   Union Pacific main line for 35 miles. Forty inventory crossings lie
   within 80 metres of the highway. None is on US-30. Every one is a side
   road.
2. A bridge is taken for a crossing at grade. The same leg starts on a
   bridge over that main line (inventory crossing 920350G, "RR Under").

So the trucking game needs two facts for every crossing, stated and never
implied: which road the crossing is on, and whether the track is at grade,
over the road, or under it.

## Files

The export lives in the `freight-fate-rail` repository. Proposed layout:

    exports/road-rail/v1/manifest.json
    exports/road-rail/v1/<region>.jsonl

- A region is an ISO 3166-2 code (`US-NE`, `CA-BC`), or an ISO 3166-1
  country code where a country is not split.
- A region file is JSON Lines, UTF-8, one record per line. Records are
  sorted by `id`, so a change shows as a small diff.
- Coordinates are WGS 84 decimal degrees, latitude first, to 6 places.
- Lengths are metres. Speeds are km/h.

### manifest.json

| Field | Meaning |
|---|---|
| `schema` | `"rail-road-export/1"`. A change that breaks a reader raises the number. |
| `generated` | Date the files were written. |
| `synthetic` | `true` for test data that describes no real place. |
| `regions[]` | `id`, `file`, `sha256` of the file, `status`, `segments`, `crossings`, `verified`. |
| `sources[]` | `key`, `name`, `release`, `licence`, `url` for every dataset used. |
| `attribution` | The credit line the trucking game must show. |

`status` is `verified` (the region passed the map worker's checks),
`partial` (some lines or fields are missing; the file says which in
`note`), `draft`, or `synthetic`. The trucking game ingests `verified` and
`partial` regions only.

### segment record

One stretch of railway with the same facts along its length.

| Field | Required | Meaning |
|---|---|---|
| `t` | yes | `"segment"` |
| `id` | yes | Stable across exports. The trucking map stores it. |
| `region`, `country` | yes | |
| `line` | yes | `[[lat, lon], ...]`, within 10 metres of the track. |
| `traffic` | yes | `freight`, `shared`, `passenger_only`, `uncertain` or `out_of_use`. |
| `usage` | yes | `main`, `branch`, `industrial` or `yard`. |
| `tracks` | yes | Running tracks. |
| `operator`, `name` | no | Reporting mark or company, and the line or subdivision name. |
| `passenger` | no | Services confirmed on the segment: `intercity`, `commuter`, `tourist`. Empty when none is confirmed. |
| `electrification` | no | `none`, or the system (`ac25kv60`, `dc3000`). |
| `gauge_mm` | no | |
| `max_speed_kmh` | no | `{"freight": n, "passenger": n}`; `null` where unknown. |
| `trains_per_day` | no | `{"day", "night", "switching", "kind", "source"}`. `kind` is `read`, `derived` or `assumed`. |
| `structures` | no | `[{"kind": "bridge" or "tunnel", "from_m", "to_m"}]` along the segment. |
| `source` | yes | `{"key", "id", "release"}`: the dataset, the record's id in it, the release read. |
| `verified` | yes | Date the record was last checked. |
| `confidence` | yes | `read` (the source states it), `derived` (worked out; `source` says from what) or `assumed`. |
| `licence` | yes | SPDX id, or `public-domain`. |

### crossing record

One place where a railway and a road meet or pass each other.

| Field | Required | Meaning |
|---|---|---|
| `t` | yes | `"crossing"` |
| `id` | yes | Stable. `fra:813785H` where a national inventory id exists. |
| `lat`, `lon` | yes | The crossing point. |
| `segment`, `at_m` | yes | The segment it is on, and metres along that segment's `line`. |
| `position` | yes | `at_grade`, `rail_over` (the track is on a bridge over the road) or `rail_under`. |
| `access` | yes | `public` or `private`. |
| `purpose` | no | `highway`, `pedestrian`, `farm`. |
| `road` | yes | `{"name", "ref", "class", "osm_way"}`. At least one of `ref`, `name` or `osm_way` must be filled. |
| `warning` | no | Any of `gates`, `lights`, `bell`, `crossbucks`, `stop_sign`. Empty means unknown, not none. |
| `horn` | no | `sounded`, `quiet_zone` or `unknown`. |
| `trains_per_day`, `max_speed_kmh`, `main_tracks` | no | As the inventory states them at this crossing. |
| `ids` | no | `{"fra", "tc", "osm_node"}` |
| `source`, `verified`, `confidence`, `licence` | yes | As for a segment. |

## How the trucking game reads it

These rules are the trucking game's own. They are listed so the map worker
can see what each field decides.

- A train can block a road only at a crossing that is `at_grade` and
  `public`, on a segment whose `traffic` is `freight`, `shared` or
  `passenger_only`, where `road` names the trucking leg's own road and the
  segment's `line` crosses the leg's line. All of those, or no block.
- `rail_over` and `rail_under` never block. A train there is heard above or
  below the road.
- `uncertain` and `out_of_use` segments carry no trains.
- A passenger train runs only where `passenger` is filled.
- The horn sounds only where `horn` is `sounded`.
- A missing `trains_per_day` or `max_speed_kmh` is replaced by a labelled
  default for the segment's `usage`. The trucking map marks the value
  `assumed`.
- The trucking game never claims live rail traffic. `trains_per_day` sets
  how often a simulated train appears.

## Sources that already hold these fields

For the United States, both are federal data in the public domain and both
answer from a cloud session (checked 2026-12-30):

- FRA crossing inventory, published as the National Transportation Atlas
  layer `NTAD_Railroad_Grade_Crossings`: `CrossingID`, `CrossingPosition`
  ("At Grade", "RR Over", "RR Under"), `CrossingType`, `HighwayName`,
  `STREET`, `WDCODE` (warning device), `WhistleBan`, `MaximumTimetableSpeed`,
  `TotalDaylightThruTrains`, `TotalNighttimeThruTrains`,
  `NumberOfMainTracks`, latitude and longitude.
- North American Rail Network lines, `NTAD_North_American_Rail_Network_Lines`
  (the layer `tools/narn_inventory.py` already reads): `RROWNER1`,
  `TRKRGHTS1` to `9`, `SUBDIV`, `PASSNGR`, `TRACKS`, `NET`, `STRACNET`.

For Canada, Transport Canada publishes a grade crossing inventory under the
Open Government Licence. It has not been read yet.

The inventory's coordinates are not exact. One county road crossing in
Nebraska sits 3 metres from the line of US-385, a road it is not on. The
`road` field settles such a case; distance cannot.

## Until the first real region arrives

- The trucking repository holds a synthetic fixture in this schema, at
  `crates/ff-tools/fixtures/rail-road-export/v1/`. Its manifest says
  `"synthetic": true` and its coordinates are in the Gulf of Guinea. It has
  one of every case above. The map worker may copy it. Its private
  crossing, `zz-syn-x3`, names no road. The reader refuses that record,
  and a test relies on it.
- The trucking side builds a small real sample in the same schema from the
  two federal layers, for Nebraska and Kansas, to test its own matching. It
  is marked `partial` and `source.key` names the federal layer. The export
  replaces it region by region.

## Questions for the map worker

1. Is the path `exports/road-rail/v1/` acceptable, on which branch, and will
   it merge to `main`?
2. Can every crossing carry `position` and `road`? Those two are the fields
   the trucking game cannot work without.
3. Which regions come first? The trucking side would start with Nebraska and
   Kansas (US-30, US-77 and US-183 are its test roads), then California
   (Cajon and Tehachapi), then British Columbia.
4. Will `id` values stay stable between exports?
