# Fixture libraries

A fixture definition can come from five sources. All of them become the same internal [fixture model](../architecture/fixture-model.md), and all of them are typed in your editor.

## Generic fixtures

`@iridian-dmx/fixtures-generic` comes with Iridian. Its fixtures are like many real ones, but check the channels in your fixture's manual.

| Fixture | Modes |
|---|---|
| `Dimmer` | `1ch` |
| `RgbPar` | `3ch`, or `4ch` with a dimmer first |
| `RgbwPar`, `RgbaPar` | `4ch`, or `5ch` with a dimmer first |
| `RgbwauvPar` | `6ch`, or `7ch` with a dimmer first |
| `MovingWash` | `11ch`: pan and tilt (16-bit), dimmer, strobe, RGBW, zoom |
| `MovingSpot` | `10ch`: pan and tilt (16-bit), colour wheel, gobo, shutter, dimmer, focus, control |
| `Hazer`, `SmokeMachine` | `1ch`, or `2ch` with a fan |
| `ledBar(16)`, for 1 to 128 cells | `rgb` or `rgbw` |

## Open Fixture Library (OFL)

[open-fixture-library.org](https://open-fixture-library.org) has thousands of community-maintained definitions.

- **Library panel:** download the library once, search by manufacturer or model, look at the modes and channels, and click **Add to project**. The definition is converted and written to `fixtures/ofl/<manufacturer>/<model>.ts`, with typings, and is then importable as `@fixtures/ofl/<manufacturer>/<model>`.
- Modes, 16-bit channels, wheels and cells are converted. Groups of pixels that can be controlled together are cells, too, after those for single pixels. Channels that no attribute fits have their names and what their values mean, for `raw()`.
- All 653 definitions that the library had in December 2026 can be converted, and 85% of their channels have an attribute. The rest mostly are programs, macros and speeds. At the top of the code is what was lost, such as rainbows on colour wheels. If a strobe's speed is not given in hertz, 1 to 20 Hz are assumed.
- All of the library is downloaded at once (about 3 MB), so the panel works offline from then on. **Update** downloads it again. Iridian never does so by itself.

## GDTF

[GDTF](https://gdtf.eu) (`.gdtf`) is the manufacturer-backed standard and includes 3D models.

- Use **Import file** in the Library panel, or drag a `.gdtf` file onto it. It is converted to `fixtures/gdtf/<manufacturer>/<model>.ts`, and its 3D model to a `.glb` file next to that.
- DMX modes, 16-bit channels, wheels, the colours of light sources, sizes and angles are converted. Parts of the fixture that have their own channels become cells. A mode that needs several start addresses gets one, with its parts behind each other.
- What a channel does can depend on another one. Then what it does when the other one has its default is converted, and the rest is listed at the top of the code.
- Models in glTF and 3DS are read. They are simplified to about 3000 triangles, without images, so that the view can show hundreds of them.
- Pictures of gobos are not converted.

## QLC+

Import `.qxf` files, from QLC+'s bundled library or your own, in the same way. They are converted to `fixtures/qlc/<manufacturer>/<model>.ts`.

- Modes, 16-bit channels, capabilities and heads are converted. Heads become cells. Colours to choose from become a colour wheel, unless the fixture can mix its own.
- All 1782 definitions that QLC+ had in December 2026 can be converted, and 80% of their channels have an attribute. QLC+ often only has a text for what a value does, and only clear ones are used.
- If a strobe's speed is not given in hertz, 1 to 20 Hz are assumed. Channels that change what others do (aliases) are listed at the top of the code: the attributes are for when they are not in use.

## Iridian fixture packages

Native packages are installed with npm or from git. For a package named `@example/fixtures-martin`:

```sh
npm install @example/fixtures-martin
```

<!--
```ts
// node_modules/@example/fixtures-martin/index.d.ts
import type { FixtureDefinition } from '@iridian-dmx/sdk'
export declare const MacAura: FixtureDefinition
export declare const MacQuantumWash: FixtureDefinition
```
-->

```ts
import { MacAura, MacQuantumWash } from '@example/fixtures-martin'
```

After installing one, save a file of the show or open the project again: Iridian doesn't watch `node_modules`.

A package is an npm package of ES modules whose `package.json` contains:

```json
{ "type": "module", "types": "./dist/index.d.ts", "iridian": { "fixtures": "./dist/index.js", "sdk": ">=0.0.0" } }
```

- `fixtures` is the module to import. It exports definitions built with `defineFixture()`.
- `sdk` is the range of versions of `@iridian-dmx/sdk` that the package works with, as npm writes them. If Iridian's isn't in it, importing the package is an error that says so.
- `types` (or `exports`) is for TypeScript, as in any package. With it, the editor completes and checks the package's modes.

A package may include glTF models. A definition's `physical.model` that starts with `./` or `../` is relative to the module that calls `defineFixture()`, and has to be in the same package:

```js
physical: { model: '../models/mac-aura.glb' }
```

## 3D models

The view shows a fixture as its model, if its definition has one: `physical.model` is the path of a glTF file (`.glb` or `.gltf`). GDTF files bring theirs along. You can also make one, in Blender for example:

- It is in metres, with Y up, hangs, and points down. Its origin is where the pan and tilt axes cross, which is the fixture's position.
- What is in a node called `yoke` turns with the pan, what is in `head` turns with the tilt as well, and everything else stays where it is.
- An empty node called `lens` is where light comes out. Its scale is how wide the lens is, in metres.
- Up to 3000 triangles are shown as they are. Larger models are simplified. Images on them are not shown.

## Why convert to code?

Converted definitions are committed with the project, so a show never depends on a library website being online, and any manual fix you make to a definition is versioned. Re-importing shows a diff before overwriting.

Iridian's own starting values are used where it has them, so imported fixtures are dark until their dimmer is set, whatever the library says.

The code says where a definition comes from and what could not be converted. If you build Iridian from source, `cargo run -p iridian-cli -- import <file> --project <folder>` does the same as the app, from a terminal. It shows what would change in a file that is there already, and replaces it only with `--overwrite`.
