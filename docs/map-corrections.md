# How a wrong map value gets fixed

The map's speed limits come from OpenStreetMap. Most are right. Some are
wrong: a town posting tagged on miles of open highway, or a limit that
changed years ago. This page says how we fix one in our copy of the map
and keep it fixed.

We fix our own copy only. Nothing is sent back to OpenStreetMap.

## Where a report comes from

- A player's "Report a problem" message names a road that reads a wrong
  limit.
- An audit of the map turns up a suspect posting, such as a long low
  posting on open road.
- The monthly map refresh flags a value that changed in a way we do not
  trust.

A report is a question about one spot. It is not yet a correction.

## Check it against the owning agency

1. Find the agency that owns the road: the state highway department, or
   the province in Canada.
2. Read the limit from that agency's own data: its speed zone inventory,
   its posted-limit layer, or its regulation.
3. Write down the agency, the dataset, the link and the day you read it.
4. Compare the agency's value with the map's over the whole posting.

When the agency agrees with the map, the map stays as it is. When no agency
publishes the value, use the statute default and mark the record
`assumed`. When two sources disagree and neither can be shown wrong, such
as a state's layer and a recently edited OpenStreetMap, the lower number
stands and the record is `derived`: its `dataset` names both inputs and the
rule, and its `note` says why. FHWA's national layer only points at suspects. It is never the
source of a value.

## Add the ledger record

Corrections live in `data/world_source/corrections/speed_limits.jsonl`. Each
line is one span of one leg. The README beside the file lists every field.

1. Find the leg and the posting in `data/world_source/legs/`.
2. Copy the postings the span covers into `replaced`, as they stand.
3. Set `from_mi`, `to_mi`, `start` and `end` from the leg's road.
4. Set `mph` (and `kmh` in Canada), `hgv`, `kind` and the source fields.
5. Set `origin` to where the report came from, and `verdict` to
   `corrected`.
6. Keep the file sorted by leg, then `from_mi`.

For a reviewed list of spans, run `cargo tools speed-limit-corrections --draft FILE --out FILE`. It fills `start`, `end` and `replaced` from the leg's road and the map, sets `verdict` to `corrected`, and refuses any span that fails a check or changes no mile. A span that carries `"verdict": "confirmed"` is one where the agency reads the map's own number: it is drafted as confirmed, changes no number and makes the posting's source the agency reading. Read its output, then copy the file over the ledger.

## Run the command

1. Run `cargo tools speed-limit-corrections`. It prints each record and how
   many miles would change.
2. Read the output. Fix any record it refuses.
3. Run `cargo tools speed-limit-corrections --write`. It writes the map and
   runs `index-world`.
4. Run `cargo tools index-world --check` and the `data_*` and `sim_*` tests.
5. Drive the road on the agent server and listen to the limit.

The applied posting's source starts "Agency read: ", "Derived (lower of two
sources): " or "Assumed (statute default): " and names the agency, the
dataset and the day read.

A span may cover miles the map has no posting for, such as the town streets
before a leg's first posting. Its `replaced` is then an empty list. It must
end at a posting or where another span starts, or the command refuses it.

When `osm-speed-limits` re-reads the map, it re-reads a corrected leg like
any other, then applies the ledger again. The reading takes a limit about
every quarter mile, straight road included, so a posting's ends land within
a quarter mile of where the way's tag changes. It reports, per record, whether
OpenStreetMap now agrees with our value. The ledger wins either way.

## A truck limit inside a car record

A car value never overwrites a truck limit. When a span holds a truck
posting (OpenStreetMap's `maxspeed:hgv`, such as a bridge's truck limit or
a state's lower freeway limit for trucks), a car record over it is
refused, by `speed-limit-corrections` and by the re-apply after
`osm-speed-limits`. Check the truck rule against its source. If it holds,
add `"truck_limit_stands": true` to the record and say why in its `note`.
The record's value then applies around the truck postings, which stay as
read, and the command prints each one that stands.

## A rejected reading

When a refresh offers a new value and the check refuses it, add a record
with `verdict` set to `rejected`. Our value stays in `mph`. The refused
reading goes in `replaced`. The command keeps our value on that span.

## A flag from the monthly refresh

`cargo tools osm-refresh` re-reads the map's layers from one OpenStreetMap
cut, then compares the new map with the old one, leg by leg. Each change
it does not trust becomes a flag with an id. The report lists every flag
under its rule. A flag on a span a ledger already holds is marked pinned
and needs nothing.

Each open flag on a blocking rule fails the run. Settle it this way:

1. Check the new value against the owning agency, as above.
2. Have a second person, or a second session, read the agency again. The
   two readers must differ.
3. Record the outcome:
   - The agency gives the new value: add a ledger record, then run
     `cargo tools osm-refresh resolve ID --as confirm --source "..." --reader A --second-reader B`.
   - The agency disagrees: add a `rejected` ledger record where the layer
     has a ledger, then run `resolve ID --as reject --reason "..."` with
     both readers.
   - No agency publishes the value: run `resolve ID --as no-source --reason "..." --reader A`.
     The old value stays.
4. Run `cargo tools osm-refresh gate --base REV`, with the commit before
   the refresh as `REV`, until it passes.

`resolve` writes `data/world_source/corrections/refresh_flags.jsonl`. The
gate reads that file on every run. The same reading on the same stretch
keeps its outcome next month. A different reading there is a new flag.
`resolve ID --as reopen` puts a settled flag back to open.

### A method change

A change in how a layer is read can raise thousands of flags at once that
are the read's doing, not the map's. The first per-direction exit read
(2026-12-24) is the case: reading each carriageway apart changed nearly
every exit's signs. A flag-by-flag check is the wrong tool there. One
`"kind": "method-change"` line in `refresh_flags.jsonl` can accept those
flags instead, on a sample that two different readers checked. The owner
rules on it first.

The line is narrow by construction:

- It covers only the exits layer, and only `name-changed`, `exit-gone`
  and `exit-renumbered`.
- It covers a flag only where the base record has no `ways` key and the
  refreshed leg's records carry one. Once the map carries `ways`, no later
  monthly change can match.
- A per-flag resolution and a ledger pin come first, so a refused reading
  still fails the gate.
- It needs `layer`, `rules`, `state` (`confirmed`), `date`, `reason`,
  `ruled_by`, `samples` (the files the readers checked), `reader` and
  `second_reader`.

An exit whose number changed to another letter or form of the same
number within two miles raises `exit-renumbered`, not `exit-gone`.

### An exit one way of travel lost

The exit read lists every old exit that has no exit for one way of travel
within two miles (`target/osm-exits/exit-holes.jsonl`). It also says
whether the drop is proven. A drop is proven in two ways. The leg joins
or leaves the road at that exit. Or the number is on the other roadway
only, and no ramp leaves the driver's roadway within a mile. Every other
one goes into `exits_kept.jsonl` with its `ways` key, and the old record
stays for that way until someone checks it.

A report-only rule never fails a run. Its bar is not set yet. The first
three refreshes record what it flags and how each flag ends, and the bar
is set from that.

## What is never done

- No limit is raised on a guess. A value goes up only on the agency's data.
- No car value goes over a truck limit. The command refuses a record that
  would do it.
- No limit goes down on OpenStreetMap's word alone.
- No tool sends an edit to OpenStreetMap. Fixing the tag there is optional,
  done by hand, under OpenStreetMap's own rules.
