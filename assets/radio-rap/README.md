# Rap station clips

The manifest of `radio-rap.pak`, the rap station's optional pack. The clips
themselves are not in the repo: music files never are. `tracks.json` lists
every clip the pack holds, and the game compiles it in, so this file is both
the station's playlist and the list `cargo tools pack-radio-rap` builds from.

Each clip has its asset key (`rap/<name>`; the file in the pack is
`rap/<name>.opus`), `kind` (`song`, or `id` for a station ID), title,
`explicit`, `voice` (`male`, `female` or `duet`), length in seconds, size in
bytes and SHA-256. A second take of a song sung by a woman has the same title
and a key ending `_f`. Nothing in the game reads `explicit`.

## Source

The Dropbox folder "Freight Fate/Rap Station" (MP3, 192 kbps), with
"Rap Station.txt" beside it for titles, credits and the explicit flag. Only
these takes go in: one Suno take of songs 02, 03, 04, 05, 15, 20, 30, 36 and
42, plus the female Suno takes of 05, 15 and 20; and the Treblo A take of
songs 01, 06, 09, 14, 16, 18, 19, 23, 26, 28, 32, 34, 39, 41, 45 and 50 to
59, plus the female A takes of 01, 06, 14, 16 and 32. A B take never goes
in, and the "v2 vocoder remakes" subfolder is not used.

## Encoding

The same as the other stations (see `assets/radio-2.0/README.md`): Ogg Opus,
48 kHz stereo, 80 kbps, one static gain to -18 LUFS integrated with a -1 dBTP
true-peak ceiling, no compression. Measure each MP3 with ffmpeg's `loudnorm`,
then encode with `volume=<gain>dB`, `-ar 48000 -ac 2 -c:a libopus -b:a 80k`,
metadata stripped and the bitexact flags set.

## Building the pack

Put the encoded clips in one folder as `<folder>/rap/<name>.opus`, then:

```
cargo tools pack-radio-rap <folder> --out build/radio-rap.pak
```

The command refuses a folder with a missing clip, an extra clip or a clip
whose SHA-256 is not the manifest's, and prints the pack's size, SHA-256 and
published name, `radio-rap-<first 8 hex of its SHA-256>.pak`. The same clips
always give the same bytes. Publish it beside the other packs, then move the
pin in `crates/ff-core/src/radio_rap.rs` (`PACK_URL`, `PACK_SHA256`,
`PACK_BYTES`) and its mirror in `crates/ff-tools/src/release/packs.rs` in
the same change. A new clip, such as a station ID, is a new manifest line and
a rebuild.
