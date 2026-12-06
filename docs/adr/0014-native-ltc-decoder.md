# ADR-0014: LTC decoding: a native Rust decoder

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Iridian follows linear timecode (LTC) from an audio input. The choice is between binding to libltc, the established C library, and writing a decoder in Rust.

## Options considered

1. **libltc:** proven, and licensed LGPL-3.0, which is compatible with ours. Adds a C dependency to build and link.
2. **A native Rust decoder:** about 100 lines, with no dependencies, but ours to maintain.
3. **An existing Rust crate:** those found were little used, or had gone years without an update. Not evaluated further.

## Findings from the M0 spike

Both were tested for [#6](https://github.com/esaiaswestberg/iridian/issues/6) on 60 s of generated LTC. The prototype is in [`spikes/ltc`](../../spikes/ltc/). libltc decoding the generated signal perfectly also confirms that the generator is correct.

| Share of frames decoded correctly | Native | libltc |
|---|---|---|
| 24, 25, 29.97 drop-frame and 30 fps, at 44.1 and 48 kHz | 100% | 100% |
| Played at 0.5 to 2 times speed | 99.97–100% | 99.97–100% |
| Noise, 12 dB signal-to-noise | 100% | 98.5% |
| Noise, 10 dB | 100% | 53% |
| Noise, 8 dB | 99.3% | 0.4% |
| 40 dB quieter than normal | 100% | 0% |
| DC offset and mains hum | 100% | 0% |
| 50 ms dropout every 2 s | 94.2% | 96.1% |
| 500 ms dropout every 2 s | 72.9% | 72.9% |

- **Wrong timecodes:** at 10 dB, libltc reported 485 wrong frames and the native decoder none. At 6 dB the native decoder reported 8. Requiring each frame to follow from the last rejected all 8.
- **Latency:** both report a frame 3–4 ms after it ends on average, with a 256-sample buffer. The delay is the wait for the buffer to fill. The audio hardware adds its own, which was not measured.
- **After a dropout,** the native decoder is back within about 80 ms, or two frames. libltc recovers faster from short ones.
- **CPU:** both run thousands of times faster than real time.

libltc would do better on quiet signals if the level were normalised first, since it works on 8-bit samples internally.

## Decision

Write a **native Rust decoder**, based on the prototype.

## Consequences

- No C dependency.
- A frame counts only if it follows from the one before. The transport has to run on by itself through dropouts.
- Playing in reverse is not supported. libltc does support it, so it remains a fallback.
- **Not yet tested on a live input.** The spike used generated audio only, so CoreAudio capture through cpal and real timecode sources still need checking when the feature is built.
