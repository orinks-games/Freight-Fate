#!/usr/bin/env python3
"""The rear axle's whine: the drive pinion meshing with the ring gear.

Made from sine tones and shaped noise, so there is no recording and no
license to carry. Every tone runs a whole number of cycles and the noise band
is built in the frequency domain, so the loop is exactly periodic and loops
with no click.

Voiced to the whine measured in the Mack 427 coast recording
(Splice SemiTruck_S08IN.859, 1:35 to 1:40, time-warped to one steady RPM):
a fundamental at 16.38 crank orders, its harmonics at 0, -6.5, -23.3 and
-28.8 dB relative to it. The loop's fundamental is 400 Hz; the game plays it
at rate = mesh frequency / 400, where the mesh frequency is the driveshaft's
turns per second times the pinion's 12 teeth (ff_core::sim::driveline_whine).

Two sidebands one driveshaft turn either side of the fundamental (400/12 Hz)
give the slight once-a-turn waver of a real mesh; they scale with the rate
like everything else, so the waver follows the driveshaft too. A narrow noise
band under each harmonic keeps it from reading as a pure test tone.

Usage: synth_driveline_whine.py OUT.wav    (16-bit mono, 44.1 kHz, 3 s)
Needs numpy only. Encode with: ffmpeg -i x.wav -c:a libvorbis -q:a 5 x.ogg
"""
import sys
import wave

import numpy as np

SR = 44100
SECONDS = 3
N = SR * SECONDS
F0 = 400.0
HARMONICS_DB = [0.0, -6.5, -23.3, -28.8]
SIDEBAND_DB = -18.0  # each sideband against its harmonic
NOISE_DB = -16.0  # the noise band's energy against its harmonic
NOISE_HALF_WIDTH_HZ = 6.0
RMS_DBFS = -20.0


def main(out):
    rng = np.random.default_rng(20261130)
    t = np.arange(N) / SR
    y = np.zeros(N)
    shaft = F0 / 12.0
    for k, db in enumerate(HARMONICS_DB, start=1):
        a = 10 ** (db / 20)
        f = k * F0
        y += a * np.sin(2 * np.pi * f * t + rng.uniform(0, 2 * np.pi))
        s = a * 10 ** (SIDEBAND_DB / 20)
        for side in (f - shaft, f + shaft):
            y += s * np.sin(2 * np.pi * side * t + rng.uniform(0, 2 * np.pi))
        # Noise band around the harmonic, in whole bins of 1/SECONDS Hz.
        spec = np.zeros(N // 2 + 1, complex)
        freqs = np.fft.rfftfreq(N, 1 / SR)
        band = np.abs(freqs - f) <= NOISE_HALF_WIDTH_HZ
        spec[band] = np.exp(1j * rng.uniform(0, 2 * np.pi, band.sum())) * np.hanning(
            band.sum() + 2
        )[1:-1]
        noise = np.fft.irfft(spec, N)
        noise *= a * 10 ** (NOISE_DB / 20) / np.sqrt(np.mean(noise**2)) / np.sqrt(2)
        y += noise
    y *= 10 ** (RMS_DBFS / 20) / np.sqrt(np.mean(y**2))
    pcm = np.round(np.clip(y, -1, 1) * 32767).astype("<i2")
    with wave.open(out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


if __name__ == "__main__":
    main(sys.argv[1])
