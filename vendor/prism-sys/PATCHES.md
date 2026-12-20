# prism-sys 0.1.6, patched

The crates.io `prism-sys` 0.1.6 package (sha256
`fb7205352adf3f71f6873ea93d0e5d315cf8118c534a4db6343d32a3847d7cfe`), which
carries Prism at `291db9fe04ea9f5642266cbebfeb909db4f38553`. Everything here
is the package as published except the files below. MIT licence, as
upstream (`prism/LICENSES`).

## Why

A player with several sound devices on Windows 11 heard SAPI and OneCore
speech through their TV while the game's own sound and the built-in voice
played on the default device. Both backends open "the default" with the
Speech stream category and no device named, and Windows plays such a stream
on the default communications device: a probe on a PC with the two defaults
set apart found both voices' sound session there before the patch and on the
console default after it (2026-11-20). The patch names the console default device. Each
falls back to the unpatched call, with one warning in the log, if the device
cannot be named.

The changed files are wrapped whole in `#ifdef _WIN32`, so Linux, macOS,
iOS and Android compile the same Prism sources as the crates.io package.

## Changes against 0.1.6

`prism/source/backends/sapi.cpp` (SAPI voice changes):

- `select_voice()` no longer opens the SAPI default output device to probe its
  format. That call could crash inside SAPI while switching voices. The SAPI
  voice renders into the existing 22.05 kHz mono, 16-bit PCM capture format;
  XAudio2 still plays the captured samples on the game's output device.

`prism/source/speech_player.cpp` (SAPI playback through XAudio2):

- New `device_interface_path()` in the anonymous namespace: turns the
  MMDevice endpoint id from `default_device_id()` into the interface path
  XAudio2 expects, `\\?\SWD#MMDEVAPI#<id>#{e6327cad-dcec-4949-ae8a-991e976a79d2}`.
- `SpeechPlayer::create_engine()`: reads `default_device_id()` before creating
  the mastering voice (the later read is removed) and passes that path as
  `szDeviceId`. If the path is empty or the call fails, logs a warning and
  makes the original `nullptr` call.
- `SpeechPlayer::retire_all_locked()`, `janitor_proc()`, and `~SpeechPlayer()`:
  `retire_all_locked()` only splices `queue` into `graveyard` and wakes the
  janitor, moving `Stop(0)` and `FlushSourceBuffers()` off-lock onto the
  janitor thread (and destructor after `janitor.join()`). Calling
  `FlushSourceBuffers()` under `mutex` inside XAudio2's `OnCriticalError`
  callback re-entered `on_buffer_end()` on the same thread, throwing
  `std::system_error` (`resource_deadlock_would_occur`) from a `noexcept`
  callback (`0xE06D7363`).

`prism/source/backends/onecore.cpp` (OneCore playback through AudioGraph):

- Includes `<tuple>` and `winrt/Windows.Devices.Enumeration.h`; adds
  `using namespace winrt::Windows::Devices::Enumeration`.
- New `default_render_device()`: `MediaDevice::GetDefaultAudioRenderId(
  AudioDeviceRole::Default)` through `DeviceInformation::CreateFromIdAsync`,
  null on any failure (logged).
- New static `create_graph(render_device)`: the graph and output node creation
  that `build_graph_locked()` used to do inline, with
  `AudioGraphSettings::PrimaryRenderDevice` set when a device is given.
- `build_graph_locked()`: tries `create_graph()` on the named default device,
  then without a device if that fails, logging a warning.

`prism/source/backends/sapi.cpp` (SAPI voice catalog lifetime):

- `enumerate_voices()` caches names, languages and token IDs rather than COM
  tokens. `select_voice()` opens the requested token by ID on the SAPI worker.
  Some third-party voices hand out tokens that forward to an object in the
  voice's own DLL, and later in a session that DLL may no longer be loaded.
  A token kept from the start then crashed `sapi.dll` in two places: changing
  the voice, when `SetOutput` builds the engine from the token and reads it,
  and quitting, when the worker released the whole catalog at once. Opening
  a fresh token for each selection avoids both, without bypassing shutdown of
  the voice or COM.
  If `SetId` cannot open the ID, `select_voice()` enumerates the voice
  categories again and uses the token whose ID matches, logging one warning.

## When the device goes away

A named device no longer follows default changes by itself. SAPI: unplugging
it raises XAudio2's `OnCriticalError`, which marks the engine failed, and the
next line rebuilds the engine on the new default; a default change while no
line is playing is caught by the existing `default_device_changed()` check
before the next line. OneCore: losing the device raises
`UnrecoverableErrorOccurred` and a default change fires
`DefaultAudioRenderDeviceChanged`; both mark the graph stale, and the next line
rebuilds it on the new default. In both, the line playing when the device is
lost is cut, as it was before.

## Removing it

Drop `vendor/prism-sys`, its `exclude` entry and the `[patch.crates-io]`
block in the root `Cargo.toml` once a prism-sys release names the device
itself (or lets the program choose one), switches SAPI voices without
opening the default output device for a format probe, no longer keeps
its SAPI catalog tokens until shutdown, and retires XAudio2 voices without
calling `FlushSourceBuffers()` under `SpeechPlayer::mutex` inside
`OnCriticalError`.
