"""Makes the song of examples/timecoded-show: 32 bars at 120 BPM, and its analysis.

python3 scripts/example-song.py song.wav examples/timecoded-show/assets/song.analysis.json
afconvert -f flac -d flac song.wav examples/timecoded-show/assets/song.flac
pnpm prettier --write examples/timecoded-show/assets/song.analysis.json
"""

import json
import struct
import sys
import wave
from math import exp, pi, sin

RATE = 16000
BEAT = RATE // 2
CHORDS = [(110.0, 130.8, 164.8), (87.3, 110.0, 130.8), (130.8, 164.8, 196.0), (98.0, 123.5, 146.8)]

samples = []
for i in range(32 * 4 * BEAT):
    beat, t = i // BEAT, i / RATE
    part = beat // 32  # Intro, verse, chorus and outro.
    since = (i % BEAT) / RATE
    chord = CHORDS[beat // 4 % 4]
    pad = sum(sin(2 * pi * note * t) for note in chord) * (0.06 if part in (0, 3) else 0.09)
    kick = 0.5 * exp(-since * 12) * sin(2 * pi * 50 * since + 4 * (1 - exp(-since * 30)))
    note = chord[i // (BEAT // 2) % 3] * 4
    since = (i % (BEAT // 2)) / RATE
    lead = 0.12 * exp(-since * 8) * min(since * 200, 1) * sin(2 * pi * note * t)
    sound = pad + (kick if part in (1, 2) else 0) + (lead if part == 2 else 0)
    # Fades in and out.
    samples.append(sound * min(t / 4, 1, (64 - t) / 8))

with wave.open(sys.argv[1], "wb") as file:
    file.setnchannels(1)
    file.setsampwidth(2)
    file.setframerate(RATE)
    file.writeframes(b"".join(struct.pack("<h", int(x * 32000)) for x in samples))

# What is known of it: its bars, its four parts, how loud it is and its kicks.
LEVELS = 10  # A second.
ALPHABET = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz-_"
window = RATE // LEVELS
loudness = [
    (sum(x * x for x in samples[i : i + window]) / window) ** 0.5
    for i in range(0, len(samples), window)
]
loudest = max(loudness)
analysis = {
    "$schema": "../../../packages/sdk/analysis.schema.json",
    "version": 1,
    "provider": {"name": "scripts/example-song.py"},
    "duration": len(samples) / RATE,
    "tempo": [{"at": 0, "bpm": 120, "bar": 1}],
    "sections": [
        {"bar": 1, "kind": "intro"},
        {"bar": 9, "kind": "verse"},
        {"bar": 17, "kind": "chorus"},
        {"bar": 25, "kind": "outro"},
    ],
    "levels": {
        "rate": LEVELS,
        "curves": {"mix": "".join(ALPHABET[round(x / loudest * 63)] for x in loudness)},
    },
    "hits": {"kick": [beat * BEAT / RATE for beat in range(32, 96)]},
}
with open(sys.argv[2], "w") as file:
    json.dump(analysis, file, indent=2)
    file.write("\n")
