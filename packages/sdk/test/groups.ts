import { defineFixture, fixture, group, type Group } from '../src'

const about = { manufacturer: 'Test', shape: 'other' } as const
const gobos = <const N extends string>(...names: N[]) =>
  ({
    name: 'Gobo',
    attribute: 'gobo',
    ranges: names.map((value, i) => ({ range: [i, i] as const, value })),
  }) as const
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
      { name: 'Dimmer', attribute: 'dimmer' },
      { name: 'Pan', attribute: 'pan' },
      { name: 'Cyan', attribute: 'color.cyan' },
      gobos('Open', 'Dots'),
    ],
  },
})
const Other = defineFixture({
  ...about,
  name: 'Other',
  modes: { a: [{ name: 'Pan', attribute: 'pan' }, gobos('Open', 'Stars')] },
})

const par = fixture(Par, { id: 'par', patch: '1.1', mode: 'rgb' })
const dim = fixture(Par, { id: 'dim', patch: '1.2', mode: 'dim' })
const spot = fixture(Spot, { id: 'spot', patch: '1.3' })
const other = fixture(Other, { id: 'other', patch: '1.9' })

// Of one kind.
const pars = group('pars', [par, par])
pars.color.set('red')
pars.color.set(({ index, count, time }) => (index / count > time ? 'red' : '#0000ff'))
for (const par of pars) par.color.set('red')
pars.fixtures[0]?.raw('Red')
// @ts-expect-error: no such colour
pars.color.set('beige')
// @ts-expect-error: not a colour
pars.color.set(() => 1)
// @ts-expect-error: pars do not move
void pars.pan

// What all have in common.
const mixed = group('mixed', [par, spot])
mixed.color.set('red')
mixed.dimmer.set(1)
// @ts-expect-error: only one of them moves
void mixed.pan
// @ts-expect-error: one of them has no colour
void group('dims', [par, dim]).color

// Of groups.
const nested = group('nested', [pars, spot])
nested.dimmer.set(1)
// @ts-expect-error: only one of them moves
void nested.pan
const twice = group('twice', [nested, group('moving', [spot, other])])
// @ts-expect-error: not all of them have it
void twice.dimmer

// Only the names that all have.
const moving = group('moving', [spot, other])
moving.pan.set(10)
moving.gobo.set('Open')
moving.gobo.set(1)
// @ts-expect-error: only one of them has it
moving.gobo.set('Dots')

// @ts-expect-error: nothing has anything in common with nothing
void group('empty', []).dimmer
// @ts-expect-error: not a fixture
group('wrong', [1])
// @ts-expect-error: needs a name
group([par])

const use = (group: Group<typeof par>) => group.color.set('red')
use(pars)
// @ts-expect-error: other fixtures
use(moving)

// In another order, it is still the same group.
pars.leftToRight().color.set('red')
pars.frontToBack().byPatch().reversed().mirrored().color.set('red')
mixed.byDistance([0, 0, 0]).dimmer.set(1)
// @ts-expect-error: still not
void mixed.leftToRight().pan
// @ts-expect-error: not a point
mixed.byDistance(0)
// These have no cells.
pars.cells().color.set('red')
