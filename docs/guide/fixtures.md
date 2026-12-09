# Fixtures

## Declaring a fixture

```ts
import { fixture } from '@iridian-dmx/sdk'
import { MovingWash } from '@iridian-dmx/fixtures-generic'

export const wash1 = fixture(MovingWash, {
  id: 'wash1',              // unique, stable id (used in state, UI and logs)
  name: 'Wash SR 1',        // optional display name
  universe: 1,
  address: 1,
  mode: '11ch',             // typed: only the modes MovingWash defines
  position: [-3, 6, 0],     // metres [x, y, z]
  rotation: [0, 0, 180],    // degrees [x, y, z], applied in order Y, X, Z
  tags: ['wash', 'sr'],
})
```

The first argument is a **fixture definition**. It comes from a package, from an imported file in `fixtures/`, or from code you write yourself.

`patch: '1.1'` is accepted as shorthand for `universe: 1, address: 1`.

Patching is validated when the code loads. Overlapping addresses, addresses past 512, and unknown modes are errors, reported with the file and line of the `fixture()` call.

## Attributes

Each fixture exposes the attributes its definition supports, already typed:

| Attribute | Value | Notes |
|---|---|---|
| `dimmer` | `0..1` | Intensity |
| `color` | `Color` | Accepts `'red'`, `'#ff8800'`, `rgb(1, .5, 0)`, `hsv(30, 1, 1)`, `kelvin(3200)` |
| `pan`, `tilt` | degrees | Relative to the fixture's home, within its physical range. See [Stage](stage.md#coordinate-system) for the directions |
| `zoom` | degrees | Beam angle |
| `focus`, `iris`, `frost` | `0..1` | |
| `strobe` | Hz or `'open'`/`'closed'` | |
| `gobo` | slot name or index | Or `{ slot: 'Dots', shake: 0.5 }` |
| `prism` | name or index | |
| `prismRotation` | `-1..1` | Speed and direction |
| `fog`, `fan` | `0..1` | Hazers and smoke machines |
| `control` | named actions, or `null` | Lamp on, reset, etc. Happens once, when the value changes to it |

How an attribute maps to channels depends on the definition. Colour is mapped to the best available method: RGB/RGBW/RGBA mixing, CMY, a colour wheel (nearest slot), or a combination. See [Fixture model](../architecture/fixture-model.md).

### Colours

```ts
import { color, hsv, kelvin, mix, rgb } from '@iridian-dmx/sdk'

color('red')            // white, red, orange, amber, yellow, lime, green, cyan, blue, violet, magenta, pink, …
color('#ff8800')        // as in CSS
rgb(1, 0.5, 0)          // as on a screen, so the same as '#ff8000'
hsv(30, 1, 1)           // hue in degrees
kelvin(3200)            // white, by colour temperature
mix('red', 'blue', 0.5) // in between, around the colour wheel: magenta
color('blue').with({ uv: 1 })   // sets an emitter that is not part of the colour
```

White LEDs replace the white part of a colour. To have them add to it instead, or leave them alone, use `fixture(Par, { …, white: 'add' })` or `white: 'off'`.

Colours look as they would on a screen. Lights are more linear than screens, so `rgb(1, 0.5, 0)` sets green to 21%, not to 50%.

## Setting attributes

An attribute is set to a value or a function, which goes into a **layer** (see [Effects](effects.md#layers)):

```ts
wash1.dimmer.set(0.8)                         // constant
wash1.dimmer.set(({ time }) => time % 1)      // function: called in every frame
```

Calls at the top level of your code write to the **base** layer. Effects, cue stacks and the programmer use their own layers.

Reading:

```ts
wash1.dimmer.output   // the final merged value currently being sent
```

### Functions

A function receives what it may need to compute a value:

```ts
wash1.dimmer.set(({ time }) => Math.sin(time * 2) / 2 + 0.5)
wash1.dimmer.set(({ fixture }) => (fixture.position.x < 0 ? 1 : 0.5))
```

| | |
|---|---|
| `time` | Seconds since the project was opened. Saving does not reset it |
| `index`, `count` | The fixture's place in the group being set, from 0, and how many places there are |
| `fixture` | The fixture being set |

A function can never hold up the lights. If it throws an error, the attribute keeps its last value. If it takes longer than a quarter of a second, it is not called again until you save. Either way, the **Log** panel tells you where.

## Raw channels

When no attribute covers what you need:

```ts
wash1.raw(11).set(255)           // channel 11 of this fixture's mode (1-based)
wash1.raw('Strobe').set(40)      // by channel name from the definition
```

`universe(1).channel(100).set(128)` writes outside any fixture. Values are 0–255. Raw writes are not in a layer: they are applied after all layers are merged, so a raw value wins over anything that sets the same channel.

## Multi-cell fixtures

```ts
import { ledBar } from '@iridian-dmx/fixtures-generic'

const bar = fixture(ledBar(16), { id: 'bar', patch: '2.1', mode: 'rgb' })
bar.cells             // one per pixel, each with its own color and dimmer
bar.cells[0].color.set('red')
bar.color.set('blue')   // all of them
```

A fixture has the attributes of its cells as well as its own. Setting one sets it for every cell, and the last call wins. If the fixture has a dimmer for all of it, `bar.dimmer` is just that, and the cells' own dimmers start at full.

Cells have positions derived from the definition's physical layout, so spatial effects treat them like individual fixtures.

## Defining your own fixture type

```ts
import { defineFixture } from '@iridian-dmx/sdk'

export const MyPar = defineFixture({
  name: 'My RGBW Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25, weight: 2.1 },
  modes: {
    '4ch': [
      { name: 'Red',   attribute: 'color.red' },
      { name: 'Green', attribute: 'color.green' },
      { name: 'Blue',  attribute: 'color.blue' },
      { name: 'White', attribute: 'color.white' },
    ],
    '5ch': [
      { name: 'Dimmer', attribute: 'dimmer' },
      { name: 'Red',   attribute: 'color.red' },
      // ...
    ],
  },
})
```

See [Fixture model](../architecture/fixture-model.md) for the full definition schema.
