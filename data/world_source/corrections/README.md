# Map corrections ledgers

Each file here pins what a check against the road's owner decided about a
value in our copy of the map. A later map refresh reads OpenStreetMap again,
then applies the ledger, so a checked value is not lost.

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
| `kind` | `"read"` when the agency publishes the value. `"assumed"` when no agency does and the statute default stands in. |
| `agency` | Who owns the road, for example "Arizona Department of Transportation (ADOT)". |
| `dataset` | The layer or document the value came from. |
| `url` | Where to find it. |
| `date_read` | The day it was read, as `YYYY-MM-DD`. |
| `replaced` | What the span replaced, each entry as it stood in the map: `at_mi`, `mph`, `kmh` if any, `hgv`, `source`. |
| `origin` | `"audit"`, `"player report"` or `"refresh flag"`. |
| `verdict` | `"corrected"`: our map was wrong and this value replaces it. `"rejected"`: a re-read offered another value and it was refused. Our value stays, and `replaced` holds the refused reading. `"confirmed"`: the agency reads the map's own number. The number stays, the posting's source becomes the agency reading, and `replaced` holds the rows as they stood. Only a `read` record can be confirmed. |
| `note` | Optional. Anything a later reader needs: the road's name, a gap in the agency data, how old the data is. |

A `read` record must have `agency`, `dataset`, `url` and `date_read`.

### The source an applied posting carries

The command writes each span into the map as one posting. Its `source`
starts with one of two prefixes, then names the agency, the dataset and the
day read:

- `Agency read: ` for a `read` record.
- `Assumed (statute default): ` for an `assumed` record.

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
car value would cover a truck limit, or a `read` record lacks its agency,
dataset, link or date.
