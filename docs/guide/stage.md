# Stage & visualizer

## Coordinate system

- Units: **metres**. Angles: **degrees**.
- **Origin:** downstage centre, at stage floor height.
- **+X:** towards the audience's right (stage left).
- **+Y:** up.
- **+Z:** towards the audience.
- **Rotation** `[x, y, z]` is applied in **Y → X → Z** order (yaw, then pitch, then roll), each around the fixture's own axes as the ones before have left them. A fixture with rotation `[0, 0, 0]` hangs pointing straight **down** (−Y), front facing +Z. A floor-standing fixture is `[0, 0, 180]`.

- **Pan** turns a head around its own Y axis, and **tilt** around its own X axis, in the same directions as a rotation. A head that hangs with rotation `[0, 0, 0]` points upstage at tilt 45, and towards the audience at tilt −45.

This is a right-handed, Y-up system, the same as glTF and three.js.

`fixture.toWorld([x, y, z])` tells where a point of a fixture is on the stage.

## Stage geometry in code

```ts
import { stage, truss, deck, box, screen, model } from '@iridian/sdk/stage'

stage.floor({ width: 12, depth: 8 })
deck({ position: [0, 0, -2], size: [4, 0.6, 2], name: 'Drum riser' })
export const frontTruss = truss({ from: [-6, 6, 1], to: [6, 6, 1], profile: 'box-30' })
const backTruss = truss({ from: [-6, 7, -6], to: [6, 7, -6] })
screen({ position: [0, 4, -7.5], size: [8, 4.5] })
model('assets/venue.glb', { position: [0, 0, 0], scale: 1 })   // glTF/GLB or OBJ
```

Fixtures can be positioned relative to geometry:

```ts
fixture(MacAura, { id: 'w1', patch: '1.1', on: frontTruss.at(0.25) })   // 25% along the truss, hung below it
```

## The 3D view

The visualizer renders, from the **actual DMX output** (after merging, so you see what the lights get):

- fixture bodies: generic shapes per fixture type, or the GDTF model when available,
- beams with colour, intensity, zoom, pan/tilt, and basic gobo and prism approximation,
- hazer output as increased beam visibility, on top of what **View → Haze** says,
- stage geometry and venue models.

Interaction:

- Drag to orbit the camera, drag with the right button or ⌘ to pan, and scroll to zoom. **Front**, **Top** and **Side** show all of the rig. **Cameras** saves where the camera is under a name, in the project's `.iridian/stage.json`.
- Click or box-select fixtures to send the selection to the **programmer**.
- Hover a fixture to see its id, patch, and current attribute values.
- Toggle labels and beams in **View**. **Statistics** tells how fast it is drawn.

There is also a **2D plan view** (top-down, orthographic), which is the same scene rendered from above with simplified symbols, useful for patching and focusing.
