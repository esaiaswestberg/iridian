# ADR-0022: Models of fixtures are glTF whose parts have names

- **Status:** Accepted. Builds on [ADR-0020](0020-pan-and-tilt.md)
- **Date:** 2026-12-08

## Context

Fixtures can have a 3D model, from GDTF or a fixture package. The visualizer has to know which of its parts turn with the pan and the tilt, where they turn around, and where light comes out. GDTF has that in a tree of geometries, and can have models in 3DS, with millions of triangles, and an origin where the fixture is clamped. There can be hundreds of fixtures in view.

## Options considered

1. **Read GDTF files in the visualizer.** Nothing is lost, but fixtures from packages would need something else, a show would need the GDTF file, and it would have to be unpacked and simplified each time.
2. **Describe the parts in the definition**, in TypeScript. Definitions would get long, and nobody would want to edit that.
3. **One glTF file, with names for its parts.** The importer does all the work once. Anyone can make such a file in Blender.

## Decision

A fixture's model is a glTF file in metres, with Y up, as the fixture hangs and points down. Its origin is the fixture's position, where its axes cross. Nodes can have these names, at any depth:

| Name | What is in it |
|---|---|
| `base` | What does not turn, as does all that is in none of these |
| `yoke` | What turns with the pan |
| `head` | What turns with the pan and the tilt |
| `lens` | Nothing. It is where light comes out, and turns with what it is in. Its scale is how wide the lens is |

The GDTF importer moves everything so that the origin is where the axes cross, and leaves out images. If the axes do not cross, it is where the pan axis is closest to the tilt axis.

The view draws each of these parts with instancing: one draw call for all fixtures with the same model. So models have at most 3000 triangles. Others are simplified as they are loaded. Colours are in the corners, and black is a dark grey so that it can be seen. As for shadows, each part is a box as large as it is, before it turns.

## Consequences

- Existing shows do not move, as a fixture's position is what it always was.
- The same file works for GDTF and packages, and without the importer.
- Shadows of fixtures are less exact than their bodies, and images on models of fixtures are not shown.
