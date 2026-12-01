# The Sticky 89.9 clips

The manifest of `radio-rap.pak`, the optional pack of The Sticky 89.9
(WSTK), the nationwide rap station hosted by Tasha V. The clips
themselves are not in the repo: music files never are. `tracks.json` lists
every clip the pack holds, and the game compiles it in, so this file is both
the station's playlist and the list `cargo tools pack-radio-rap` builds from.

Each clip has its asset key (`rap/<name>`; the file in the pack is
`rap/<name>.opus`), `kind` (`song`; `host` for a host break, the `sticky` host pool; `id` for
a station ID, sweeper or liner), title, `explicit`, length in seconds, size
in bytes and SHA-256. Nothing in the game reads `explicit`. The durations
are what the break timer reads; a test holds them to the clips.

## Source

The Dropbox folder "Freight Fate/Rap Station" (MP3, 192 kbps), with
"Rap Station.txt" beside it for titles, credits and the explicit flag. Only
these go in, one take per song: the Suno take of songs 02, 03, 04, 05, 15,
20, 30, 36 and 42, and the Treblo A take of songs 01, 06, 09, 14, 16, 18,
19, 23, 26, 28, 32, 34, 39, 41, 45 and 50 to 59. Song 05, Guide Dog
Co-Pilot, uses its female take. A B take never goes in, and the
"v2 vocoder remakes" subfolder is not used.

The imaging is "The Sticky 89.9 Station IDs/v2-fx-and-suno-sweepers": eight
host breaks and seven IDs, mixed over a short hip-hop bed. Host breaks, the
legal ID and the spoken liners are Tasha V, read with ElevenLabs `eleven_v4`
(voice "Sara - Smooth Ads & Producer Tags", `bAUda1zFVv76eXwXYkiP`). IDs 01,
02 and 04 are sung Treblo sweepers.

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

## Host breaks and IDs

| Key | Script | Duration |
| --- | --- | --- |
| `rap/host_sticky_01` | You're locked on The Sticky, 89.9. Tasha V in the mix, and the next one's already rolling. | 7.97 s |
| `rap/host_sticky_02` | The Sticky, nationwide. If that 808 is rattling the cab, that's us. More music, coming up. | 8.78 s |
| `rap/host_sticky_03` | Tasha V on The Sticky. Dispatch can sit tight for one more song. Here we go. | 6.52 s |
| `rap/host_sticky_04` | This is The Sticky, 89.9. Long miles, loud speakers, no filler. Back to the music. | 8.91 s |
| `rap/host_sticky_05` | Lumper's paid, the tank's full, and The Sticky's still riding with you. Let's run it. | 6.54 s |
| `rap/host_sticky_06` | The Sticky, 89.9. Tasha V. We don't do soft landings. Next track, right now. | 8.78 s |
| `rap/host_sticky_07` | From the yard to the receiver, this is The Sticky, 89.9. Keep it locked. Music's next. | 7.81 s |
| `rap/host_sticky_08` | Tasha V at The Sticky. Big rigs, box trucks, anybody rolling freight, this one's yours. | 7.48 s |
| `rap/id_sticky_01` | Sung: The Sticky / Eighty-nine nine / The Sticky | 6.05 s |
| `rap/id_sticky_02` | Sung: W-S-T-K / The Sticky / Eighty-nine nine | 6.07 s |
| `rap/id_sticky_03` | Legal ID: W-S-T-K, 89.9 FM, The Sticky. | 5.95 s |
| `rap/id_sticky_04` | Sung: Keep it locked / The Sticky / Nationwide | 10.66 s |
| `rap/id_sticky_05` | The Sticky, 89.9. Nationwide. Keep it locked. | 6.47 s |
| `rap/id_sticky_06` | You're on The Sticky. Tasha V. Don't go anywhere. | 5.51 s |
| `rap/id_sticky_07` | 89.9, The Sticky. 808s in the cab. That's us. | 6.86 s |
