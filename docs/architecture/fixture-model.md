# Fixture model

## Goals

- A single internal model that OFL, GDTF, QLC+ and native definitions all convert into.
- Rich enough to map abstract attributes to channels for any mainstream fixture.
- Serialisable as TypeScript (`defineFixture({...})`) so definitions can be committed, diffed and edited.

## Definition schema (summary)

```ts
interface FixtureDefinition {
  name: string
  manufacturer: string
  shape: 'par' | 'moving-head' | 'scanner' | 'bar' | 'strobe' | 'blinder' | 'hazer' | 'smoke' | 'dimmer' | 'other'
  physical?: {
    dimensions?: [w: number, h: number, d: number]   // metres
    weight?: number
    beamAngle?: number | [min: number, max: number]
    panRange?: number     // degrees, total
    tiltRange?: number
    emitters?: Record<string, EmitterSpec>  // for colour mixing: dominant wavelength / xy
    model?: string        // glTF path
  }
  wheels?: Record<string, WheelSlot[]>    // { name, color?: '#ff8800' }
  cells?: CellLayout      // multi-cell geometry
  modes: Record<string, ChannelSpec[]>
}

// In metres from the fixture's centre. A grid counts from left to right and then from top to bottom.
type CellLayout =
  | { columns: number, rows?: number, spacing: number }
  | { positions: [x: number, y: number, z: number][] }

interface ChannelSpec {
  name: string
  attribute?: AttributePath          // 'dimmer' | 'color.red' | 'pan' | 'gobo' | ...
  cell?: number                      // for multi-cell, from 0
  fine?: string                      // name of the 16-bit fine channel
  default?: number
  highlight?: number
  wheel?: string                     // the wheel that this channel turns
  ranges?: ChannelRange[]            // capability ranges: [from, to] → meaning
}

interface ChannelRange {
  range: [first: number, last: number]          // channel values
  value?: string | number | [from: number, to: number]
  shake?: [from: number, to: number]            // how fast a gobo shakes, from 0 to 1
  hold?: number                                 // how long a control is held, in seconds
}
```

The colour channels are `color.red`, `green`, `blue`, `white`, `warmWhite`, `coolWhite`, `amber`, `lime` and `uv` for emitters, `color.cyan`, `magenta` and `yellow` for subtractive mixing, and `color.wheel`, `cto` and `ctb`.

A range's `value` is a name (a wheel slot, `open` or `closed` for a strobe, an action for a control) or what the range goes from and to in the attribute's unit. A range without one is not used.

The full schema is in [`definition.ts`](../../packages/sdk/src/definition.ts) and [`definition.rs`](../../crates/iridian-fixtures/src/definition.rs).

## Attribute mapping

Each attribute has a **mapper** that is chosen per fixture and mode when the code loads:

| Attribute | Mapping strategies (in preference order) |
|---|---|
| `dimmer` | Dimmer channel (8/16-bit) → virtual dimmer by scaling colour emitters → shutter open/closed |
| `color` | Additive emitters (RGB, RGBW, RGBA, RGBWAUV…) solved from emitter specs → CMY subtractive → colour wheel nearest ΔE (OKLab) → CTO/CTB for white-only fixtures |
| `pan`/`tilt` | Degrees → 16-bit DMX within physical range, honouring invert flags |
| `strobe` | Hz → channel range lookup, interpolated within the "strobe slow→fast" range |
| `gobo` | Slot name or index → range start/centre, with optional shake or rotation |
| Discrete ranges | Capability lookup by semantic name |

A value that nothing has set is the channel's `default`. Without one, the dimmer is 0, colour is white, and a shutter is open. A virtual dimmer is 0 whatever the defaults are, so every fixture is dark until its dimmer is set.

If no range covers a number, the closest one is used. Without ranges, a strobe goes from 1 to 20 Hz and a zoom covers the fixture's `beamAngle`. A control is triggered when it changes to an action, and returns to its default after the range's `hold`, or when it is set to `null` if there is none.

**Colour solving** for additive emitters uses a least-squares fit against the emitters' chromaticities when they are known, and otherwise falls back to naive RGB/W extraction. Solving needs the chromaticity of every emitter in the mode except UV and white, for which it assumes the usual ones. Emitters without a `luminance` count as equally powerful.

A colour wheel turns to the slot that looks closest, however bright the colour is, if its slots have a `color`. The first slot without one counts as open. CTO and CTB follow colours that are white light of some temperature, such as `kelvin(3200)`. Their ranges are in kelvin. Fixtures that can mix colours leave their wheels open and their CTO and CTB out.

White is extracted as `min(r, g, b)`, or what `fixture()` says: `white: 'add'` leaves red, green and blue as they are, and `'off'` does not use it. Amber and lime are extracted likewise. UV is only used when set with `color.with({ uv: 1 })`.

## Groups and intersections

A group's attribute set is the intersection of its members' sets. For typing, the SDK computes this with conditional types over the definitions' generated literal types.

## Validation

- Patch: no overlapping channels within a universe, footprint fits in 512, mode exists.
- Definitions, when `defineFixture()` is called: channel names are unique per mode, `fine` refers to an existing channel, ranges are sorted and non-overlapping, and wheels and cells that channels refer to exist. Keys that do not exist are errors, too.

## Conversion

Importers ([`iridian-import`](../../crates/iridian-import/)) turn a file into a definition and a list of what they could not convert. One generator ([`code.rs`](../../crates/iridian-import/src/code.rs)) turns any definition into code. As files come from anywhere, all of it ends up in literals and comments that nothing in the file can end, and the result is validated like any other definition.
