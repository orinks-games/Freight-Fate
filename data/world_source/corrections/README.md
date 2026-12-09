# Map corrections ledgers

Each file here pins what a check against the road's owner decided about an
OpenStreetMap reading. A later map refresh reads OpenStreetMap again, then
applies the ledger, so a checked value is not lost and a rejected reading does
not come back.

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
3. Run the tool again with `--write`, then re-bake the world.
