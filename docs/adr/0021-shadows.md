# ADR-0021: Every beam casts shadows, from one picture of all of them

- **Status:** Accepted. Builds on [ADR-0012](0012-webgl2-visualizer.md)
- **Date:** 2026-12-08

## Context

Light went through things: a light behind a screen lit the audience. Shadows usually need a picture of the scene for each light. That would be 500 pictures for each frame, as heads move, each with a few draw calls.

## Options considered

1. **The shadows of three.js.** It draws the scene once for each light, and its materials work for a handful of lights. Our beams do not use its lights at all.
2. **Only for the brightest lights.** Which ones these are changes all the time, so shadows would come and go.
3. **A grid of what is where**, which each beam's shader looks through. The cost does not depend on the scene, but thin things like screens and trusses get lost.
4. **Tiles in one picture, drawn at once.** The CPU finds out what each beam could hit, with a tree of spheres. Then all pairs of a beam and a thing are drawn with instancing. The vertex shader puts each in the beam's tile and cuts it off there.

## Decision

Option 4, for every beam ([`shadows.ts`](../../app/src/stage/shadows.ts)). It takes one draw call for everything that is made of boxes, and one for models.

- What cannot be told apart in a tile is simplified: cans are boxes, heads do not turn, and trusses have no braces. The core reduces models to 20,000 triangles by merging corners that are close to each other.
- Models that are translucent, or have cutouts, cast none.
- What is less than half a metre from a light does not block it. Lights often are in the truss that they hang from, and nobody models that exactly.

## Consequences

- Measured on an M5 at 2880 × 1660, with 500 moving beams over a stage with trusses: a frame takes about 6 ms, of which shadows are 0.5 to 1 ms. If all beams fall on a model of 125,000 triangles, it is 7.5 ms, and shadows are 3.5 ms. It stays at 60 fps with 1,500 beams. An M1 was still **not tested** ([#267](https://github.com/esaiaswestberg/iridian/issues/267)).
- It needs `WEBGL_clip_cull_distance`, which WebKit and Chromium have. Without it, there are no shadows.
- Tiles are 128 pixels for up to 256 beams, 64 for up to 1024, and 32 for up to 4096. With many beams, shadows of wide ones are coarse.
- The view has a setting to turn them off. The plan has none, as things are translucent there.
