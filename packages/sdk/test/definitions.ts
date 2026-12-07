// Never run. `pnpm typecheck` fails if any of this has the wrong type, or if a line that should be
// an error is not.

import { defineFixture, fixture } from '../src'

const Par = defineFixture({
  name: 'Par',
  manufacturer: 'Test',
  shape: 'par',
  modes: {
    '1ch': [{ name: 'Dimmer', attribute: 'dimmer' }],
    '2ch': [{ name: 'Level', attribute: 'dimmer' }, { name: 'Macro' }],
    macro: [{ name: 'Macro' }],
  },
})

const Simple = defineFixture({
  name: 'Simple',
  manufacturer: 'Test',
  shape: 'other',
  modes: { only: [{ name: 'Dimmer', attribute: 'dimmer' }] },
})

// Attributes and channels are those of the mode.
const par = fixture(Par, { id: 'a', universe: 1, address: 1, mode: '2ch' })
par.dimmer.set(1)
par.raw('Macro')
par.raw(1)
// @ts-expect-error: the name in another mode
par.raw('Dimmer')
// @ts-expect-error: no such attribute
par.pan.set(0)

const macro = fixture(Par, { id: 'a', universe: 1, address: 1, mode: 'macro' })
// @ts-expect-error: this mode has no dimmer
macro.dimmer.set(1)

// The mode can only be left out if there is just one.
fixture(Simple, { id: 'a', universe: 1, address: 1 }).dimmer.set(1)
fixture(Simple, { id: 'a', universe: 1, address: 1, mode: 'only' })
// @ts-expect-error: no such mode
fixture(Simple, { id: 'a', universe: 1, address: 1, mode: 'other' })
// @ts-expect-error: no such mode
fixture(Par, { id: 'a', universe: 1, address: 1, mode: '3ch' })
// @ts-expect-error: needs a mode
fixture(Par, { id: 'a', universe: 1, address: 1 })
// @ts-expect-error: needs an address
fixture(Simple, { id: 'a', universe: 1 })

// A patch is a universe and an address, or both in one.
fixture(Simple, { id: 'a', patch: '1.101' })
fixture(Par, { id: 'a', patch: '1.101', mode: '1ch' })
// @ts-expect-error: no address
fixture(Simple, { id: 'a', patch: '1' })
// @ts-expect-error: not numbers
fixture(Simple, { id: 'a', patch: 'one.two' })
// @ts-expect-error: which is it?
fixture(Simple, { id: 'a', patch: '1.1', universe: 1, address: 1 })

// White emitters.
fixture(Simple, { id: 'a', patch: '1.1', white: 'add' })
// @ts-expect-error: no such way
fixture(Simple, { id: 'a', patch: '1.1', white: 'on' })

// Position, rotation and tags.
const placed = fixture(Simple, {
  id: 'a',
  patch: '1.1',
  position: [1, 2, 3],
  rotation: { x: 0, y: 90, z: 0 },
  tags: ['front'],
})
placed.position.x satisfies number
placed.toWorld([0, -1, 0]).y satisfies number
// @ts-expect-error: not a point
fixture(Simple, { id: 'a', patch: '1.1', position: [1, 2] })
// @ts-expect-error: a list
fixture(Simple, { id: 'a', patch: '1.1', tags: 'front' })
// @ts-expect-error: fixtures do not move
placed.position.x = 5

const about = { name: 'x', manufacturer: 'Test', shape: 'par' } as const
// @ts-expect-error: no such attribute
defineFixture({ ...about, modes: { a: [{ name: 'x', attribute: 'dimer' }] } })
// @ts-expect-error: no such colour
defineFixture({ ...about, modes: { a: [{ name: 'x', attribute: 'color.beige' }] } })
// @ts-expect-error: no such shape
defineFixture({ ...about, shape: 'banana', modes: {} })
// @ts-expect-error: no modes
defineFixture({ ...about })
// @ts-expect-error: a channel without a name
defineFixture({ ...about, modes: { a: [{ attribute: 'dimmer' }] } })
// @ts-expect-error: a range is a pair
defineFixture({ ...about, modes: { a: [{ name: 'x', ranges: [{ range: [1] }] }] } })
// @ts-expect-error: not a colour
defineFixture({ ...about, wheels: { w: [{ name: 'x', color: 'red' }] }, modes: {} })
