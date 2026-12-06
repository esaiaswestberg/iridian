# Getting started

> Spec. This describes the intended first-run experience for v1.

## 1. Create a project

In Iridian choose **File → New Project**, or from a terminal run:

```sh
npx @iridian/create my-show
```

You get:

```
my-show/
├── iridian.json        # manifest: name, SDK version, outputs, fixture libraries
├── package.json        # for editor tooling and fixture packages
├── tsconfig.json
├── src/
│   ├── main.ts         # entry point
│   ├── rig.ts          # fixtures and groups
│   ├── stage.ts        # stage geometry
│   └── surfaces.ts     # faders and buttons
└── .iridian/           # local state (gitignored)
```

Open the folder in Iridian. Use the built-in editor, or open the same folder in VS Code; changes from either are picked up live.

## 2. Configure an output

In `iridian.json`:

```json
{
  "name": "My Show",
  "sdk": "^1.0.0",
  "entry": "src/main.ts",
  "outputs": [
    { "type": "artnet", "universe": 1, "host": "2.0.0.10", "artnetUniverse": 0 },
    { "type": "enttec-pro", "universe": 2, "device": "auto" }
  ]
}
```

Outputs can also be added from **Settings → Outputs**, which writes back to this file. Outputs are hardware configuration, not show logic, so they live in the manifest.

## 3. Patch a fixture

```ts
// src/rig.ts
import { fixture } from '@iridian/sdk'
import { Dimmer } from '@iridian/fixtures-generic'

export const front = fixture(Dimmer, {
  id: 'front',
  universe: 1,
  address: 1,
  position: [0, 5, 3],
})
```

## 4. Add a fader

```ts
// src/surfaces.ts
import { surface } from '@iridian/sdk'
import { front } from './rig'

const main = surface('Main', { grid: [12, 8] })
const level = main.fader('Front', { at: [0, 0], size: [1, 4] })

front.dimmer.set(() => level.value)
```

```ts
// src/main.ts
import './rig'
import './surfaces'
```

Save. The **Main** surface appears with a fader, and moving it dims the light. The 3D view shows the fixture at 5 m high, 3 m downstage.

## Next

- [Fixtures](fixtures.md), [Groups](groups.md), [Control surfaces](controls.md)
- [Effects](effects.md) to make things move
- [Time & timeline](timeline.md) for timecoded shows
