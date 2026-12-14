"""Build looping cab weather effects for pack-sounds.

Usage: python sound-test/synth_cab_weather.py <overlay directory>
Requires NumPy, SciPy, SoundFile and FFmpeg with libvorbis. The light rain
uses rain_glass_medium.ogg and rain_glass_heavy.ogg from assets/sounds/cab.
Use --cab-dir if you extracted those files elsewhere from the sound pack.
Pass --mack with the unmodified licensed turbo loop to mix a compressor
track alongside the weather effects.
Use the original loop from the 8e0f7d858 pack, not a previously mixed output.
Keep the licensed input and the loose mix outside the source tree.
"""
import argparse
import subprocess
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy import ndimage, signal


RATE = 44100


def level(audio, db):
    return audio * (10 ** (db / 20) / np.sqrt(np.mean(audio**2)))


def filtered(audio, low, high, rate=RATE):
    # Pre-roll from the tail so the filter state carries through the seam.
    sos = signal.butter(2, (low, high), btype="bandpass", fs=rate, output="sos")
    return signal.sosfilt(sos, np.concatenate((audio[-4096:], audio)), axis=0)[4096:]


def air(rng, n, low, high, width):
    mono = filtered(rng.standard_normal((n, 1)), low, high)
    sides = filtered(rng.standard_normal((n, 2)), low, high)
    return level(mono + width * sides, 0)


def drift(rng, n, cycles):
    # Integer cycles close the loop even for the slowest change in wind.
    x = np.arange(n) * (2 * np.pi / n)
    return sum(np.sin(x * f + rng.uniform(0, 2 * np.pi)) for f in cycles) / len(cycles)


def scatter(rng, n, density, low, high, tail, tone):
    # A different resonance, onset, decay and stereo position at each hit.
    # Wrap the decay around the loop instead of cutting it off.
    m = int(RATE * tail * 6)
    out = np.zeros((n + m + 32, 2))
    t = np.arange(m) / RATE
    for i in rng.integers(0, n, int(density * n / RATE)):
        size = rng.uniform(0.25, 1.0)
        f = rng.uniform(low, high) * (1.25 - 0.38 * size)
        decay = tail * size
        window = (1 - np.exp(-t / (0.0008 * size))) * np.exp(-t / decay)
        splash = rng.standard_normal(m) * np.exp(-t / (1.8 * decay))
        drop = (splash + tone * np.sin(2 * np.pi * t * f)) * window * size
        pan = rng.uniform(-0.78, 0.78)
        for ch, side in enumerate((-1, 1)):
            start = i + round(11 * (1 - side * pan))
            out[start:start + m, ch] += drop * np.sqrt(1 + side * pan)
    out[:len(out) - n] += out[n:]
    return level(filtered(out[:n], low * 0.55, high * 1.4), 0)


