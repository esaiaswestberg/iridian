# ADR-0012: Visualizer: three.js on WebGL2

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

The visualizer must draw 500 moving heads with volumetric beams at 60 fps inside the Tauri WebView (WKWebView on macOS). It was not known whether WKWebView could do that, whether WebGPU was usable there, or whether Tauri could deliver visual data every frame.

## Findings from the M0 spike

Measured for [#7](https://github.com/esaiaswestberg/iridian/issues/7) on an M5 MacBook Air running macOS 27, on battery, at 2880×1704 pixels on a 60 Hz display. The prototype is in [`spikes/webview`](../../spikes/webview/). Each fixture has a body, a soft-edged additive beam and a pool of light on the floor, all instanced. Pan and tilt are applied in the vertex shader from data streamed by Rust at 60 Hz.

Frames per second, where 60 is the display's limit:

| Scene | WebGLRenderer (WebGL2) | WebGPURenderer on WebGL2 | WebGPURenderer on WebGPU |
|---|---|---|---|
| **500 fixtures** | **60** | **60** | **60** |
| 500, camera among the beams | 60 | 60 | 60 |
| 500, animated procedural haze | 56 | 31 | 32 |
| 1,000 fixtures | 60 | 60 | 60 |
| 2,000 fixtures | 44 | 47 | 57 |
| 2,000 at half resolution | 60 | 60 | 60 |

- **The CPU is nearly idle**, at under 1 ms per frame. The limit is how many pixels the GPU fills, so halving the resolution brings 2,000 fixtures back to 60 fps.
- **WebGPU works** in WKWebView, and only pulls ahead with far more fixtures than we target.
- **Haze is expensive** when computed per pixel. The haze columns are not comparable with each other, because the renderers use different noise functions.
- **Tauri's binary channels keep up.** Messages from 16 KB to 1 MB arrived at 60 Hz with a median latency of about 1 ms. 500 fixtures need 16 KB.

## Options considered

1. **WebGLRenderer (WebGL2):** mature, works on every macOS version we might support, and meets the target twice over.
2. **WebGPURenderer (WebGPU, falling back to WebGL2):** scales further, but is newer, needs a recent macOS for WebGPU itself, and requires shaders in three.js's own TSL.

## Decision

Use three.js's **WebGLRenderer on WebGL2**. Deliver visual frames as packed floats over a binary Tauri channel.

## Consequences

- Beams, bodies and floor pools are instanced, with movement done in the vertex shader.
- The view lowers its resolution when it cannot hold 60 fps.
- Haze uses a precomputed noise texture rather than per-pixel noise.
- The target machine is an M1, which has a much slower GPU and was **not tested**. Gobos, shadows and imported models were not tested either.
- Moving to WebGPU later means rewriting the shaders.
