//! Shared rigging for the audio integration tests.
//!
//! Every test that builds an `AudioEngine` from the environment takes
//! `AUDIO_LOCK` and sets `SDL_AUDIODRIVER=dummy` (the Python conftest did the
//! latter for the whole suite), so Hearken plays through its silent backend
//! and no test opens the machine's sound device. Tests that assert what the
//! backend did use [`hearken_rig`], Hearken over its recording backend,
//! which needs no device and runs everywhere.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ff_core::assets_pack;
use freight_fate::audio::{
    asset_bytes, assets_dir, Audio, AudioEngine, HearkenBackend, SFX_EXTENSIONS,
    STEREO_ENGINE_BANDS, STEREO_ENGINE_PAIRS, STEREO_LADDER_MANIFEST_KEY,
};
use hearken::audio::{Recorder, RecordingBackend};

static AUDIO_LOCK: Mutex<()> = Mutex::new(());
static HEADLESS: Once = Once::new();

/// Serialise engine construction and route Hearken to its silent backend.
pub fn audio_lock() -> MutexGuard<'static, ()> {
    HEADLESS.call_once(|| std::env::set_var("SDL_AUDIODRIVER", "dummy"));
    AUDIO_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// An engine plus the lock that keeps it alone on the device. Shutdown runs
/// on drop too, so a failing test cannot leave the device initialised for
/// the next one.
pub struct Rig {
    pub engine: AudioEngine,
    _guard: MutexGuard<'static, ()>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.engine.shutdown();
    }
}

/// The facade on whatever backend the environment gives: Hearken, silent
/// under the dummy driver.
pub fn rig() -> Rig {
    let guard = audio_lock();
    let engine = AudioEngine::new();
    Rig {
        engine,
        _guard: guard,
    }
}

/// The facade on the Hearken backend over Hearken's recording backend, and
/// the recorder that saw every call. No device, so no lock and no skip:
/// these run on every machine.
pub struct HearkenRig {
    pub engine: AudioEngine,
    pub rec: Recorder,
}

impl HearkenRig {
    pub fn hearken(&self) -> &HearkenBackend {
        self.engine.hearken().expect("the Hearken backend")
    }

    pub fn hearken_mut(&mut self) -> &mut HearkenBackend {
        self.engine.hearken_mut().expect("the Hearken backend")
    }

    /// The backend channel the latest play of `key` went to.
    pub fn channel(&self, key: &str) -> u64 {
        self.rec
            .channel_of(key)
            .unwrap_or_else(|| panic!("{key} was never played"))
    }
}

/// The stepped engine's thinned anchor loops as the runtime plays them, in
/// ascending RPM: (key, recorded RPM, role). Empty without a table.
pub fn stereo_ladder() -> Vec<(String, f64, String)> {
    let Some((bytes, _)) = asset_bytes(STEREO_LADDER_MANIFEST_KEY, &["json"]) else {
        return Vec::new();
    };
    let Ok(table) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Vec::new();
    };
    let mut loops: Vec<(String, f64, String)> = table["loops"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some((
                row["key"].as_str()?.to_string(),
                row["rpm"].as_f64()?,
                row["role"].as_str()?.to_string(),
            ))
        })
        .collect();
    loops.sort_by(|a, b| a.1.total_cmp(&b.1));
    let pick_role = |target: &str| -> Vec<usize> {
        let indices: Vec<usize> = loops
            .iter()
            .enumerate()
            .filter(|(_, (_, _, role))| role == target)
            .map(|(i, _)| i)
            .collect();
        if indices.len() <= 2 {
            return indices;
        }
        let mut kept = vec![indices[0]];
        let mut last_rpm = loops[indices[0]].1;
        let last_idx = *indices.last().unwrap();
        for &i in &indices[1..indices.len() - 1] {
            if loops[i].1 / last_rpm >= 1.16 {
                kept.push(i);
                last_rpm = loops[i].1;
            }
        }
        if *kept.last().unwrap() != last_idx {
            kept.push(last_idx);
        }
        kept
    };
    let pull_kept = pick_role("pull");
    let coast_kept = pick_role("coast");
    loops
        .into_iter()
        .enumerate()
        .filter(|(i, (_, _, role))| match role.as_str() {
            "both" => true,
            "pull" => pull_kept.contains(i),
            "coast" => coast_kept.contains(i),
            _ => false,
        })
        .map(|(_, row)| row)
        .collect()
}

/// How many loops the recorded engine keeps track of: the ladder's length
/// with a band table, else [`stereo_engine_loops`].
pub fn stereo_engine_band_count() -> usize {
    match stereo_ladder().len() {
        0 => stereo_engine_loops().len(),
        n => n,
    }
}

