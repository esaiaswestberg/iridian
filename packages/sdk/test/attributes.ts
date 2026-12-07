import { defineFixture, fixture, rgb, universe, type Color } from '../src'

const Spot = defineFixture({
  name: 'Spot',
  manufacturer: 'Test',
  shape: 'moving-head',
  wheels: { colors: [{ name: 'Open' }, { name: 'Red', color: '#ff0000' }] },
  modes: {
    full: [
      { name: 'Pan', attribute: 'pan', fine: 'Pan fine' },
      { name: 'Pan fine' },
      { name: 'Colour', attribute: 'color.wheel', wheel: 'colors' },
      {
        name: 'Gobo',
        attribute: 'gobo',
        ranges: [
          { range: [0, 9], value: 'Open' },
          { range: [10, 19], value: 'Dots' },
        ],
      },
      {
        name: 'Shutter',
        attribute: 'strobe',
        ranges: [
          { range: [0, 9], value: 'closed' },
          { range: [10, 255], value: 'open' },
        ],
      },
      { name: 'Control', attribute: 'control', ranges: [{ range: [200, 255], value: 'reset' }] },
    ],
    basic: [
      { name: 'Pan', attribute: 'pan' },
      { name: 'Strobe', attribute: 'strobe', ranges: [{ range: [0, 255], value: [0, 20] }] },
    ],
  },
})
const Par = defineFixture({
  name: 'Par',
  manufacturer: 'Test',
  shape: 'par',
  modes: {
    rgb: [
      { name: 'Red', attribute: 'color.red' },
      { name: 'Green', attribute: 'color.green' },
      { name: 'Blue', attribute: 'color.blue' },
    ],
    uv: [{ name: 'UV', attribute: 'color.uv' }],
  },
})

const spot = fixture(Spot, { id: 'spot', patch: '1.1', mode: 'full' })
const basic = fixture(Spot, { id: 'basic', patch: '1.11', mode: 'basic' })
const par = fixture(Par, { id: 'par', patch: '1.21', mode: 'rgb' })
const uv = fixture(Par, { id: 'uv', patch: '1.31', mode: 'uv' })

// Values and functions.
spot.pan.set(90)
spot.pan.set(({ time, index, count }) => (time * index) / count)
spot.pan.set(({ fixture }) => fixture.position.x)
spot.pan.output satisfies number
par.color.set('red')
par.color.set(() => rgb(1, 0, 0))
par.color.output satisfies Color
// @ts-expect-error: not a number
spot.pan.set('left')
// @ts-expect-error: a function that does not return a number
spot.pan.set(() => 'left')
// @ts-expect-error: a function that returns nothing
spot.pan.set(() => {})
// @ts-expect-error: it has to be there right away
spot.pan.set(async () => await Promise.resolve(1))
spot.pan.set(({ beat }) => beat)
// @ts-expect-error: no such thing
spot.pan.set(({ bar }) => bar)
// @ts-expect-error: only set() changes it
spot.pan.output = 1
// @ts-expect-error: no such colour
par.color.set(() => 'beige')

// Only what the mode has.
spot.color.set('red')
// @ts-expect-error: no colour in this mode
void basic.color
// @ts-expect-error: no tilt at all
void spot.tilt
// @ts-expect-error: no movement
void par.pan
// @ts-expect-error: a typo
void par.colour

// A dimmer even without a channel for it, if something else can do that.
par.dimmer.set(1)
spot.dimmer.set(1)
// @ts-expect-error: this strobe cannot be closed
void basic.dimmer
// @ts-expect-error: UV is not light to see by
void uv.dimmer

// Names are those of the definition.
spot.gobo.set('Dots')
spot.gobo.set(1)
spot.gobo.set({ slot: 'Dots', shake: 0.5 })
spot.gobo.set(() => 'Open')
spot.gobo.output satisfies 'Open' | 'Dots'
spot.control.set('reset')
spot.control.set(null)
spot.strobe.set(10)
spot.strobe.set('closed')
// @ts-expect-error: no such gobo
spot.gobo.set('Stars')
// @ts-expect-error: no such gobo
spot.gobo.set({ slot: 'Stars', shake: 0.5 })
// @ts-expect-error: no such gobo
spot.gobo.set(() => 'Stars')
// @ts-expect-error: no such action
spot.control.set('explode')
// @ts-expect-error: no such state
spot.strobe.set('ajar')

// Whether it has an attribute, of fixtures that are not known.
spot.pan.set(({ fixture }) => {
  // @ts-expect-error: not all have it
  void fixture.dimmer
  return fixture.has('dimmer') ? fixture.dimmer.output : 0
})
// @ts-expect-error: no such attribute
spot.has('colour')

universe(1)
  .channel(1)
  .set(({ time }) => time)
// @ts-expect-error: a channel is not in a group
universe(1).channel(1).set(({ index }) => index) // prettier-ignore
