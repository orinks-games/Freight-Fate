# Map corrections ledgers

Each file here pins what a check against an official source decided about
an OpenStreetMap reading. A later map refresh reads OpenStreetMap again,
then applies the ledger, so a checked value is not lost.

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
3. Run `cargo tools osm-water` with `--write`, then re-index and re-bake.
