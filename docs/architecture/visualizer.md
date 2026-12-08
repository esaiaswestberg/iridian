# Visualizer

## Technology

The visualizer runs in the web UI using **three.js** on WebGL2 ([ADR-0012](../adr/0012-webgl2-visualizer.md)). In the M0 spike it drew 1,000 fixtures with beams at 60 fps on an M5.

## Data path

- When the code loads, the UI is sent a **scene description**: fixtures (id, definition shape or model, position, rotation, cells, [pan/tilt axes](../adr/0020-pan-and-tilt.md)), stage geometry, and venue models. It is made from the show that the engine runs, so in Show Lock it does not change until Apply.
- Every frame (throttled to the display refresh rate) the UI receives a compact **visual frame**. It is derived from the *merged attribute values*, not from raw DMX, so the visualizer doesn't have to reverse-map channels:
  `[fixtureIndex] → { intensity, rgb, pan, tilt, zoom, gobo, prism, strobePhase }` as a packed `Float32Array` over a binary Tauri channel.
- Beams for fixtures that are not mapped (raw-channel-only) are shown using the raw intensity heuristic or not at all.

## Rendering

- **Fixture bodies:** generic parametric meshes per `shape` (yoke + head for moving heads, can for pars, bar with cells, box for hazers), or GDTF or package glTF models. Moving heads use the definition's pan/tilt axis geometry.
- **Beams:** cone geometry with additive blending and a soft-edged volumetric shader. Haze density (from hazers' `fog` attribute plus a global setting) scales beam visibility. Gobos are approximated by a projected texture on the beam's cross-section and on surfaces it hits.
- **Surfaces:** stage floor, decks and walls receive light-cone projections (cheap spot-light approximations, capped at N shadowless lights).
- **Performance:** instanced meshes per fixture type, a level-of-detail switch for beams, and lower resolution when the GPU cannot keep up. Target 60 fps with 500 fixtures on an M1.

## Views

- 3D perspective with orbit controls, saved cameras, and front/side/top presets.
- 2D plan (orthographic top-down, symbols, labels, addresses).
- Selection by click and box, synced with the programmer.
