# Stage & visualizer

The **Stage** panel shows your rig in 3D, and what it does. This is [examples/concert-stage](../../examples/concert-stage/):

![Beams from trusses, towers and the floor, in a hall with speakers](images/stage.jpg)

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
import { fixture } from '@iridian-dmx/sdk'
import { MovingWash } from '@iridian-dmx/fixtures-generic'
import { stage, truss, deck, box, screen, model } from '@iridian-dmx/sdk/stage'

stage.floor({ width: 12, depth: 8 })
deck({ position: [0, 0, -2], size: [4, 0.6, 2], name: 'Drum riser' })
box({ position: [-5, 0, 0], size: [0.8, 1.6, 0.8], rotation: [0, 20, 0] })
export const frontTruss = truss({ from: [-6, 6, 1], to: [6, 6, 1], profile: 'box-30' })
const backTruss = truss({ from: [-6, 7, -6], to: [6, 7, -6] })
screen({ position: [0, 4, -7.5], size: [8, 4.5] })
model('assets/venue.glb', { position: [0, 0, 0] })
```

| | Position | Size |
|---|---|---|
| `floor` | middle of the front edge, the origin by default | `width` and `depth` |
| `deck`, `box` | middle of the bottom | width, height, depth |
| `screen` | its middle. It faces the audience | width, height |
| `truss` | `from` one end `to` the other | `profile`: `box-30` (default), `box-40`, `triangle-30`, `ladder-30` or `pipe` |

All of these are in `stage` as well, such as `stage.truss()`. They are only there to be seen.

### Models

`model()` shows a venue or anything else that was made in a 3D program: a glTF file, which is `.glb` or `.gltf`, or an OBJ file. The path is from the project.

- `position` is where the model's origin goes, and `rotation` turns it around that.
- `scale` is how many metres the model's unit is, such as `0.001` for millimetres.
- `up: 'z'` is for models from programs in which Z points up, like many for CAD. In Iridian and in glTF, Y does.

Models have the colours and images of their materials. Images have to be PNG or JPEG files, and are shown with up to 1024 pixels along each side. Without one of them, the rest of the model still shows, and the Log says why. Models can have up to 2 million triangles. glTF can be compressed with Draco or Meshopt, but not its images with Basis Universal. If one cannot be shown, the Log and the view say why, and everything else is still there. When the file, or one that it needs, changes the model is loaded again, or with [Show Lock](show-lock.md) once changes are applied.

Fixtures can be positioned relative to geometry:

```ts
fixture(MovingWash, { id: 'w1', patch: '1.1', on: frontTruss.at(0.25) })   // 25% along the truss, hung below it
```

The fixture's `position` is then below the truss, at a distance that leaves room for a clamp and half of the height in its definition. On an upright truss it is in front instead.

## The 3D view

The view shows what the lights are told to do after everything has been merged: cues, effects, the programmer, the grand master and blackout. What you write to a fixture's raw channels shows, too, as far as its definition says what they do. A blackout sends 0 to pan and tilt as well, so heads turn. It also shows this if outputs are off.

- fixture bodies: the [model](fixture-libraries.md#3d-models) of the fixture if its definition has one, or else a generic shape for its type,
- beams with colour, intensity, zoom, pan/tilt, and basic gobo and prism approximation,
- shadows of the stage, models and fixtures, in the haze and on things. What is less than half a metre from a light, such as the truss that it hangs from, does not block it,
- hazer output as increased beam visibility, on top of what **View → Haze** says,
- stage geometry and venue models.

Interaction:

- Drag to orbit the camera, drag with the right button or ⌘ to pan, and scroll to zoom. **Front**, **Top** and **Side** show all of the rig. **Cameras** saves where the camera is under a name, in the project's `.iridian/stage.json`.
- Click a fixture to select it. ⌘-click selects more or fewer, ⇧-click selects more, and ⇧-drag selects all in a rectangle. Click next to fixtures, or press Escape, to select none. The selection is that of the **programmer** and the Fixtures panel, so you can set what you have clicked by hand. That is live in [Show Lock](show-lock.md), too.
- Hover a fixture to see its id, patch, and current attribute values.
- Toggle labels, beams and shadows in **View**. **Statistics** tells how fast it is drawn.

### The plan

![The same stage from above, with symbols, names and addresses](images/plan.jpg)

**Plan** shows the same stage from above, with upstage at the top, which is useful for patching and focusing. Drag to move it, scroll to zoom, and **Show all** has all of the rig in it.

- There is a symbol for each kind of fixture, in the colour of its light. It faces where the fixture does, and beams show where heads point.
- Below it is what the fixture is called and where it is patched, such as `1.101`. Both can be turned off in **View**. Those that would be over something else show once you zoom in.
- Models are translucent, so that a roof does not hide what is below.