def light_rain(rng, cab_dir, *, glass=False):
    # Use separate CC0 car-interior recordings for the roof and windshield.
    # The source clips are also in the game as the louder rain layers.
    clip = cab_dir / ("rain_glass_heavy.ogg" if glass else "rain_glass_medium.ogg")
    source, rate = sf.read(clip, always_2d=True)
    max_excerpt = RATE * 4 // 3
    if rate != RATE or source.shape[1] != 2 or len(source) < max_excerpt:
        raise ValueError(f"Expected {RATE} Hz stereo rain of at least {max_excerpt} frames in {clip}")

    # Keep the body of each drop. A sharp gate on the high frequencies made
    # the individual taps sound like clicks, especially without engine noise.
    source = filtered(source, 510 if glass else 350, 3650 if glass else 2870)
    source = filtered(source, 270 if glass else 225, 4300 if glass else 3300)
    power = np.mean(source**2, axis=1)
    if not np.isfinite(power).all() or not np.any(power):
        raise ValueError(f"Expected audible, finite rain samples in {clip}")
    near = ndimage.uniform_filter1d(power, size=950)
    background = np.maximum(ndimage.uniform_filter1d(power, size=10900), 1e-10)
    presence = np.clip((near / background) ** 0.46, 0.40, 1.23)
    source *= ndimage.uniform_filter1d(presence, size=480)[:, None]
    source /= np.sqrt(np.maximum(np.mean(power), near))[:, None] ** 0.32

    # Keep small clusters of real drops intact. Crossfade overlapping excerpts
    # around the loop boundary too, so the 4.5-second recording never restarts.
    n = RATE * (19 if glass else 29)
    stretch = (0.93, 1.13) if glass else (0.99, 1.19)
    result = np.zeros((n, 2))
    i = 0
    while i < n:
        length = rng.integers(RATE // 2, max_excerpt)
        start = rng.integers(0, len(source) - length)
        part = source[start:start + length] * signal.windows.tukey(length, 0.42)[:, None]
        duration = round(length * rng.uniform(*stretch))
        layer = signal.resample(part, duration, axis=0)
        pan = rng.uniform(-0.30, 0.30)
        indices = (i + np.arange(duration)) % n
        result[indices] += layer * rng.uniform(0.71, 1.0) * np.sqrt([1 - pan, 1 + pan])
        i += round(0.82 * duration)
    return level(result, -30.9 if glass else -35.8)


def heavy_rain(rng):
    n = RATE * 23
    shower = drift(rng, n, (2, 3, 7, 11))[:, None]
    # Soft roof impacts sit behind the closer windscreen layer. Keep the
    # wash diffuse so the two sides do not suggest another passing car.
    roof = scatter(rng, n, 205, 325, 1310, 0.010, 0.52)
    spray = scatter(rng, n, 400, 1070, 4020, 0.005, 0.08)
    wash = air(rng, n, 310, 2550, 1.1) + 0.25 * air(rng, n, 1820, 5450, 1.7)
    bed = 0.62 * roof + 0.40 * spray + 1.2 * wash
    bed *= 1.0 + 0.34 * shower
    return level(np.tanh(bed * 0.27), -24.5)


def wind(rng):
    n = RATE * 37
    gust = drift(rng, n, (2, 3, 5, 9))[:, None]
    edge = drift(rng, n, (4, 7, 13, 17))[:, None]
    left = 0.56 + 0.38 * gust + 0.20 * edge
    sweep = np.column_stack([left[:, 0], np.roll(left[:, 0], int(0.48 * RATE))])
    door = air(rng, n, 85, 355, 0.34) * (0.78 + 0.42 * gust)
    seal = air(rng, n, 350, 1020, 0.8) + 0.19 * air(rng, n, 900, 2900, 1.0)
    return level(door + seal * sweep, -25.5)


def powder(rng):
    n = RATE * 31
    gust = drift(rng, n, (2, 5, 8))[:, None]
    eddy = drift(rng, n, (7, 11, 17, 31))[:, None]
    wind = air(rng, n, 105, 550, 0.58) * (0.88 + 0.56 * gust)
    sweep = air(rng, n, 680, 2350, 1.7) * (0.49 + 0.29 * gust + 0.17 * eddy)
    dust = scatter(rng, n, 295, 1500, 5160, 0.004, 0.0)
    # Fine, dry grains ride gusts on one side before reaching the other.
    movement = np.column_stack([gust[:, 0], np.roll(gust[:, 0], int(RATE * 0.34))])
    return level(wind + sweep + dust * (0.17 + 0.12 * movement), -31.5)


def compressor(path):
    source, rate = sf.read(path, always_2d=True)
    n = len(source)
    angle = np.arange(n) * (2 * np.pi / n)
    # The game modulates playback speed with boost. Keep the quiet vane
    # tone phase-continuous and let the recorded air carry the texture.
    phase = round(1215 * n / rate) * angle + 0.74 * np.sin(4 * angle) + 0.24 * np.sin(17 * angle)
    tone = np.sin(phase) + 0.13 * np.sin(2 * phase + 0.27)
    mix = 0.87 * source + level(tone, -23.0)[:, None]
    return np.clip(mix, -0.93, 0.93), rate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("overlay", type=Path)
    parser.add_argument("--mack", type=Path)
    parser.add_argument(
        "--cab-dir", type=Path,
        default=Path(__file__).resolve().parents[1] / "assets" / "sounds" / "cab",
    )
    args = parser.parse_args()
    for name, effect in (
        ("weather/rain_light", light_rain(np.random.default_rng(540), args.cab_dir)),
        ("weather/rain_heavy", heavy_rain(np.random.default_rng(541))),
        ("cab/rain_glass_light", light_rain(np.random.default_rng(542), args.cab_dir, glass=True)),
        ("weather/wind", wind(np.random.default_rng(544))),
        ("weather/snow_wind", powder(np.random.default_rng(543))),
    ):
        path = args.overlay / (name + ".ogg")
        path.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE),
             "-ac", "2", "-i", "pipe:0", "-c:a", "libvorbis", "-q:a", "4.5", str(path)],
            input=effect.astype("<f4").tobytes(), check=True,
        )
    if args.mack:
        audio, rate = compressor(args.mack)
        path = args.overlay / "vehicle/turbo_spool.wav"
        path.parent.mkdir(parents=True, exist_ok=True)
        sf.write(path, audio, rate, subtype="PCM_16")


if __name__ == "__main__":
    main()
