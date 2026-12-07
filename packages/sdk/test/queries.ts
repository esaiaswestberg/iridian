import { defineFixture, fixture, group, select } from '../src'

const about = { manufacturer: 'Test', shape: 'other' } as const
const Par = defineFixture({
  ...about,
  name: 'Par',
  modes: {
    rgb: [{ name: 'Red', attribute: 'color.red' }],
    dim: [{ name: 'Dimmer', attribute: 'dimmer' }],
  },
})
const Spot = defineFixture({
  ...about,
  name: 'Spot',
  modes: {
    a: [
      { name: 'Pan', attribute: 'pan' },
      { name: 'Gobo', attribute: 'gobo', ranges: [{ range: [0, 9], value: 'Dots' }] },
    ],
  },
})

// Only the attributes that are asked for.
select({ has: 'dimmer' }).dimmer.set(1)
select({ id: ['a', 'b'], has: 'dimmer' }).dimmer.set(1)
select({ tag: 'upstage', has: ['pan', 'tilt'] }).tilt.set(() => 1)
select({ tag: ['a', 'b'], region: { x: [-5, 0] } }).fixtures[0]?.id satisfies string | undefined
// @ts-expect-error: they may not have any
void select({ tag: 'upstage' }).dimmer
// @ts-expect-error: they may not have that one
void select({ has: 'dimmer' }).color
// @ts-expect-error: not a number
select({ has: 'dimmer' }).dimmer.set('full')
// @ts-expect-error: no such attribute
select({ has: 'colour' })
// @ts-expect-error: no such thing
select({ tags: 'upstage' })
// @ts-expect-error: not a range
select({ region: { x: 5 } })

// The attributes of the type, whatever the mode.
select({ type: Spot }).pan.set(1)
select({ type: Spot }).gobo.set('Dots')
select({ type: Par }).dimmer.set(1)
select({ type: Par, has: 'color' }).color.set('red')
// @ts-expect-error: not in all modes
void select({ type: Par }).color
// @ts-expect-error: no such gobo
select({ type: Spot }).gobo.set('Stars')

// Cells are something else.
select({ has: 'color', cells: true }).color.set('red')
// @ts-expect-error: its cells may not have it
void select({ type: Spot, cells: true }).pan

const spot = fixture(Spot, { id: 'spot', patch: '1.1' })
const par = fixture(Par, { id: 'par', patch: '1.11', mode: 'rgb' })
const all = group('all', [spot, par])
all.where((f) => f.position.y > 5).fixtures satisfies readonly (typeof spot | typeof par)[]
group('some', [spot])
  .where((f) => f.position.y > 5)
  .pan.set(1)
// @ts-expect-error: not all have it
void all.where((f) => f.position.y > 5).pan
// Asking for it is enough.
select({ tag: 'a' }).where((f) => f.has('pan')).pan.set(1) // prettier-ignore
group('both', [select({ has: 'dimmer' }), par]).dimmer.set(1)
// @ts-expect-error: not all have it
void group('both', [select({ has: 'dimmer' }), par]).color
