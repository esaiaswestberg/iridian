import { defineFixture } from '@iridian-dmx/sdk'

const dimmer = { name: 'Dimmer', attribute: 'dimmer' } as const
const red = { name: 'Red', attribute: 'color.red' } as const
const green = { name: 'Green', attribute: 'color.green' } as const
const blue = { name: 'Blue', attribute: 'color.blue' } as const
const white = { name: 'White', attribute: 'color.white' } as const
const amber = { name: 'Amber', attribute: 'color.amber' } as const
const uv = { name: 'UV', attribute: 'color.uv' } as const
const fog = { name: 'Fog', attribute: 'fog' } as const
const fan = { name: 'Fan', attribute: 'fan' } as const

const movement = [
  { name: 'Pan', attribute: 'pan', fine: 'Pan fine' },
  { name: 'Pan fine' },
  { name: 'Tilt', attribute: 'tilt', fine: 'Tilt fine' },
  { name: 'Tilt fine' },
] as const

/** A conventional light on a dimmer channel. */
export const Dimmer = defineFixture({
  name: 'Dimmer',
  manufacturer: 'Generic',
  shape: 'dimmer',
  modes: { '1ch': [dimmer] },
})

/** A par with red, green and blue LEDs, and a dimmer in the mode `4ch`. */
export const RgbPar = defineFixture({
  name: 'RGB Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25 },
  modes: {
    '3ch': [red, green, blue],
    '4ch': [dimmer, red, green, blue],
  },
})

/** A par with red, green, blue and white LEDs, and a dimmer in the mode `5ch`. */
export const RgbwPar = defineFixture({
  name: 'RGBW Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25 },
  modes: {
    '4ch': [red, green, blue, white],
    '5ch': [dimmer, red, green, blue, white],
  },
})

/** A par with red, green, blue and amber LEDs, and a dimmer in the mode `5ch`. */
export const RgbaPar = defineFixture({
  name: 'RGBA Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25 },
  modes: {
    '4ch': [red, green, blue, amber],
    '5ch': [dimmer, red, green, blue, amber],
  },
})

/** A par with red, green, blue, white, amber and UV LEDs, and a dimmer in the mode `7ch`. */
export const RgbwauvPar = defineFixture({
  name: 'RGBWAUV Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25 },
  modes: {
    '6ch': [red, green, blue, white, amber, uv],
    '7ch': [dimmer, red, green, blue, white, amber, uv],
  },
})

/** A moving head that mixes colours from red, green, blue and white LEDs, and zooms. */
export const MovingWash = defineFixture({
  name: 'Moving Wash',
  manufacturer: 'Generic',
  shape: 'moving-head',
  physical: { panRange: 540, tiltRange: 270, beamAngle: [8, 45] },
  modes: {
    '11ch': [
      ...movement,
      dimmer,
      {
        name: 'Strobe',
        attribute: 'strobe',
        ranges: [
          { range: [0, 9], value: 'open' },
          { range: [10, 255], value: [1, 20] },
        ],
      },
      red,
      green,
      blue,
      white,
      { name: 'Zoom', attribute: 'zoom' },
    ],
  },
})

/** A moving head with a colour wheel and gobos. */
export const MovingSpot = defineFixture({
  name: 'Moving Spot',
  manufacturer: 'Generic',
  shape: 'moving-head',
  physical: { panRange: 540, tiltRange: 270, beamAngle: 15 },
  wheels: {
    colors: [
      { name: 'Open' },
      { name: 'Red', color: '#ff0000' },
      { name: 'Orange', color: '#ff8000' },
      { name: 'Yellow', color: '#ffff00' },
      { name: 'Green', color: '#00ff00' },
      { name: 'Cyan', color: '#00ffff' },
      { name: 'Blue', color: '#0000ff' },
      { name: 'Magenta', color: '#ff00ff' },
    ],
    gobos: [{ name: 'Open' }, { name: 'Dots' }, { name: 'Stars' }, { name: 'Spiral' }],
  },
  modes: {
    '10ch': [
      ...movement,
      {
        name: 'Colour',
        attribute: 'color.wheel',
        wheel: 'colors',
        ranges: [
          { range: [0, 9], value: 'Open' },
          { range: [10, 19], value: 'Red' },
          { range: [20, 29], value: 'Orange' },
          { range: [30, 39], value: 'Yellow' },
          { range: [40, 49], value: 'Green' },
          { range: [50, 59], value: 'Cyan' },
          { range: [60, 69], value: 'Blue' },
          { range: [70, 79], value: 'Magenta' },
        ],
      },
      {
        name: 'Gobo',
        attribute: 'gobo',
        wheel: 'gobos',
        ranges: [
          { range: [0, 9], value: 'Open' },
          { range: [10, 19], value: 'Dots' },
          { range: [20, 29], value: 'Stars' },
          { range: [30, 39], value: 'Spiral' },
          { range: [40, 59], value: 'Dots', shake: [0, 1] },
          { range: [60, 79], value: 'Stars', shake: [0, 1] },
          { range: [80, 99], value: 'Spiral', shake: [0, 1] },
        ],
      },
      {
        name: 'Shutter',
        attribute: 'strobe',
        ranges: [
          { range: [0, 9], value: 'closed' },
          { range: [10, 199], value: [1, 20] },
          { range: [200, 255], value: 'open' },
        ],
      },
      dimmer,
      { name: 'Focus', attribute: 'focus', default: 128 },
      {
        name: 'Control',
        attribute: 'control',
        ranges: [{ range: [200, 209], value: 'reset', hold: 5 }],
      },
    ],
  },
})

/** A hazer, with a fan in the mode `2ch`. */
export const Hazer = defineFixture({
  name: 'Hazer',
  manufacturer: 'Generic',
  shape: 'hazer',
  modes: { '1ch': [fog], '2ch': [fog, fan] },
})

/** A smoke machine, with a fan in the mode `2ch`. */
export const SmokeMachine = defineFixture({
  name: 'Smoke Machine',
  manufacturer: 'Generic',
  shape: 'smoke',
  modes: { '1ch': [fog], '2ch': [fog, fan] },
})

/**
 * An LED bar, one metre long, with any number of cells. Each has red, green and blue LEDs, and white
 * ones in the mode `rgbw`.
 *
 * ```ts
 * const bar = fixture(ledBar(16), { id: 'bar', universe: 2, address: 1, mode: 'rgb' })
 * bar.cells[0].color.set('red')
 * ```
 */
export function ledBar(cells: number): LedBar {
  if (!Number.isInteger(cells) || cells < 1 || cells > 128) {
    throw new RangeError(`An LED bar has 1 to 128 cells, not ${cells}`)
  }
  // The same type of fixture each time, for selecting fixtures by type.
  const bar = bars.get(cells) ?? makeBar(cells)
  bars.set(cells, bar)
  return bar
}

export type LedBar = ReturnType<typeof makeBar>

const bars = new Map<number, LedBar>()

function makeBar(cells: number) {
  const inCell = <const C extends { name: string }>(channel: C, cell: number) => ({
    ...channel,
    name: `${channel.name} ${cell + 1}`,
    cell,
  })
  const all = Array.from({ length: cells }, (_, i) => i)
  const rgb = (cell: number) => [inCell(red, cell), inCell(green, cell), inCell(blue, cell)]
  return defineFixture({
    name: `LED Bar, ${cells} cells`,
    manufacturer: 'Generic',
    shape: 'bar',
    cells: { columns: cells, spacing: 1 / cells },
    modes: {
      rgb: all.flatMap(rgb),
      rgbw: all.flatMap((cell) => [...rgb(cell), inCell(white, cell)]),
    },
  })
}
