# Visualizer

## Technology

The visualizer runs in the web UI using **three.js** on WebGL2 ([ADR-0012](../adr/0012-webgl2-visualizer.md)). In the M0 spike it drew 1,000 fixtures with beams at 60 fps on an M5.

## Data path

- When the code loads, the UI is sent a **scene description**: fixtures (id, definition shape or model, position, rotation, cells, [pan/tilt axes](../adr/0020-pan-and-tilt.md)), stage geometry, and venue models. It is made from the show that the engine runs, so in Show Lock it does not change until Apply.
- Whenever the lights change, at most about 60 times a second, the UI receives a compact **visual frame**. It is derived from the *merged attribute values*. DMX is only read back where it is something else, see below:
  `[light] → { intensity, rgb, pan, tilt, beam angle, gobo, prism, prism rotation, strobe }` as a packed `Float32Array` over a binary Tauri channel. A light is a fixture, or one of its cells. The layout is in [`frame.ts`](../../app/src/stage/frame.ts).
- The values are what the fixture makes of them: a colour wheel shows the slot that it turns to, and a head does not turn further than it can. Attributes that nothing sets are as the definition says. The grand master counts.
- If raw channels of a fixture have been written to, what they affect is read back from its channels: for example, its colour if one of them is for red. The engine publishes raw values together with the attributes of the same frame. In a blackout all channels are 0, so heads turn to one end.
- Frames are made on a thread of their own, from what the engine has published, so the engine never waits. Only two are sent ahead of what the view has drawn. If it is slow or hidden, it gets no more until it has caught up, and then the latest.

## Rendering

- **Fixture bodies:** generic parametric meshes per `shape` (yoke + head for moving heads, can for pars, bar with cells, box for hazers), as large as the definition says. Lenses glow in the colour of their light. All of it is made of boxes and cans ([`bodies.ts`](../../app/src/stage/bodies.ts)), and each of these is drawn at once with instancing. Fixtures whose definition has a glTF model look like that ([ADR-0022](../adr/0022-fixture-models.md)), once it has been loaded. Each part of it that turns is drawn at once for all fixtures that have it ([`fixtureModels.ts`](../../app/src/stage/fixtureModels.ts)).
- **Beams:** a cone for each light that is on, drawn with instancing and additive blending. For each pixel, the shader finds out which part of the line of sight is in the cone and in front of what is behind it, and adds up the light in a few places of it. So beams have soft edges, stop at things, and can be looked at from within. Haze density (from hazers' `fog` attribute plus a global setting) scales them. Strobes flash in the UI, as frames only say how fast.
- **Gobos and prisms:** a gobo is one of a few patterns, chosen by its name ([`gobos.ts`](../../app/src/stage/gobos.ts)). It shapes the beam and the light on things. A prism splits a beam into several.
- **Surfaces:** the shader of a beam also adds its light to what is behind it, as long as that is in the cone and faces the light. So everything receives light, from any number of lights. Where there are images on models, that light takes on their colour. The picture of everything else has that, with its brightness in the alpha channel.
- **Shadows:** before that, all beams that could have something in their way get a tile in one picture, which says how deep their light gets. The shader of a beam looks there, both for the haze and for surfaces. See [ADR-0021](../adr/0021-shadows.md).
- **Performance:** instanced meshes, and beams on a picture of half the resolution, as they are soft. Beams that are small on the screen get a simpler shape and shader. Nothing is drawn while nothing changes or the panel cannot be seen. If the GPU cannot keep up, the resolution is lowered. Target 60 fps with 500 fixtures on an M1.

## Models

The models of venues and fixtures are loaded in the same way. glTF, GLB and OBJ files are read by the core ([`iridian-import`](../../crates/iridian-import/src/model.rs)) rather than by three.js: so the file system stays out of the web UI, mistakes are explained in the log, and there are limits to how large they can be. They are turned into triangles with a colour, and possibly an image. Images are decoded and scaled down by the core, too, and sent to the UI as pixels.

glTF that is compressed is [turned into glTF that is not](../../crates/iridian-import/src/model/compression.rs) first, so that the same checks and limits hold for it. Draco is read by `draco-core`, which is written in Rust without `unsafe` and has limits of its own for what it decodes. Meshopt is simple enough to be read by [our own code](../../crates/iridian-import/src/model/meshopt.rs).

- They are read on a thread of their own with a low priority, which neither the engine nor the code waits for. Until then, and if one cannot be read, the rest of the scene shows.
- A model is kept until its file changes. The UI asks for it, as binary, only when its number is one that it has not seen, so loading the code again costs nothing.
- In Show Lock, changed files are not read until Apply.
- The view applies the position, rotation and scale, and turns models whose Z axis is up.

## Views

- 3D perspective with orbit controls, saved cameras, and front/side/top presets.
- 2D plan: the same scene and beams, with an orthographic camera above it. Symbols, labels and addresses are drawn over it with a 2D canvas ([`plan.ts`](../../app/src/stage/plan.ts)).
- Selection by click and rectangle. It is kept in the UI, for the view, the programmer and the fixtures panel alike, by the names of fixtures and cells. So it outlives loading the code again.
