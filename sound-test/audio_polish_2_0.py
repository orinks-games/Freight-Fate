#!/usr/bin/env python3
"""Deterministic Career 2.0 audio mastering, audition, and verification tool.

Reads the baseline pre-polish `assets/sounds.pak` (from `build/sounds_baseline.pak`
or `git show feat/career-2.0:assets/sounds.pak`), applies the ear-verified DSP
chain per asset, writes categorized BEFORE/AFTER WAV pairs plus `audition.py`
into `sound-test/audio-audit-samples/` (untracked), and rebuilds
`assets/sounds.pak` cleanly in the exact `FFPK1\\0` format while keeping the
manifest and all untouched licensed `engine_stereo/` Mack 427 cuts byte-identical.

Usage:
    python sound-test/audio_polish_2_0.py            # polish, stage samples, verify
    python sound-test/audio_polish_2_0.py --verify   # verify assets/sounds.pak only
    python sound-test/audio_polish_2_0.py --sync-credits  # repack updating CREDITS.md only
"""

from __future__ import annotations

import argparse
import io
import json
import math
import os
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy import signal

REPO_ROOT = Path(__file__).resolve().parent.parent
SOUNDS_PAK = REPO_ROOT / "assets" / "sounds.pak"
CREDITS_MD = REPO_ROOT / "assets" / "sounds" / "CREDITS.md"
BASELINE_PAK = REPO_ROOT / "build" / "sounds_baseline.pak"
AUDIT_DIR = REPO_ROOT / "sound-test" / "audio-audit-samples"
AUDIO_TSV = REPO_ROOT / "docs" / "audio-levels" / "sounds.tsv"

PACK_MAGIC = b"FFPK1\0"
XOR_KEY = bytes([
    0x8F, 0x3A, 0x51, 0xC7, 0xE2, 0x94, 0x6D, 0x0B,
    0xB8, 0x5F, 0x13, 0xA6, 0xC9, 0x4E, 0x72, 0xD1,
    0x0D, 0x6B, 0x38, 0xF5, 0xA1, 0xC8, 0x4E, 0x97,
    0x62, 0x5D, 0x0F, 0x3B, 0xB7, 0xA9, 0xC1, 0xE4,
    0x49, 0xE8, 0xD2, 0x76, 0x1B, 0x5F, 0xA3, 0xC0,
    0x87, 0xD4, 0xE9, 0x1F, 0x6A, 0x2C, 0x53, 0xB8,
    0xF0, 0xB6, 0x24, 0x9D, 0xCD, 0x71, 0x83, 0xEA,
    0x5E, 0x40, 0xF9, 0x2C, 0x37, 0xA8, 0xD1, 0x65,
])
ZIP_EPOCH = (1980, 1, 1, 0, 0, 0)

# Entries intentionally left untouched byte-for-byte
UNTOUCHED_ENGINE_PREFIXES = ("engine_stereo/ladder/",)
UNTOUCHED_EXACT = {
    "engine_stereo/idle.wav",
    "engine_stereo/low.wav",
    "engine_stereo/low_coast.wav",
    "engine_stereo/mid.wav",
    "engine_stereo/mid_coast.wav",
    "engine_stereo/midhigh.wav",
    "engine_stereo/midhigh_coast.wav",
    "engine_stereo/high.wav",
    "engine_stereo/high_pull.wav",
    "engine_stereo/high_coast.wav",
    "engine_stereo/start.wav",
    "engine_stereo/loopcheck-ladder.json",
    "engine_stereo/ladder/bands.json",
    "events/police_siren.ogg",
}


# ---------------------------------------------------------------------------
# Pack I/O
# ---------------------------------------------------------------------------

def xor_mask(data: bytes) -> bytes:
    buf = bytearray(data)
    key_len = len(XOR_KEY)
    for i in range(len(buf)):
        buf[i] ^= XOR_KEY[i % key_len]
    return bytes(buf)


def read_pack(path: Path) -> dict[str, bytes]:
    raw = path.read_bytes()
    if not raw.startswith(PACK_MAGIC):
        raise RuntimeError(f"Not a Freight Fate sound pack: {path}")
    payload = xor_mask(raw[len(PACK_MAGIC):])
    entries: dict[str, bytes] = {}
    with zipfile.ZipFile(io.BytesIO(payload), "r") as zf:
        for name in sorted(zf.namelist()):
            entries[name] = zf.read(name)
    return entries


