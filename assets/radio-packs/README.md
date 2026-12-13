# Radio station packs

Every Freight Fate radio station plays from a station pack the player
downloads into `<data dir>/packs/`; none ships inside the game. A pack holds
one format's stations, because the stations of a format share their songs.
Channel 3000 (87.7) is the eleventh pack, `channel3000.pak`, under the name
it shipped with when it came beside the game.
The table of packs, their stations and their pins is
`crates/ff-core/src/radio_packs.rs`, and the pins are mirrored for the
release tooling in `crates/ff-tools/src/release/station_packs.rs`, held
equal by a test. Packs are never committed.

`music.pak`, which does ship, keeps only what plays with no station pack:
the menus' music, the sleeper berth, the ads, and the eight station songs
the menus borrow.

## How the packs were cut

The nine packs other than The Sticky's were cut from the 2.0 music pack
that held every station, `music-9782a9ba.pak` (385,764,865 bytes, 442
entries):

```
cargo tools split-music-pack [--from FILE] [--out DIR]
```

Without `--from` it uses `assets/music.pak` when that is the 2.0 pack, and
otherwise downloads it and checks its SHA-256. Each entry goes where
`ff_core::radio_packs::pack_for_key` says: a song to the pack of the pool it
is in, a host break or station ID to its station's pack, everything else to
`music.pak`. An entry no table names, or a clip the game reads that lands
nowhere, stops the command. Entries are copied byte for byte with their
`music/...` names, in name order, so two runs on any machine give the same
ten files. The command writes them to `build/radio-packs/` under their own
names and their published names (`radio-country-<first 8 hex of the
SHA-256>.pak`), prints a table of file, entries, bytes and SHA-256, and
writes the same as `pins.json`.

| Published file | Entries | Bytes |
| --- | --- | --- |
| `music-cb6ed704.pak` | 52 | 41,168,672 |
| `radio-roadhouse-50f17ee5.pak` | 74 | 90,635,613 |
| `radio-country-887e4629.pak` | 79 | 73,929,507 |
| `radio-classic-rock-65120e9c.pak` | 80 | 43,107,964 |
| `radio-blues-f914d910.pak` | 51 | 35,737,420 |
| `radio-jazz-da59082d.pak` | 26 | 35,889,230 |
| `radio-oldies-d0488bcc.pak` | 19 | 14,034,352 |
| `radio-gospel-78ca4cc8.pak` | 19 | 16,845,512 |
| `radio-tejano-f69fd06c.pak` | 19 | 15,988,963 |
| `radio-synthwave-e0948eed.pak` | 23 | 18,427,884 |

The Sticky's pack, `radio-rap.pak`, was built on its own from its clips; see
`assets/radio-rap/README.md`. Channel 3000 uses `channel3000-ca24b938.pak`
(166,235,377 bytes). Its 98 regular and 43 holiday clips share `c3k/`.
The player's local calendar selects the holiday lineup December 1 through
January 1. A clip already playing finishes before the change. The truck's
local hour still selects the daypart. The music pack split leaves it alone.

## Publishing

The owner publishes each file under its published name beside the files
already live on here.now, dry run first:

```
uv run python build\radio-pack\publish_music_pack.py crisp-crystal-9a9y <file> --dry-run
```

The dry run's manifest must list every file already live, or the publish
would delete them. A rebuilt pack gets a new published name, so a build
that pins the old one keeps working. Then move the pin in both tables in
the same change.

## Checking

- `cargo tools verify-radio-packs` downloads every pinned station pack,
  checks its SHA-256, and checks that it holds every clip the game routes
  to it and nothing else (for Channel 3000, every clip its manifest,
  `data/channel3000.json`, names). The nightly tests run it.
- A release build asks for the first byte of each pinned pack and fails
  unless the answer gives its pinned size (`cargo tools verify-radio-packs
  --published` makes the same check). It never trusts a HEAD answer for the
  size: here.now leaves the size off one some of the time. It stages only
  `music.pak`, and fails if a station pack (Channel 3000's included) is in
  the build, the staged `music.pak` holds a clip that moved to a station
  pack, or `sounds.pak` or `music.pak` holds a `c3k/` clip.
- `cargo tools fetch-radio-packs` downloads every pinned pack into
  `assets/` (checked by digest, skipped when already right). A game run
  from a source checkout plays a pack found there at its pinned size, as
  installed, so tests and agent drives need no download.
  `crates/ff-core/tests/it/radio_clip_durations.rs` holds the content
  tables' durations to the clips in these packs and skips a pack that is
  not there.