/// The loops the recorded engine starts at idle. With a band table, the
/// ladder's lowest loop. Without one, the five bands, each band's pull
/// recording in place of its plain loop, then each band's coast recording
/// when the pack carries one.
pub fn stereo_engine_loops() -> Vec<&'static str> {
    if let Some((key, ..)) = stereo_ladder().into_iter().next() {
        return vec![Box::leak(key.into_boxed_str())];
    }
    let have = |key| asset_bytes(key, SFX_EXTENSIONS).is_some();
    let mut keys: Vec<&str> = Vec::new();
    let mut coasts: Vec<&str> = Vec::new();
    for (&(plain, _), &(pull, coast)) in STEREO_ENGINE_BANDS.iter().zip(&STEREO_ENGINE_PAIRS) {
        keys.push(if have(pull) { pull } else { plain });
        if have(coast) {
            coasts.push(coast);
        }
    }
    keys.extend(coasts);
    keys
}

/// [`hearken_rig`] when the shipped recordings are here, or `None` (with a
/// note) when they are not: a test that measures a real recording needs the
/// recording, or it would fail on a missing horn, which says nothing about
/// the mixer, the fades or the jake routing it meant to pin.
pub fn recordings_rig() -> Option<HearkenRig> {
    shipped_sounds().then(hearken_rig)
}

pub fn hearken_rig() -> HearkenRig {
    let (backend, rec) = RecordingBackend::new();
    let engine =
        AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(backend))));
    HearkenRig { engine, rec }
}

// ---------------------------------------------------------------------------
// Shipped audio
//
// The same guard `ff_core::assets_pack`'s own tests use, asked from the game
// crate's side: a test that reads the real recordings needs the pack to be
// materialised, and a Git LFS pointer is a file that EXISTS -- so an
// existence check reads an unmaterialised pack as present and the lookup
// then fails against 130 bytes of pointer text.
//
// The predicate lives in `ff_core::assets_pack` (`pack_available`), which
// this crate already depends on, rather than being duplicated here: the two
// crates share one definition of what "the pack is here" means. What is
// local is only the skip note, because the two sides skip for different
// reasons -- ff-core cannot check a header it does not have, these tests
// cannot decode a recording they do not have.

/// Whether the shipped `sounds.pak` (or a loose sound tree standing in for
/// it) can answer a lookup, saying out loud why not when it cannot.
///
/// The note matters more than the skip: CI checks out without LFS on purpose
/// (fetching the packs on every push exhausted the repository's LFS budget),
/// so a silent skip would turn a green run into one that proved nothing about
/// the audio at all.
pub fn shipped_sounds() -> bool {
    shipped_pack(assets_pack::DEFAULT_PACK_NAME, "recordings")
}

/// Removal checks describe the player pack. Old masters may still be on a
/// builder's disk, where the normal game lookup would find them on a miss.
pub fn shipped_sound_exists(key: &str) -> bool {
    let path = assets_pack::default_pack_dir().join(assets_pack::DEFAULT_PACK_NAME);
    if !assets_pack::pack_available(&path) {
        return asset_bytes(key, SFX_EXTENSIONS).is_some();
    }
    let pack = assets_pack::open_default().expect("open the shipped sound pack");
    SFX_EXTENSIONS
        .iter()
        .any(|ext| pack.has(&format!("{key}.{ext}")))
}

/// A menu track is always required, even if a station plays it too.
/// Only a separate, unmounted station may be absent from a base install.
pub fn local_music_track(key: &str) -> bool {
    ff_core::radio_packs::pack_for_key(key).is_none_or(|pack| {
        !pack.is_download()
            || pack.slot().is_pointed()
            || freight_fate::audio::has_shipped_asset(
                &format!("music/{key}"),
                freight_fate::audio::MUSIC_EXTENSIONS,
            )
    })
}

/// Whether the shipped `music.pak` (or a loose tree) can answer a lookup.
pub fn shipped_music() -> bool {
    shipped_pack(assets_pack::DEFAULT_MUSIC_PACK_NAME, "music")
}

fn shipped_pack(name: &str, what: &str) -> bool {
    // Loose effects do not establish that the builder has music too.
    let marker = if name == assets_pack::DEFAULT_MUSIC_PACK_NAME {
        "music"
    } else {
        "ui"
    };
    if assets_dir().join(marker).is_dir() {
        return true;
    }
    let path = assets_pack::default_pack_dir().join(name);
    if assets_pack::pack_available(&path) {
        return true;
    }
    if assets_pack::is_lfs_pointer(&path) {
        eprintln!(
            "SKIPPING: no shipped {what}. {} is a leftover Git LFS pointer, not the \
             pack. The packs are plain files now: `git checkout -- assets/{name}` \
             restores sounds.pak, and cargo tools build-release downloads music.pak.",
            path.display()
        );
    } else {
        eprintln!(
            "SKIPPING: no shipped {what}. Neither the loose sound tree nor {} is here.",
            path.display()
        );
    }
    false
}

