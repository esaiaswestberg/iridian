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
  wheels?: Record<string, WheelSlot[]>
  cells?: CellLayout      // multi-cell geometry
  modes: Record<string, ChannelSpec[]>
}

interface ChannelSpec {
  name: string
  attribute?: AttributePath          // 'dimmer' | 'color.red' | 'pan' | 'gobo' | ...
  cell?: number                      // for multi-cell
  fine?: string                      // name of the 16-bit fine channel
  default?: number
  highlight?: number
  ranges?: ChannelRange[]            // capability ranges: [from, to] → meaning
}
```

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

**Colour solving** for additive emitters uses a least-squares fit against the emitters' chromaticities when they are known, and otherwise falls back to naive RGB/W extraction. White is extracted as `min(r, g, b)` with a configurable strategy.

## Groups and intersections

A group's attribute set is the intersection of its members' sets. For typing, the SDK computes this with conditional types over the definitions' generated literal types.

## Validation

- Patch: no overlapping channels within a universe, footprint fits in 512, mode exists.
- Definitions: channel names are unique per mode, `fine` refers to an existing channel, and ranges are sorted and non-overlapping.
