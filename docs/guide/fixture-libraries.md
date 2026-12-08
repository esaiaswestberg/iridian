# Fixture libraries

A fixture definition can come from five sources. All of them become the same internal [fixture model](../architecture/fixture-model.md), and all of them are typed in your editor.

## Generic fixtures

`@iridian/fixtures-generic` comes with Iridian. Its fixtures are like many real ones, but check the channels in your fixture's manual.

| Fixture | Modes |
|---|---|
| `Dimmer` | `1ch` |
| `RgbPar` | `3ch`, or `4ch` with a dimmer first |
| `RgbwPar`, `RgbaPar` | `4ch`, or `5ch` with a dimmer first |
| `RgbwauvPar` | `6ch`, or `7ch` with a dimmer first |
| `MovingWash` | `11ch`: pan and tilt (16-bit), dimmer, strobe, RGBW, zoom |
| `MovingSpot` | `10ch`: pan and tilt (16-bit), colour wheel, gobo, shutter, dimmer, focus, control |
| `Hazer`, `SmokeMachine` | `1ch`, or `2ch` with a fan |
| `ledBar(16)`, for any number of cells | `rgb` or `rgbw` |

## Open Fixture Library (OFL)

[open-fixture-library.org](https://open-fixture-library.org) has thousands of community-maintained definitions.

- **Library browser:** search by manufacturer or model and click **Add to project**. The definition is converted and written to `fixtures/ofl/<manufacturer>/<model>.ts`, with typings, and is then importable as `@fixtures/ofl/<manufacturer>/<model>`.
- The OFL index is downloaded and cached locally, so the browser works offline after the first sync.

## GDTF

[GDTF](https://gdtf.eu) (`.gdtf`) is the manufacturer-backed standard and includes 3D models.

- Drop a `.gdtf` file into the project, or use **Import → GDTF**. It is converted to `fixtures/gdtf/...`, and its models are cached for the visualizer.
- Iridian supports the GDTF DMX modes, geometry tree (for multi-cell fixtures and pan/tilt axes), wheels, and physical descriptions.

## QLC+

Import `.qxf` files, from QLC+'s bundled library or your own. They are converted to `fixtures/qlc/...`.

## Iridian fixture packages

Native packages are installed with npm or from git:

```sh
npm install @iridian/fixtures-martin
```

```ts
import { MacAura, MacQuantumWash } from '@iridian/fixtures-martin'
```

A package is an npm package whose `package.json` contains:

```json
{ "iridian": { "fixtures": "./dist/index.js", "sdk": "^1.0.0" } }
```

It exports definitions built with `defineFixture()`. A package may include glTF models.

## Why convert to code?

Converted definitions are committed with the project, so a show never depends on a library website being online, and any manual fix you make to a definition is versioned. Re-importing shows a diff before overwriting.

The code says where a definition comes from and what could not be converted. From a terminal, `iridian import <file> --project <folder>` does the same as the app. It shows what would change in a file that is there already, and replaces it only with `--overwrite`.