def write_pack(path: Path, entries: dict[str, bytes]) -> None:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for name in sorted(entries):
            info = zipfile.ZipInfo(name, date_time=ZIP_EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            zf.writestr(info, entries[name])
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(PACK_MAGIC + xor_mask(buf.getvalue()))


def ensure_baseline_pack() -> Path:
    if BASELINE_PAK.is_file():
        return BASELINE_PAK
    BASELINE_PAK.parent.mkdir(parents=True, exist_ok=True)
    try:
        res = subprocess.run(
            ["git", "show", "feat/career-2.0:assets/sounds.pak"],
            cwd=REPO_ROOT,
            capture_output=True,
            check=True,
        )
        BASELINE_PAK.write_bytes(res.stdout)
        return BASELINE_PAK
    except subprocess.CalledProcessError:
        BASELINE_PAK.write_bytes(SOUNDS_PAK.read_bytes())
        return BASELINE_PAK


# ---------------------------------------------------------------------------
# Audio decoding, encoding, and measurement
# ---------------------------------------------------------------------------

def decode_bytes(raw: bytes, ext: str) -> tuple[np.ndarray, int]:
    with tempfile.NamedTemporaryFile(suffix=f".{ext}", delete=False) as tf:
        tf.write(raw)
        tmp = Path(tf.name)
    try:
        data, sr = sf.read(tmp, dtype="float64", always_2d=True)
        return data, int(sr)
    finally:
        tmp.unlink(missing_ok=True)


def encode_audio(data: np.ndarray, sr: int, ext: str) -> bytes:
    clipped = np.clip(data, -1.0, 1.0)
    if clipped.shape[1] == 1:
        clipped_out = clipped[:, 0]
    else:
        clipped_out = clipped[:, :2]

    with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as wf:
        wav_path = Path(wf.name)
    ogg_path = wav_path.with_suffix(".ogg")
    try:
        sf.write(wav_path, clipped_out, sr, subtype="PCM_16")
        if ext == "wav":
            return wav_path.read_bytes()
        if ext == "ogg":
            subprocess.run(
                [
                    "ffmpeg", "-y", "-loglevel", "error",
                    "-i", str(wav_path),
                    "-c:a", "libvorbis", "-q:a", "6",
                    str(ogg_path),
                ],
                check=True,
            )
            return ogg_path.read_bytes()
        raise ValueError(f"Unsupported extension: {ext}")
    finally:
        wav_path.unlink(missing_ok=True)
        ogg_path.unlink(missing_ok=True)


def k_weight(x: np.ndarray, sr: int) -> np.ndarray:
    f0, gain_db, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = math.tan(math.pi * f0 / sr)
    vh = 10.0 ** (gain_db / 20.0)
    vb = vh ** 0.4996667741545416
    a0 = 1.0 + k / q + k * k
    y = signal.lfilter(
        [(vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0],
        [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        x,
        axis=0,
    )
    f0, q = 38.13547087602444, 0.5003270373238773
    k = math.tan(math.pi * f0 / sr)
    a0 = 1.0 + k / q + k * k
    y = signal.lfilter(
        [1.0 / a0, -2.0 / a0, 1.0 / a0],
        [1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        y,
        axis=0,
    )
    return y


def measure_lufs(d: np.ndarray, sr: int) -> tuple[float, float | None]:
    kw = k_weight(d, sr)
    pwr = np.sum(kw ** 2, axis=1)
    win = max(1, int(0.4 * sr))
    hop = max(1, int(0.05 * sr))
    if len(pwr) < win:
        mom = -0.691 + 10.0 * math.log10(float(np.mean(pwr)) + 1e-12)
        return mom, None
    csum = np.concatenate([[0.0], np.cumsum(pwr)])
    starts = np.arange(0, len(pwr) - win + 1, hop)
    blocks = (csum[starts + win] - csum[starts]) / win
    mom = -0.691 + 10.0 * math.log10(float(np.max(blocks)) + 1e-12)
    valid = blocks[blocks > 10.0 ** ((-70.0 + 0.691) / 10.0)]
    if len(valid) == 0:
        return mom, -70.0
    rel = float(np.mean(valid)) * (10.0 ** (-10.0 / 10.0))
    valid2 = valid[valid > rel]
    intl = -0.691 + 10.0 * math.log10(float(np.mean(valid2)) + 1e-12) if len(valid2) else -70.0
    return mom, intl


def true_peak_db(d: np.ndarray) -> float:
    if len(d) >= 8:
        os4 = signal.resample_poly(d, 4, 1, axis=0)
        tp = float(np.max(np.abs(os4))) + 1e-12
    else:
        tp = float(np.max(np.abs(d))) + 1e-12
    return 20.0 * math.log10(tp)


def measure_stats(d: np.ndarray, sr: int) -> dict[str, float]:
    mom, intl = measure_lufs(d, sr)
    tp = true_peak_db(d)
    dc = float(np.max(np.abs(np.mean(d, axis=0))))
    lr_diff = 0.0
    corr = 1.0
    if d.shape[1] == 2:
        rl = math.sqrt(float(np.mean(d[:, 0] ** 2)) + 1e-12)
        rr = math.sqrt(float(np.mean(d[:, 1] ** 2)) + 1e-12)
        lr_diff = 20.0 * math.log10(rl / rr)
        denom = math.sqrt(float(np.sum(d[:, 0] ** 2) * np.sum(d[:, 1] ** 2))) + 1e-12
        corr = float(np.sum(d[:, 0] * d[:, 1]) / denom)
    rms = float(np.sqrt(np.mean(d ** 2))) + 1e-12
    edge_jump = float(np.max(np.abs(d[-1] - d[0]))) / rms
    return {
        "sr": float(sr),
        "ch": float(d.shape[1]),
        "frames": float(len(d)),
        "dur": len(d) / sr,
        "mom": mom,
        "int": intl if intl is not None else mom,
        "int_raw": intl,
        "tp": tp,
        "dc": dc,
        "lr_diff": lr_diff,
        "corr": corr,
        "edge_jump": edge_jump,
    }


# ---------------------------------------------------------------------------
# DSP building blocks
# ---------------------------------------------------------------------------

def hp20(d: np.ndarray, sr: int) -> np.ndarray:
    if len(d) < 32:
        return d - np.mean(d, axis=0, keepdims=True)
    sos = signal.butter(2, 22.0, btype="highpass", fs=sr, output="sos")
    out = signal.sosfiltfilt(sos, d, axis=0)
    return out - np.mean(out, axis=0, keepdims=True)


def lp(d: np.ndarray, sr: int, fc: float, order: int = 2) -> np.ndarray:
    sos = signal.butter(order, min(fc, sr * 0.45), btype="lowpass", fs=sr, output="sos")
    return signal.sosfiltfilt(sos, d, axis=0)


def bp(d: np.ndarray, sr: int, lo: float, hi: float, order: int = 2) -> np.ndarray:
    sos = signal.butter(order, [lo, min(hi, sr * 0.45)], btype="bandpass", fs=sr, output="sos")
    return signal.sosfiltfilt(sos, d, axis=0)


def resamp(d: np.ndarray, sr: int, target_sr: int) -> np.ndarray:
    if sr == target_sr:
        return d
    g = math.gcd(sr, target_sr)
    return signal.resample_poly(d, target_sr // g, sr // g, axis=0)


def to_mono(d: np.ndarray) -> np.ndarray:
    if d.shape[1] == 1:
        return d
    return np.mean(d, axis=1, keepdims=True)


def to_stereo(d: np.ndarray) -> np.ndarray:
    if d.shape[1] == 2:
        return d
    return np.repeat(d, 2, axis=1)


def center_lr(d: np.ndarray) -> np.ndarray:
    if d.shape[1] != 2:
        return d
    rl = math.sqrt(float(np.mean(d[:, 0] ** 2)) + 1e-12)
    rr = math.sqrt(float(np.mean(d[:, 1] ** 2)) + 1e-12)
    avg = math.sqrt(rl * rr)
    out = d.copy()
    out[:, 0] *= avg / rl
    out[:, 1] *= avg / rr
    return out


def tighten_ms(d: np.ndarray, side_scale: float) -> np.ndarray:
    if d.shape[1] != 2:
        return d
    mid = 0.5 * (d[:, 0] + d[:, 1])
    side = 0.5 * (d[:, 0] - d[:, 1]) * side_scale
    return np.column_stack([mid + side, mid - side])


def biquad_shelf(d: np.ndarray, sr: int, fc: float, gain_db: float, kind: str = "high", slope: float = 0.7) -> np.ndarray:
    amp = 10.0 ** (gain_db / 40.0)
    w0 = 2.0 * math.pi * fc / sr
    cw, sw = math.cos(w0), math.sin(w0)
    alpha = sw / 2.0 * math.sqrt((amp + 1.0 / amp) * (1.0 / slope - 1.0) + 2.0)
    sq = 2.0 * math.sqrt(amp) * alpha
    if kind == "low":
        b0 = amp * ((amp + 1.0) - (amp - 1.0) * cw + sq)
        b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cw)
        b2 = amp * ((amp + 1.0) - (amp - 1.0) * cw - sq)
        a0 = (amp + 1.0) + (amp - 1.0) * cw + sq
        a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cw)
        a2 = (amp + 1.0) + (amp - 1.0) * cw - sq
    else:
        b0 = amp * ((amp + 1.0) + (amp - 1.0) * cw + sq)
        b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cw)
        b2 = amp * ((amp + 1.0) + (amp - 1.0) * cw - sq)
        a0 = (amp + 1.0) - (amp - 1.0) * cw + sq
        a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cw)
        a2 = (amp + 1.0) - (amp - 1.0) * cw - sq
    return signal.lfilter([b0 / a0, b1 / a0, b2 / a0], [1.0, a1 / a0, a2 / a0], d, axis=0)


def biquad_peak(d: np.ndarray, sr: int, fc: float, gain_db: float, q: float = 1.4) -> np.ndarray:
    amp = 10.0 ** (gain_db / 40.0)
    w0 = 2.0 * math.pi * fc / sr
    cw, sw = math.cos(w0), math.sin(w0)
    alpha = sw / (2.0 * q)
    b0 = 1.0 + alpha * amp
    b1 = -2.0 * cw
    b2 = 1.0 - alpha * amp
    a0 = 1.0 + alpha / amp
    a1 = -2.0 * cw
    a2 = 1.0 - alpha / amp
    return signal.lfilter([b0 / a0, b1 / a0, b2 / a0], [1.0, a1 / a0, a2 / a0], d, axis=0)


def fade_edges(d: np.ndarray, sr: int, in_ms: float = 6.0, out_ms: float = 12.0) -> np.ndarray:
    out = d.copy()
    ni = min(len(out) // 4, int(in_ms * sr / 1000.0))
    no = min(len(out) // 3, int(out_ms * sr / 1000.0))
    if ni > 1:
        w = 0.5 - 0.5 * np.cos(np.pi * np.arange(ni) / ni)
        out[:ni] *= w[:, None]
    if no > 1:
        w = 0.5 + 0.5 * np.cos(np.pi * np.arange(no) / no)
        out[-no:] *= w[:, None]
    return out


def soft_limit(d: np.ndarray, ceil_db: float = -1.5, knee_ratio: float = 0.72) -> np.ndarray:
    ceil = 10.0 ** (ceil_db / 20.0)
    knee = ceil * knee_ratio
    ab = np.abs(d)
    over = np.maximum(0.0, ab - knee)
    span = ceil - knee
    shaped = np.where(ab > knee, np.sign(d) * (knee + span * np.tanh(over / span)), d)
    return shaped


def norm_mom(d: np.ndarray, sr: int, target_lufs: float, ceil_db: float = -2.2, knee_ratio: float = 0.68) -> np.ndarray:
    cur, _ = measure_lufs(d, sr)
    gain = 10.0 ** ((target_lufs - cur) / 20.0)
    out = soft_limit(d * gain, ceil_db=ceil_db, knee_ratio=knee_ratio)
    # One gentle pass if soft limiting reduced momentary loudness significantly
    cur2, _ = measure_lufs(out, sr)
    if target_lufs - cur2 > 0.6:
        gain2 = 10.0 ** ((target_lufs - cur2) / 20.0)
        out = soft_limit(out * gain2, ceil_db=ceil_db, knee_ratio=knee_ratio)
    return out


def norm_int(d: np.ndarray, sr: int, target_lufs: float, ceil_db: float = -2.0) -> np.ndarray:
    mom, intl = measure_lufs(d, sr)
    cur = intl if intl is not None else mom
    gain = 10.0 ** ((target_lufs - cur) / 20.0)
    return soft_limit(d * gain, ceil_db=ceil_db)


def make_seamless_loop(d: np.ndarray, sr: int, xfade_s: float = 0.30) -> np.ndarray:
    xf = min(len(d) // 4, int(xfade_s * sr))
    if xf < 16:
        return d
    t = np.linspace(0.0, math.pi / 2.0, xf)[:, None]
    blend = d[-xf:] * np.cos(t) + d[:xf] * np.sin(t)
    return np.vstack([d[xf:-xf], blend])


def pitch_shift_keep_len(d: np.ndarray, sr: int, ratio: float, target_len: int) -> np.ndarray:
    up = int(round(1000))
    down = int(round(1000 * ratio))
    shifted = signal.resample_poly(d, up, down, axis=0)
    if len(shifted) >= target_len:
        return shifted[:target_len]
    pad = np.zeros((target_len - len(shifted), d.shape[1]), dtype="float64")
    return np.vstack([shifted, pad])


# ---------------------------------------------------------------------------
# Per-asset improvement plan
# ---------------------------------------------------------------------------

def process_all(baseline: dict[str, bytes]) -> tuple[dict[str, bytes], list[tuple[str, str, np.ndarray, int, np.ndarray, int, bool]]]:
    """Return (new_entries, audit_items) where each audit item is:
    (category_folder, name, before_data, before_sr, after_data, after_sr, is_loop).
    """
    out_entries = dict(baseline)
    audit_items: list[tuple[str, str, np.ndarray, int, np.ndarray, int, bool]] = []

    def decode(name: str) -> tuple[np.ndarray, int]:
        ext = name.rsplit(".", 1)[1]
        return decode_bytes(baseline[name], ext)

    def commit(cat: str, name: str, bd: np.ndarray, bsr: int, ad: np.ndarray, asr: int, is_loop: bool = False) -> None:
        ext = name.rsplit(".", 1)[1]
        out_entries[name] = encode_audio(ad, asr, ext)
        audit_items.append((cat, name, bd, bsr, ad, asr, is_loop))

    # ---- 1. POI & AMBIENT ----
    d, sr = decode("poi/rest_stop_night.ogg")
    a = d.copy()
    a[:, 1] = -a[:, 1]  # fix -0.94 phase inversion
    a = norm_mom(center_lr(hp20(a, sr)), sr, -32.0, -2.0)
    commit("04_weather_ambient_poi", "poi/rest_stop_night.ogg", d, sr, a, sr, True)

    d, sr = decode("poi/facility_gate.ogg")
    a = norm_mom(center_lr(hp20(resamp(d, sr, 44100), 44100)), 44100, -22.5, -2.0)
    commit("04_weather_ambient_poi", "poi/facility_gate.ogg", d, sr, a, 44100, True)

    d, sr = decode("poi/dock_and_deliver.ogg")
    a = fade_edges(soft_limit(center_lr(hp20(d, sr)), -1.5), sr, 5, 15)
    commit("04_weather_ambient_poi", "poi/dock_and_deliver.ogg", d, sr, a, sr, False)

    d_open, sr_open = decode("ambient/birds_day.ogg")
    d_old, sr_old = decode("ambient/birds_day_sealed.ogg")
    a = norm_mom(lp(to_mono(hp20(d_open, sr_open)), sr_open, 1050.0, 3), sr_open, -34.0, -6.0)
    commit("04_weather_ambient_poi", "ambient/birds_day_sealed.ogg", d_old, sr_old, a, sr_open, True)

    d_ins, sr_ins = decode("ambient/insects.ogg")
    a_ins = make_seamless_loop(biquad_shelf(center_lr(hp20(d_ins, sr_ins)), sr_ins, 5500.0, -3.0, "high"), sr_ins, 0.35)
    a_ins = norm_mom(a_ins, sr_ins, -30.0, -4.0)
    commit("04_weather_ambient_poi", "ambient/insects.ogg", d_ins, sr_ins, a_ins, sr_ins, True)

    d_old, sr_old = decode("ambient/insects_sealed.ogg")
    a_ins_s = norm_mom(lp(to_mono(a_ins), sr_ins, 2200.0, 3), sr_ins, -33.5, -6.0)
    commit("04_weather_ambient_poi", "ambient/insects_sealed.ogg", d_old, sr_old, a_ins_s, sr_ins, True)

    for key in ["ambient/menu_dispatch_office.ogg", "ambient/menu_night_lot.ogg", "ambient/menu_yard.ogg"]:
        d, sr = decode(key)
        a = norm_int(center_lr(hp20(d, sr)), sr, -31.0, -4.0)
        commit("04_weather_ambient_poi", key, d, sr, a, sr, True)

    d, sr = decode("ambient/warehouse.ogg")
    a = center_lr(soft_limit(center_lr(hp20(d, sr)), -8.0, knee_ratio=0.50))
    commit("04_weather_ambient_poi", "ambient/warehouse.ogg", d, sr, a, sr, True)

    # ---- 2. WEATHER ----
    d, sr = decode("weather/wind.ogg")
    a = soft_limit(center_lr(hp20(d, sr)), -2.0)
    commit("04_weather_ambient_poi", "weather/wind.ogg", d, sr, a, sr, True)

    d, sr = decode("weather/rain_light.ogg")
    a = soft_limit(center_lr(hp20(d, sr)) * 2.4, -3.5)
    a = norm_mom(biquad_shelf(a, sr, 500.0, 2.5, "low"), sr, -22.0, -2.0)
    commit("04_weather_ambient_poi", "weather/rain_light.ogg", d, sr, a, sr, True)

    d, sr = decode("weather/snow_wind.ogg")
    rng = np.random.default_rng(77)
    wind_bed = lp(hp20(rng.standard_normal(d.shape), sr), sr, 480.0, 2)
    wind_bed = make_seamless_loop(np.vstack([wind_bed, wind_bed[: int(0.5 * sr)]]), sr, 0.5)[: len(d)]
    wind_bed = wind_bed / (math.sqrt(float(np.mean(wind_bed ** 2))) + 1e-12) * 0.025
    t_s = np.arange(len(d)) / sr
    gust = 0.78 + 0.22 * np.sin(2.0 * math.pi * t_s / (len(d) / sr) * 2.0)
    snow_clean = soft_limit(biquad_shelf(center_lr(hp20(d, sr)), sr, 5000.0, -5.0, "high") * 2.5, -4.0)
    a = norm_mom(snow_clean + wind_bed * gust[:, None], sr, -24.0, -2.0)
    commit("04_weather_ambient_poi", "weather/snow_wind.ogg", d, sr, a, sr, True)

    for key in ["weather/rain_heavy.ogg", "weather/fog_horn.ogg"]:
        d, sr = decode(key)
        a = soft_limit(center_lr(hp20(d, sr)), -1.5)
        commit("04_weather_ambient_poi", key, d, sr, a, sr, True)

    d, sr = decode("weather/thunder.ogg")
    a = soft_limit(hp20(d, sr), -1.5)
    commit("04_weather_ambient_poi", "weather/thunder.ogg", d, sr, a, sr, False)

    # ---- 3. EVENTS ----
    d, sr = decode("events/hazard_warning.ogg")
    a = fade_edges(norm_mom(center_lr(biquad_shelf(lp(hp20(d, sr), sr, 3600.0), sr, 240.0, 2.5, "low")), sr, -12.5, -2.2), sr, 6, 12)
    commit("01_events", "events/hazard_warning.ogg", d, sr, a, sr)

    d, sr = decode("events/inspection_warning.ogg")
    a = fade_edges(norm_mom(center_lr(biquad_shelf(lp(hp20(d, sr), sr, 3000.0, 3), sr, 1000.0, 3.0, "low")), sr, -14.5, -2.2), sr, 6, 15)
    commit("01_events", "events/inspection_warning.ogg", d, sr, a, sr)

    d, sr = decode("events/hazard_clear.ogg")
    a = fade_edges(norm_mom(center_lr(hp20(d, sr)), sr, -15.5, -2.2), sr, 5, 15)
    commit("01_events", "events/hazard_clear.ogg", d, sr, a, sr)

    d, sr = decode("events/ramp_light_green.ogg")
    a = fade_edges(norm_mom(center_lr(hp20(d, sr)), sr, -14.0, -2.2), sr, 5, 12)
    commit("01_events", "events/ramp_light_green.ogg", d, sr, a, sr)

    d, sr = decode("events/ramp_light_red.ogg")
    a = fade_edges(norm_mom(center_lr(biquad_shelf(hp20(d, sr), sr, 3500.0, -4.5, "high")), sr, -12.5, -2.2), sr, 5, 12)
    commit("01_events", "events/ramp_light_red.ogg", d, sr, a, sr)

    for key, tgt in [("events/turn_left.ogg", -11.0), ("events/turn_right.ogg", -11.0), ("events/turn_ahead.ogg", -11.5)]:
        d, sr = decode(key)
        a = fade_edges(norm_mom(to_mono(hp20(d, sr)), sr, tgt, -2.2), sr, 4, 12)
        commit("01_events", key, d, sr, a, sr)

    d, sr = decode("events/state_crossing.ogg")
    a = fade_edges(norm_mom(center_lr(hp20(d, sr)), sr, -14.0, -2.2), sr, 5, 15)
    commit("01_events", "events/state_crossing.ogg", d, sr, a, sr)

    d, sr = decode("events/spike_strip.ogg")
    a = fade_edges(norm_mom(center_lr(biquad_shelf(hp20(d, sr), sr, 4500.0, -4.0, "high")), sr, -10.5, -2.2), sr, 6, 30)
    commit("01_events", "events/spike_strip.ogg", d, sr, a, sr)

    for key in ["events/scale_green.ogg", "events/scale_red.ogg"]:
        d, sr = decode(key)
        a = fade_edges(norm_mom(hp20(d, sr), sr, -10.3, -2.2), sr, 3, 8)
        commit("01_events", key, d, sr, a, sr)

    for key in ["events/construction_zone.ogg", "events/toll_charged.ogg", "events/traffic_slowing.ogg", "events/weigh_station_warning.ogg"]:
        d, sr = decode(key)
        a = fade_edges(soft_limit(center_lr(hp20(d, sr)), -2.2), sr, 5, 15)
        commit("01_events", key, d, sr, a, sr)

    # ---- 4. VEHICLE ALERTS, COLLISION, AIR, DUFF CUES, DC FIXES ----
    d, sr = decode("vehicle/tire_screech.ogg")
    a = fade_edges(norm_mom(biquad_peak(biquad_shelf(center_lr(hp20(d, sr)), sr, 4000.0, -4.0, "high"), sr, 2100.0, -4.5, 1.2), sr, -11.0, -1.5), sr, 15, 60)
    commit("02_vehicle_alerts", "vehicle/tire_screech.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/brake_squeal.ogg")
    a = fade_edges(norm_mom(biquad_peak(biquad_shelf(center_lr(hp20(d, sr)), sr, 4200.0, -5.0, "high"), sr, 5000.0, -4.0, 1.2), sr, -13.0, -1.5), sr, 15, 40)
    commit("02_vehicle_alerts", "vehicle/brake_squeal.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/low_air_buzzer.ogg")
    a = fade_edges(norm_mom(biquad_shelf(center_lr(hp20(d, sr)), sr, 4200.0, -5.0, "high"), sr, -10.5, -1.5), sr, 6, 15)
    commit("02_vehicle_alerts", "vehicle/low_air_buzzer.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/air_dryer_purge.ogg")
    a = fade_edges(norm_mom(center_lr(biquad_shelf(lp(hp20(d, sr), sr, 6800.0), sr, 250.0, 3.0, "low")), sr, -13.0, -2.2), sr, 5, 60)
    commit("02_vehicle_alerts", "vehicle/air_dryer_purge.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/air_pressurize.ogg")
    a = norm_mom(make_seamless_loop(biquad_shelf(lp(hp20(d, sr), sr, 5400.0, 2), sr, 260.0, 2.5, "low"), sr, 0.35), sr, -23.0, -4.0)
    commit("02_vehicle_alerts", "vehicle/air_pressurize.ogg", d, sr, a, sr, True)

    d, sr = decode("vehicle/brake_hiss_bed.ogg")
    a = norm_mom(make_seamless_loop(lp(hp20(d, sr), sr, 5800.0, 2), sr, 0.30), sr, -19.5, -4.0)
    commit("02_vehicle_alerts", "vehicle/brake_hiss_bed.ogg", d, sr, a, sr, True)

    d, sr = decode("vehicle/brake_air.ogg")
    a = soft_limit(biquad_shelf(hp20(d, sr), sr, 7500.0, -3.5, "high"), -1.5)
    commit("02_vehicle_alerts", "vehicle/brake_air.ogg", d, sr, a, sr)

    # Duff brake_release: fix decorrelated stereo (-0.02 corr, -2.24 dB) cleanly
    d, sr = decode("vehicle/brake_release.ogg")
    br_m = hp20(d, sr)
    # 0.70*L + 0.30*R preserves crisp valve release character; add tiny coherent room width
    mono_br = 0.70 * br_m[:, 0] + 0.30 * br_m[:, 1]
    br_st = np.column_stack([mono_br, mono_br])
    br_eq = biquad_shelf(br_st, sr, 4500.0, -3.5, "high")
    a = fade_edges(norm_mom(br_eq, sr, -18.5, -2.5), sr, 4, 15)
    commit("02_vehicle_alerts", "vehicle/brake_release.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/brake_set.ogg")
    a = fade_edges(norm_mom(biquad_shelf(center_lr(hp20(d, sr)), sr, 4500.0, -3.5, "high"), sr, -18.0, -2.5), sr, 4, 15)
    commit("02_vehicle_alerts", "vehicle/brake_set.ogg", d, sr, a, sr)

    # Duff horn.ogg: MUST keep exact 44100 Hz sample count (HORN_LOOP_START=11816..12379)
    d, sr = decode("vehicle/horn.ogg")
    a = soft_limit(center_lr(tighten_ms(hp20(d, sr), 0.45)) * (10.0 ** (2.5 / 20.0)), -2.0)
    assert sr == 44100 and len(a) == len(d), f"Horn alignment changed: {sr}, {len(a)} != {len(d)}"
    commit("02_vehicle_alerts", "vehicle/horn.ogg", d, sr, a, sr)

    # Heavy chassis crash weight on vehicle/collision.ogg
    d, sr = decode("vehicle/collision.ogg")
    n = len(d)
    t_ax = np.arange(n) / sr
    f_sweep = 115.0 * np.exp(-t_ax / 0.09) + 42.0
    ph = 2.0 * math.pi * np.cumsum(f_sweep) / sr
    thump = 0.55 * np.sin(ph) * np.exp(-t_ax / 0.16) * np.minimum(1.0, t_ax / 0.004)
    rng_c = np.random.default_rng(2026)
    rattle = lp(rng_c.standard_normal((n, 2)), sr, 280.0) * (0.28 * np.exp(-t_ax / 0.28)[:, None])
    crunch = biquad_shelf(center_lr(hp20(d, sr)), sr, 6000.0, -4.5, "high")
    a = fade_edges(norm_mom(crunch * 0.72 + thump[:, None] + rattle, sr, -10.5, -2.5), sr, 3, 40)
    commit("02_vehicle_alerts", "vehicle/collision.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/lane_drift.ogg")
    a = fade_edges(norm_mom(biquad_shelf(center_lr(hp20(d, sr)), sr, 2600.0, -4.0, "high"), sr, -11.0, -2.2), sr, 5, 10)
    commit("02_vehicle_alerts", "vehicle/lane_drift.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/lane_centered.ogg")
    a = fade_edges(norm_mom(center_lr(hp20(d, sr)), sr, -10.5, -2.2), sr, 6, 15)
    commit("02_vehicle_alerts", "vehicle/lane_centered.ogg", d, sr, a, sr)

    d, sr = decode("vehicle/truck_door.ogg")
    a = fade_edges(norm_mom(biquad_shelf(center_lr(hp20(d, sr)), sr, 180.0, 3.0, "low"), sr, -21.0, -4.5, knee_ratio=0.55), sr, 3, 25)
    commit("02_vehicle_alerts", "vehicle/truck_door.ogg", d, sr, a, sr)

    # Zero-phase DC fixes and peak trims on tactile/WAV vehicle cues
    for key in ["vehicle/edge_clip.wav", "vehicle/edge_strip.wav", "vehicle/transverse_strips.wav", "vehicle/lane_line_cross.wav", "vehicle/rumble_strip.ogg"]:
        d, sr = decode(key)
        a = soft_limit(hp20(d, sr), -2.2)
        commit("02_vehicle_alerts", key, d, sr, a, sr)

    d, sr = decode("vehicle/road_joint.ogg")
    sos_rj = signal.butter(2, 35.0, btype="highpass", fs=sr, output="sos")
    rj = signal.sosfiltfilt(sos_rj, d, axis=0)
    rj = rj - np.mean(rj, axis=0, keepdims=True)
    a = soft_limit(rj, -2.2)
    commit("02_vehicle_alerts", "vehicle/road_joint.ogg", d, sr, a, sr)

    for key in ["vehicle/liquid_hit.wav", "vehicle/liquid_hit_lateral.wav", "vehicle/turbo_blowoff.wav", "vehicle/curve_bink.wav", "vehicle/bridge_joint_03.ogg"]:
        d, sr = decode(key)
        a = soft_limit(hp20(d, sr), -2.0)
        commit("02_vehicle_alerts", key, d, sr, a, sr)

    # ---- 5. SHIFT & SEAM BANKS ----
    for i in range(1, 16):
        key = f"vehicle/shift_auto_{i:02d}.ogg"
        d, sr = decode(key)
        a = norm_mom(hp20(d, sr), sr, -24.5, -2.5, knee_ratio=0.62)
        commit("03_shift_and_seam_banks", key, d, sr, a, sr)

    d, sr = decode("vehicle/gear_shift.ogg")
    a = norm_mom(hp20(d, sr), sr, -24.5, -2.5, knee_ratio=0.62)
    commit("03_shift_and_seam_banks", "vehicle/gear_shift.ogg", d, sr, a, sr)

    for i in range(1, 14):
        key = f"vehicle/shift_manual_{i:02d}.ogg"
        d, sr = decode(key)
        x = hp20(d, sr)
        if i == 12:
            x = lp(x, sr, 2400.0, 2)
        a = norm_mom(x, sr, -25.0, -2.5, knee_ratio=0.62)
        commit("03_shift_and_seam_banks", key, d, sr, a, sr)

    # Replace rev-contaminated shift_manual_14 and shift_manual_15 from clean CC0 siblings
    d03, sr03 = decode("vehicle/shift_manual_03.ogg")
    d14_old, sr14_old = decode("vehicle/shift_manual_14.ogg")
    x14 = biquad_peak(pitch_shift_keep_len(hp20(d03, sr03), sr03, 1.045, len(d14_old)), sr03, 500.0, 2.0, 1.2)
    a14 = fade_edges(norm_mom(x14, sr03, -25.0, -2.5, knee_ratio=0.62), sr03, 4, 15)
    commit("03_shift_and_seam_banks", "vehicle/shift_manual_14.ogg", d14_old, sr14_old, a14, sr03)

    d06, sr06 = decode("vehicle/shift_manual_06.ogg")
    d15_old, sr15_old = decode("vehicle/shift_manual_15.ogg")
    x15 = biquad_peak(pitch_shift_keep_len(hp20(d06, sr06), sr06, 0.955, len(d15_old)), sr06, 900.0, 2.0, 1.2)
    a15 = fade_edges(norm_mom(x15, sr06, -25.0, -2.5, knee_ratio=0.62), sr06, 4, 15)
    commit("03_shift_and_seam_banks", "vehicle/shift_manual_15.ogg", d15_old, sr15_old, a15, sr06)

    for key in [f"vehicle/seam_steer_{i:02d}.ogg" for i in range(1, 5)] + [f"vehicle/seam_drive_{i:02d}.ogg" for i in range(1, 5)]:
        d, sr = decode(key)
        x = hp20(d, sr)
        if key in ("vehicle/seam_steer_02.ogg", "vehicle/seam_drive_03.ogg"):
            x = lp(x, sr, 450.0, 2)
        a = norm_mom(x, sr, -25.5, -4.0)
        commit("03_shift_and_seam_banks", key, d, sr, a, sr)

    # ---- 6. RADIO & TRAFFIC ----
    d, sr = decode("radio/fm_hiss_loop.ogg")
    a = norm_mom(make_seamless_loop(lp(hp20(d, sr), sr, 6200.0, 2), sr, 0.30), sr, -15.5, -3.0)
    commit("05_radio_and_traffic", "radio/fm_hiss_loop.ogg", d, sr, a, sr, True)

    for key in ["radio/static_burst.ogg"] + [f"radio/picket_{i:02d}.ogg" for i in range(1, 7)]:
        d, sr = decode(key)
        a = soft_limit(lp(hp20(d, sr), sr, 6200.0, 2), -1.5)
        commit("05_radio_and_traffic", key, d, sr, a, sr)

    for key, tgt in [
        ("radio/imaging/radio_imaging_impact.ogg", -13.0),
        ("radio/imaging/radio_imaging_riser.ogg", -13.0),
        ("radio/imaging/radio_imaging_stinger.ogg", -13.0),
        ("radio/imaging/radio_imaging_whoosh_long.ogg", -13.0),
        ("radio/imaging/radio_imaging_whoosh_short.ogg", -13.0),
        ("radio/imaging/radio_imaging_shimmer.ogg", -15.5),
    ]:
        d, sr = decode(key)
        x = center_lr(hp20(d, sr))
        if "shimmer" in key:
            x = biquad_shelf(x, sr, 7500.0, -4.5, "high")
        a = fade_edges(norm_mom(x, sr, tgt, -1.5 if tgt > -15 else -2.0), sr, 6, 15)
        commit("05_radio_and_traffic", key, d, sr, a, sr)

    heavy_passes = {
        "traffic/box_truck_pass.ogg", "traffic/box_truck_cross.ogg",
        "traffic/bus_pass.ogg", "traffic/bus_cross.ogg",
        "traffic/semi_pass.ogg", "traffic/semi_cross.ogg",
        "traffic/tractor_pass.ogg", "traffic/tractor_cross.ogg",
    }
    all_passes = sorted(heavy_passes | {
        "traffic/car_pass.ogg", "traffic/car_cross.ogg",
        "traffic/pickup_pass.ogg", "traffic/pickup_cross.ogg",
        "traffic/motorcycle_pass.ogg", "traffic/motorcycle_cross.ogg",
        "traffic/trooper_pass.ogg",
    })
    for key in all_passes:
        d, sr = decode(key)
        x = to_mono(hp20(d, sr))
        if key in ("traffic/tractor_pass.ogg", "traffic/tractor_cross.ogg"):
            t_lin = np.linspace(0.0, 1.0, len(x))
            x = x * (np.sin(math.pi * t_lin) ** 1.35)[:, None]
        tgt = -10.5 if key in heavy_passes else -11.0
        a = fade_edges(norm_mom(x, sr, tgt, -1.5), sr, 10, 25)
        commit("05_radio_and_traffic", key, d, sr, a, sr)

    for key in ["traffic/motorcycle_loop.ogg", "traffic/motorcycle_loop_2.ogg"]:
        d, sr = decode(key)
        env = np.sqrt(lp(d ** 2, sr, 2.5, 2) + 1e-8)
        med = float(np.median(env))
        gain_env = np.clip((med / env) ** 0.72, 0.45, 2.2)
        a = norm_mom(make_seamless_loop(hp20(d * gain_env, sr), sr, 0.45), sr, -18.5, -3.5)
        commit("05_radio_and_traffic", key, d, sr, a, sr, True)

    d, sr = decode("traffic/car_loop.ogg")
    x = biquad_peak(hp20(resamp(d, sr, 48000), 48000), 48000, 750.0, 2.0, 1.0)
    a = norm_mom(x, 48000, -18.8, -4.5)
    commit("05_radio_and_traffic", "traffic/car_loop.ogg", d, sr, a, 48000, True)

    # ---- 7. UI, ENGINE SHUTDOWN, DUFF ENGINE/DRIVER ----
    d, sr = decode("ui/tick.ogg")
    n_tk = int(0.032 * sr)
    tt = np.arange(n_tk) / sr
    rng_tk = np.random.default_rng(19)
    wood = (
        0.70 * np.sin(2.0 * math.pi * 1650.0 * tt) * np.exp(-tt / 0.0035)
        + 0.45 * np.sin(2.0 * math.pi * 2850.0 * tt) * np.exp(-tt / 0.0022)
        + 0.35 * bp(rng_tk.standard_normal((n_tk, 1)), sr, 1200.0, 4200.0, 2)[:, 0] * np.exp(-tt / 0.0025)
    ) * np.minimum(1.0, tt / 0.0008)
    a = norm_mom(np.column_stack([wood, wood]), sr, -18.5, -4.0)
    commit("06_ui_engine_runtime", "ui/tick.ogg", d, sr, a, sr)

    d, sr = decode("ui/warning.ogg")
    a = fade_edges(norm_mom(hp20(d, sr), sr, -10.5, -2.0), sr, 4, 12)
    commit("06_ui_engine_runtime", "ui/warning.ogg", d, sr, a, sr)

    d, sr = decode("ui/notify.ogg")
    a = soft_limit(biquad_peak(hp20(d, sr), sr, 5000.0, -2.5, 1.4), -2.0)
    commit("06_ui_engine_runtime", "ui/notify.ogg", d, sr, a, sr)

    # engine_stereo/shutdown.wav (Mack 427 shutdown match)
    d, sr = decode("engine_stereo/shutdown.wav")
    x = biquad_shelf(biquad_shelf(hp20(d, sr), sr, 260.0, 3.5, "low"), sr, 2400.0, -3.5, "high")
    shift = int(0.0005 * sr)
    side = np.roll(x[:, 0], shift) - x[:, 0]
    out_sd = x.copy()
    out_sd[:, 0] += 0.14 * side
    out_sd[:, 1] -= 0.14 * side
    a = fade_edges(norm_mom(out_sd, sr, -18.5, -3.0), sr, 10, 25)
    commit("06_ui_engine_runtime", "engine_stereo/shutdown.wav", d, sr, a, sr)

    d, sr = decode("engine/start.ogg")
    a = soft_limit(center_lr(hp20(d, sr)), -2.0)
    commit("06_ui_engine_runtime", "engine/start.ogg", d, sr, a, sr)

    d, sr = decode("engine/shutdown.ogg")
    a = soft_limit(center_lr(hp20(d, sr)) * (10.0 ** (3.0 / 20.0)), -2.0)
    commit("06_ui_engine_runtime", "engine/shutdown.ogg", d, sr, a, sr)

    d, sr = decode("driver/yawn.ogg")
    a = soft_limit(center_lr(tighten_ms(hp20(d, sr), 0.30)), -2.0)
    commit("06_ui_engine_runtime", "driver/yawn.ogg", d, sr, a, sr)

    if CREDITS_MD.is_file() and "CREDITS.md" in out_entries:
        out_entries["CREDITS.md"] = CREDITS_MD.read_bytes()

    return out_entries, audit_items


# ---------------------------------------------------------------------------
# Runtime-synthesized Rust cue comparison renders (for audition folder only)
# ---------------------------------------------------------------------------

def render_runtime_comparisons() -> list[tuple[str, str, np.ndarray, int, np.ndarray, int, bool]]:
    sr_old, sr_new = 22050, 44100
    out: list[tuple[str, str, np.ndarray, int, np.ndarray, int, bool]] = []

    def raw_seq(notes: list[tuple[float, float]], gap_s: float, peak: float) -> np.ndarray:
        parts = []
        edge = int(0.008 * sr_old)
        for idx, (f, dur) in enumerate(notes):
            n = int(dur * sr_old)
            i = np.arange(n)
            env = np.ones(n)
            env[:edge] = 0.5 - 0.5 * np.cos(np.pi * np.arange(edge) / edge)
            env[-edge:] = 0.5 - 0.5 * np.cos(np.pi * np.arange(edge)[::-1] / edge)
            parts.append(peak * env * np.sin(2.0 * math.pi * f * i / sr_old))
            if idx + 1 < len(notes):
                parts.append(np.zeros(int(gap_s * sr_old)))
        return np.repeat(np.concatenate(parts)[:, None], 2, axis=1)

    def warm_seq(notes: list[tuple[float, float]], gap_s: float, peak: float) -> np.ndarray:
        parts = []
        for idx, (f, dur) in enumerate(notes):
            n = int((dur + 0.035) * sr_new)
            i = np.arange(n)
            tt = i / sr_new
            env = np.minimum(1.0, tt / 0.005) * np.exp(-tt / (dur * 0.72)) * np.minimum(1.0, (n - 1 - i) / (0.012 * sr_new))
            tone = (
                np.sin(2.0 * math.pi * f * tt)
                + 0.18 * np.exp(-tt / 0.025) * np.sin(4.0 * math.pi * f * tt)
                + 0.05 * np.exp(-tt / 0.015) * np.sin(6.0 * math.pi * f * tt)
            )
            parts.append(peak * 0.85 * env * tone)
            if idx + 1 < len(notes):
                parts.append(np.zeros(int(gap_s * sr_new)))
        return np.repeat(np.concatenate(parts)[:, None], 2, axis=1)

    for key, notes, gs, pk in [
        ("assist/blind_spot_chirp", [(1180.0, 0.045), (1480.0, 0.055)], 0.018, 0.42),
        ("assist/keeper_lock", [(520.0, 0.055), (680.0, 0.065)], 0.015, 0.30),
        ("assist/curve_servo", [(640.0, 0.060), (460.0, 0.070)], 0.015, 0.30),
        ("assist/lane_keep_dropout", [(580.0, 0.055), (420.0, 0.055), (310.0, 0.075)], 0.018, 0.34),
    ]:
        out.append(("06_ui_engine_runtime", key, raw_seq(notes, gs, pk), sr_old, warm_seq(notes, gs, pk), sr_new, False))

    # cab/window_motor (1.6s preview + 0.125s seat)
    run = int(1.6 * sr_new)
    stop = sr_new // 8
    rng1 = np.random.default_rng(10)
    wm_b = np.zeros(run + stop)
    for i in range(run):
        tt = i / sr_new
        fi, fo = min(1.0, tt / 0.05), min(1.0, (run - i) / (0.08 * sr_new))
        hz = 170.0 - 15.0 * tt / 1.6
        ph = 2.0 * math.pi * hz * tt
        wm_b[i] = ((math.sin(ph) + 0.5 * math.sin(2.0 * ph) + 0.25 * math.sin(3.0 * ph)) * (0.85 + 0.15 * math.sin(2.0 * math.pi * 9.0 * tt)) + 0.2 * rng1.uniform(-1, 1)) * fi * fo
    for i in range(stop):
        tt = i / sr_new
        wm_b[run + i] = (0.8 * math.sin(2.0 * math.pi * 90.0 * tt) + 0.4 * rng1.uniform(-1, 1)) * math.exp(-tt / 0.02)
    wm_b = wm_b / (math.sqrt(float(np.mean(wm_b ** 2))) + 1e-12) * (10.0 ** (-24.0 / 20.0))

    t_run = np.arange(run) / sr_new
    fi, fo = np.minimum(1.0, t_run / 0.06), np.minimum(1.0, (run - np.arange(run)) / (0.09 * sr_new))
    hz_m = 215.0 - 18.0 * (t_run / 1.6)
    ph_m = 2.0 * math.pi * np.cumsum(hz_m) / sr_new
    motor = (0.45 * np.sin(ph_m) + 0.22 * np.sin(2.0 * ph_m) + 0.14 * np.sin(4.5 * ph_m)) * (0.92 + 0.08 * np.sin(2.0 * math.pi * 7.5 * t_run))
    slide = bp(rng1.standard_normal((run, 1)), sr_new, 350.0, 1800.0, 2)[:, 0] * 0.48
    t_st = np.arange(stop) / sr_new
    seat = 0.75 * np.sin(2.0 * math.pi * 72.0 * t_st) * np.exp(-t_st / 0.022) + lp(rng1.standard_normal((stop, 1)), sr_new, 320.0, 2)[:, 0] * 0.55 * np.exp(-t_st / 0.018)
    wm_a = np.concatenate([(motor + slide) * fi * fo, seat])
    wm_a = wm_a / (math.sqrt(float(np.mean(wm_a ** 2))) + 1e-12) * (10.0 ** (-24.0 / 20.0))
    out.append(("06_ui_engine_runtime", "cab/window_motor", np.repeat(wm_b[:, None], 2, axis=1), sr_new, np.repeat(wm_a[:, None], 2, axis=1), sr_new, False))

    # cab/ac_clutch
    n_ac = sr_new // 12
    tt = np.arange(n_ac) / sr_new
    rng2 = np.random.default_rng(55)
    ac_b = rng2.uniform(-1, 1, n_ac) * np.exp(-tt / 0.008) + np.exp(-tt / 0.03) * 0.3 * np.sin(2.0 * math.pi * 2300.0 * tt)
    ac_b = ac_b / (math.sqrt(float(np.mean(ac_b ** 2))) + 1e-12) * (10.0 ** (-24.0 / 20.0))
    click = lp(hp20(rng2.standard_normal((n_ac, 1)), sr_new), sr_new, 2800.0, 2)[:, 0] * np.exp(-tt / 0.005)
    clack = 0.7 * np.sin(2.0 * math.pi * 360.0 * tt) * np.exp(-tt / 0.009) + 0.4 * np.sin(2.0 * math.pi * 820.0 * tt) * np.exp(-tt / 0.007) + 0.5 * np.sin(2.0 * math.pi * 135.0 * tt) * np.exp(-tt / 0.018)
    ac_a = (click * 0.6 + clack) * np.minimum(1.0, tt / 0.001)
    ac_a = ac_a / (math.sqrt(float(np.mean(ac_a ** 2))) + 1e-12) * (10.0 ** (-24.0 / 20.0))
    out.append(("06_ui_engine_runtime", "cab/ac_clutch", np.repeat(ac_b[:, None], 2, axis=1), sr_new, np.repeat(ac_a[:, None], 2, axis=1), sr_new, False))
    return out


# ---------------------------------------------------------------------------
# Stage audition folder
# ---------------------------------------------------------------------------

def write_audition_samples(items: list[tuple[str, str, np.ndarray, int, np.ndarray, int, bool]]) -> None:
    if AUDIT_DIR.exists():
        for p in sorted(AUDIT_DIR.rglob("*"), reverse=True):
            if p.is_file():
                p.unlink()
    AUDIT_DIR.mkdir(parents=True, exist_ok=True)
    sr_out = 44100
    by_cat: dict[str, list[np.ndarray]] = {}

    def prep(d: np.ndarray, sr: int, is_loop: bool) -> np.ndarray:
        x = resamp(to_stereo(d), sr, sr_out)
        if is_loop:
            if len(x) <= int(2.2 * sr_out):
                return np.vstack([x, x])[: int(2.2 * sr_out)]
            return np.vstack([x[-int(1.0 * sr_out):], x[: int(1.2 * sr_out)]])
        return x

    gap_ab = np.zeros((int(0.35 * sr_out), 2))
    gap_item = np.zeros((int(0.75 * sr_out), 2))

    for cat, name, bd, bsr, ad, asr, is_loop in items:
        cat_dir = AUDIT_DIR / cat
        cat_dir.mkdir(parents=True, exist_ok=True)
        stem = name.replace("/", "_").rsplit(".", 1)[0]
        b_wav = prep(bd, bsr, is_loop)
        a_wav = prep(ad, asr, is_loop)
        sf.write(cat_dir / f"{stem}_BEFORE.wav", np.clip(b_wav, -1.0, 1.0), sr_out, subtype="PCM_16")
        sf.write(cat_dir / f"{stem}_AFTER.wav", np.clip(a_wav, -1.0, 1.0), sr_out, subtype="PCM_16")
        by_cat.setdefault(cat, []).extend([b_wav, gap_ab, a_wav, gap_item])

    for cat, segs in by_cat.items():
        cat_dir = AUDIT_DIR / cat
        sf.write(cat_dir / f"AB_compare_{cat}.wav", np.clip(np.vstack(segs), -1.0, 1.0), sr_out, subtype="PCM_16")

    audition_py = AUDIT_DIR / "audition.py"
    audition_py.write_text(
        '''#!/usr/bin/env python3
"""Interactive Windows audition player for sound-test/audio-audit-samples."""
import sys
import winsound
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def main() -> None:
    cats = sorted(p for p in ROOT.iterdir() if p.is_dir())
    if len(sys.argv) > 1:
        query = sys.argv[1].lower()
        matches = sorted(p for p in ROOT.rglob("*.wav") if query in str(p.relative_to(ROOT)).lower())
        for wav in matches:
            print(f"Playing {wav.relative_to(ROOT)} ...")
            winsound.PlaySound(str(wav), winsound.SND_FILENAME)
        return

    print("Career 2.0 Audio Audit Samples (BEFORE -> 0.35s gap -> AFTER)")
    for idx, cat in enumerate(cats, 1):
        count = len(list(cat.glob("*_AFTER.wav")))
        print(f"  {idx}. {cat.name} ({count} pairs)")
    print("Run: python audition.py <filter>  (e.g. 'ab_compare', 'hazard', 'shift_manual')")
    choice = input("Play category number (or Enter to exit): ").strip()
    if not choice.isdigit():
        return
    sel = cats[int(choice) - 1]
    for wav in sorted(sel.glob("*_BEFORE.wav")):
        stem = wav.name.removesuffix("_BEFORE.wav")
        after = sel / f"{stem}_AFTER.wav"
        print(f"\\n{stem}: BEFORE")
        winsound.PlaySound(str(wav), winsound.SND_FILENAME)
        print(f"{stem}: AFTER")
        winsound.PlaySound(str(after), winsound.SND_FILENAME)


if __name__ == "__main__":
    main()
''',
        encoding="utf-8",
    )


# ---------------------------------------------------------------------------
# Verification & TSV export
# ---------------------------------------------------------------------------

def bus_for_name(name: str) -> str:
    if name.startswith("engine"):
        return "engine"
    if name.startswith("weather/"):
        return "weather"
    if name.startswith("ui/"):
        return "ui"
    if name == "events/police_siren.ogg":
        return "siren"
    return "sfx"


def verify_pack(pack_path: Path, baseline_path: Path, write_tsv: bool = False) -> bool:
    cur = read_pack(pack_path)
    base = read_pack(baseline_path)
    errors: list[str] = []

    if set(cur.keys()) != set(base.keys()):
        errors.append(f"Manifest mismatch: cur={len(cur)} vs base={len(base)}")

    for k in sorted(base):
        if k in UNTOUCHED_EXACT or any(k.startswith(p) for p in UNTOUCHED_ENGINE_PREFIXES):
            if cur.get(k) != base[k]:
                errors.append(f"Untouched asset modified: {k}")

    centered_checks = {
        "poi/rest_stop_night.ogg", "poi/facility_gate.ogg", "poi/dock_and_deliver.ogg",
        "ambient/insects.ogg", "ambient/menu_dispatch_office.ogg", "ambient/menu_night_lot.ogg",
        "ambient/menu_yard.ogg", "ambient/warehouse.ogg", "weather/wind.ogg",
        "weather/rain_light.ogg", "weather/snow_wind.ogg", "weather/rain_heavy.ogg",
        "weather/fog_horn.ogg", "events/hazard_warning.ogg", "events/inspection_warning.ogg",
        "events/hazard_clear.ogg", "events/ramp_light_green.ogg", "events/ramp_light_red.ogg",
        "events/state_crossing.ogg", "events/spike_strip.ogg", "vehicle/tire_screech.ogg",
        "vehicle/brake_squeal.ogg", "vehicle/low_air_buzzer.ogg", "vehicle/air_dryer_purge.ogg",
        "vehicle/brake_release.ogg", "vehicle/brake_set.ogg", "vehicle/horn.ogg",
        "vehicle/collision.ogg", "vehicle/lane_drift.ogg", "vehicle/lane_centered.ogg",
        "vehicle/truck_door.ogg", "engine/start.ogg", "engine/shutdown.ogg", "driver/yawn.ogg",
        "radio/imaging/radio_imaging_impact.ogg", "radio/imaging/radio_imaging_riser.ogg",
        "radio/imaging/radio_imaging_stinger.ogg", "radio/imaging/radio_imaging_whoosh_long.ogg",
        "radio/imaging/radio_imaging_whoosh_short.ogg", "radio/imaging/radio_imaging_shimmer.ogg",
    }

    shift_auto_moms: list[float] = []
    shift_man_moms: list[float] = []
    tsv_rows: list[str] = []

    base_horn_d, base_horn_sr = decode_bytes(base["vehicle/horn.ogg"], "ogg")

    for name in sorted(cur):
        if not name.endswith((".ogg", ".wav")):
            continue
        ext = name.rsplit(".", 1)[1]
        d, sr = decode_bytes(cur[name], ext)
        st = measure_stats(d, sr)
        bd, bsr = decode_bytes(base[name], ext)
        bst = measure_stats(bd, bsr)

        if st["tp"] > -1.0:
            errors.append(f"True peak > -1.0 dBTP: {name} ({st['tp']:+.2f})")
        if st["dc"] > 0.003:
            errors.append(f"DC offset > 0.003: {name} ({st['dc']:.5f})")
        if st["ch"] == 2 and name != "traffic/highway_bed.ogg" and st["corr"] < -0.2:
            errors.append(f"Phase inversion (corr < -0.2): {name} ({st['corr']:+.2f})")
        if name in centered_checks and st["ch"] == 2 and abs(st["lr_diff"]) > 0.5:
            errors.append(f"Stereo imbalance > 0.5 dB: {name} ({st['lr_diff']:+.2f})")
        if name.startswith("vehicle/shift_auto_"):
            shift_auto_moms.append(st["mom"])
        if name.startswith("vehicle/shift_manual_"):
            shift_man_moms.append(st["mom"])
        if name == "vehicle/horn.ogg":
            if sr != base_horn_sr or len(d) != len(base_horn_d):
                errors.append(f"Horn alignment changed: {sr}/{len(d)} vs {base_horn_sr}/{len(base_horn_d)}")

        if write_tsv and not name.startswith("engine_stereo/"):
            int_before = "nan" if bst["int_raw"] is None else f"{bst['int_raw']:.1f}"
            int_after = "nan" if st["int_raw"] is None else f"{st['int_raw']:.1f}"
            tsv_rows.append(
                f"{name}\t{bus_for_name(name)}\t{st['dur']:.2f}\t"
                f"{bst['mom']:.1f}\t{int_before}\t{bst['tp']:.1f}\t"
                f"{st['mom']:.1f}\t{int_after}\t{st['tp']:.1f}"
            )

    if shift_auto_moms:
        spread = max(shift_auto_moms) - min(shift_auto_moms)
        print(f"shift_auto spread: {spread:.2f} dB (min={min(shift_auto_moms):+.1f}, max={max(shift_auto_moms):+.1f})")
        if spread > 2.0:
            errors.append(f"shift_auto spread {spread:.2f} > 2.0 dB")
    if shift_man_moms:
        spread = max(shift_man_moms) - min(shift_man_moms)
        print(f"shift_manual spread: {spread:.2f} dB (min={min(shift_man_moms):+.1f}, max={max(shift_man_moms):+.1f})")
        if spread > 2.0:
            errors.append(f"shift_manual spread {spread:.2f} > 2.0 dB")

    if write_tsv:
        header = "file\tbus\tseconds\tmax_momentary_LUFS\tintegrated_LUFS\ttrue_peak_dBTP\tafter_max_momentary_LUFS\tafter_integrated_LUFS\tafter_true_peak_dBTP"
        AUDIO_TSV.write_text("\n".join([header, *tsv_rows]) + "\n", encoding="utf-8")
        print(f"Wrote {len(tsv_rows)} rows to {AUDIO_TSV}")

    if errors:
        print("VERIFICATION FAILED:")
        for e in errors:
            print(f"  - {e}")
        return False
    print("VERIFICATION PASSED: 0 peaks > -1.0 dBTP, 0 DC > 0.003, 0 phase inversions, all checks green.")
    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--verify", action="store_true", help="Verify assets/sounds.pak only")
    parser.add_argument("--write-tsv", action="store_true", help="Update docs/audio-levels/sounds.tsv")
    parser.add_argument("--sync-credits", action="store_true", help="Update CREDITS.md inside assets/sounds.pak")
    args = parser.parse_args()

    baseline_path = ensure_baseline_pack()
    if args.verify:
        ok = verify_pack(SOUNDS_PAK, baseline_path, write_tsv=args.write_tsv)
        return 0 if ok else 1

    if args.sync_credits:
        cur = read_pack(SOUNDS_PAK)
        if CREDITS_MD.is_file() and "CREDITS.md" in cur:
            cur["CREDITS.md"] = CREDITS_MD.read_bytes()
            write_pack(SOUNDS_PAK, cur)
            print("Synced CREDITS.md inside assets/sounds.pak")
        return 0

    baseline = read_pack(baseline_path)
    out_entries, audit_items = process_all(baseline)
    runtime_items = render_runtime_comparisons()
    write_pack(SOUNDS_PAK, out_entries)
    write_audition_samples(audit_items + runtime_items)
    print(f"Processed {len(audit_items)} packed files + {len(runtime_items)} runtime cues -> {AUDIT_DIR}")
    ok = verify_pack(SOUNDS_PAK, baseline_path, write_tsv=args.write_tsv)
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
