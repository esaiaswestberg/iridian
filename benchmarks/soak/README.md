# Soak test

A show that runs for hours while [`scripts/soak.js`](../../scripts/soak.js) does what a gig does to it, to find leaks, late frames and drift. Everything stays on the computer: sACN goes to 127.0.0.1, and OSC comes from 127.0.0.1.

- **The show** ([src/main.ts](src/main.ts)): 728 fixtures on 16 universes of sACN, with effects, a cue stack and a surface of faders and buttons. Its hue comes from [src/reloaded.ts](src/reloaded.ts).
- **The driver** (`scripts/soak.js`):
  - every 0.5–8 s, it does one of these over OSC: moves Master or Speed, holds Flash for 50 ms – 1 s, presses Go, or turns Strobe on or off;
  - every 1–10 minutes, it writes a new hue to `src/reloaded.ts`, so that the code is loaded again;
  - every minute, it writes down the memory of the app (the engine), its window and the type checker.
- **The receiver** (`cargo run --release -p iridian-io-dmx --example sacn_receiver -- <seconds> 600`) counts every packet, and the time between frames, every 10 minutes.

## Running it

1. Stop the [own runners](../../docs/runners.md) on that Mac, or make sure nothing is pushed, and close other apps.
2. Open this folder in the app.
3. Start the receiver, then `node scripts/soak.js benchmarks/soak <hours> <output folder> <pid of the window's WebContent process>`.
4. Keep the Mac awake for that long, such as with `caffeinate -i -s -t <seconds>`, on AC power, with the lid open.

## Results: 8 hours, 9–10 December 2026

Iridian 1.0.0, the notarised build, on a MacBook Air (Apple silicon) with macOS 27.0, on AC power. The window was in front, with the 3D stage open, and the Mac was not used. The own runners were on, but ran no jobs. The raw numbers are in [results/2026-12-09](results/2026-12-09).

The driver made 6,581 inputs (1,310 presses of Go, 1,293 of Flash, 1,351 moves of Speed, 1,319 of Master, and 1,308 changes of Strobe), in 9,184 OSC messages, and reloaded the code 87 times.

### Output: no lost packets, no late frames, no drift

| | |
| --- | --- |
| Packets | 20,275,201 received, which is all of them: 16 universes × 44 Hz × 8 h. none lost, and no stream ended |
| Time between frames | median 22.72–22.73 ms in every 10 minutes, the same at the end as at the start. 44 Hz is 22.727 ms |
| 99th percentile | 23.40–23.64 ms |
| Longest | 27.02 ms once, otherwise at most 24.96 ms |
| Within a frame | the 16 universes went out within 0.55 ms of each other at most |

The longest gaps stayed under 28 ms through the reloads and inputs, so a frame was never late by even one frame. An earlier, shorter run, while the Mac was in use, had gaps of 37 ms. On a quiet Mac there were none; switching Spaces was not tested.

### Memory: the engine is steady; the window grows with each reload

| | start | per-hour median | end | growth |
| --- | --- | --- | --- | --- |
| Engine (`iridian-app`) | 98 MB | 109, 108, 98, 98, 98, 98, 98, 97 | 94 MB | none |
| Type checker | 19 MB | 20 in every hour | 20 MB | none |
| Window (WebContent) | 449 MB | 478, 502, 534, 544, 576, 594, 632, 646 | 651 MB | 202 MB |

The engine rose to 120–150 MB now and then in the first two hours and settled at about 98 MB.

The window grew by about 2.1 MB with each reload: the 87 minutes with a reload added 181 MB, and the other 391 minutes 21 MB. During a show the code is not reloaded, so it would stay put, but writing a show for an evening would add some hundreds of MB. That is [#325](https://github.com/esaiaswestberg/iridian/issues/325).

### Not covered

- USB interfaces and real network nodes: sACN went to 127.0.0.1 only.
- Other Macs, such as Intel or M1, and running on battery.
- Audio input, MIDI and timecode.