/// Poll `cond` every 10 ms for up to `timeout`.
pub fn wait_for(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    cond()
}

/// A 16-bit PCM WAV of `seconds` of a 440 Hz sine at 44.1 kHz, `channels`
/// wide.
pub fn sine_wav(seconds: f64, channels: u16) -> Vec<u8> {
    let rate: u32 = 44100;
    let frames = (seconds * rate as f64).round() as u32;
    let block = channels as u32 * 2;
    let data_len = frames * block;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * block).to_le_bytes());
    out.extend_from_slice(&(block as u16).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let t = i as f64 / rate as f64;
        let s = ((t * 440.0 * std::f64::consts::TAU).sin() * 0.5 * i16::MAX as f64) as i16;
        for _ in 0..channels {
            out.extend_from_slice(&s.to_le_bytes());
        }
    }
    out
}

/// A tiny Shoutcast-style server on localhost: every connection gets the
/// same body, with ICY metadata interleaved every `metaint` bytes when a
/// title is given. Stands in for the station the Python tests faked.
pub struct IcyServer {
    pub url: String,
    pub connections: Arc<AtomicUsize>,
    /// The head of every request, in arrival order.
    pub requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

const METAINT: usize = 8192;

fn icy_body(audio: &[u8], title: Option<&str>) -> Vec<u8> {
    let Some(title) = title else {
        return audio.to_vec();
    };
    let mut block = format!("StreamTitle='{title}';StreamUrl='';").into_bytes();
    let pad = (16 - block.len() % 16) % 16;
    block.resize(block.len() + pad, 0);
    let len_byte = (block.len() / 16) as u8;
    let mut out = Vec::with_capacity(audio.len() + audio.len() / METAINT * (block.len() + 1));
    for chunk in audio.chunks(METAINT) {
        out.extend_from_slice(chunk);
        if chunk.len() == METAINT {
            out.push(len_byte);
            out.extend_from_slice(&block);
        }
    }
    out
}

fn serve_one(mut socket: TcpStream, headers: &str, body: &[u8], requests: &Mutex<Vec<String>>) {
    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
    // A listener that stops reading (a full buffer nobody plays) must not
    // hold the server's shutdown forever.
    let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
    let mut request = Vec::new();
    let mut buf = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match socket.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&buf[..n]),
        }
    }
    requests
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(String::from_utf8_lossy(&request).into_owned());
    let _ = socket.write_all(headers.as_bytes());
    let _ = socket.write_all(body);
    let _ = socket.flush();
    // Keep the connection open a moment so a reader that wants more sees a
    // clean end, not a reset mid-buffer.
    std::thread::sleep(Duration::from_millis(200));
    let _ = socket.shutdown(std::net::Shutdown::Both);
}

impl IcyServer {
    pub fn start(audio: Vec<u8>, title: Option<&str>) -> IcyServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind localhost");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let port = listener.local_addr().unwrap().port();
        let body = icy_body(&audio, title);
        let mut headers = String::from(
            "ICY 200 OK\r\nicy-name: Freight Fate test station\r\nContent-Type: audio/wav\r\n",
        );
        if title.is_some() {
            headers.push_str(&format!("icy-metaint: {METAINT}\r\n"));
        }
        headers.push_str("\r\n");
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let connections = Arc::clone(&connections);
            let requests = Arc::clone(&requests);
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                let mut workers: Vec<JoinHandle<()>> = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((socket, _)) => {
                            connections.fetch_add(1, Ordering::SeqCst);
                            let _ = socket.set_nonblocking(false);
                            let headers = headers.clone();
                            let body = body.clone();
                            let requests = Arc::clone(&requests);
                            workers.push(std::thread::spawn(move || {
                                serve_one(socket, &headers, &body, &requests)
                            }));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(10)),
                    }
                }
                for worker in workers {
                    let _ = worker.join();
                }
            })
        };
        IcyServer {
            url: format!("http://127.0.0.1:{port}/live"),
            connections,
            requests,
            stop,
            thread: Some(thread),
        }
    }

    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// The head of the latest request, or "" before any.
    pub fn last_request(&self) -> String {
        let requests = self.requests.lock().unwrap_or_else(|e| e.into_inner());
        requests.last().cloned().unwrap_or_default()
    }
}

impl Drop for IcyServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
