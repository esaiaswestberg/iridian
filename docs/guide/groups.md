# Groups & selection

<!--
```ts
import { fixture } from '@iridian-dmx/sdk'
import { ledBar, MovingSpot, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'

const wash = (n: number) =>
  fixture(MovingWash, { id: `wash${n}`, universe: 1, address: 1 + n * 11, mode: '11ch' })
const [wash1, wash2, wash3, wash4] = [wash(1), wash(2), wash(3), wash(4)] as const
const spots = group('spots', [fixture(MovingSpot, { id: 'spot1', patch: '1.201', mode: '10ch' })])
const pars = group('pars', [fixture(RgbwPar, { id: 'par1', patch: '1.301', mode: '4ch' })])
const bars = group('bars', [fixture(ledBar(8), { id: 'bar1', patch: '2.1', mode: 'rgb' })])
```
-->

## Static groups

```ts
import { group } from '@iridian-dmx/sdk'

export const washes = group('washes', [wash1, wash2, wash3, wash4])
export const all    = group('all', [washes, spots, pars])   // groups can nest; result is flattened
```

A group behaves like a fixture: it exposes the attributes *every* member supports, typed as the intersection.

```ts
washes.dimmer.set(0.5)
washes.color.set('blue')
```

Setting an attribute that only some members have is a type error on the group. Use `.where()` to narrow first: `all.where(f => f.has('pan')).pan.set(0)`.

## Queries

```ts
import { select } from '@iridian-dmx/sdk'

select({ tag: 'upstage' })
select({ tag: 'upstage', has: 'dimmer' }).dimmer.set(0.5)
select({ id: ['wash1', 'wash2'], has: 'dimmer' })
select({ type: MovingWash })
select({ has: ['pan', 'tilt'] })               // anything that moves
select({ has: 'color', cells: true })          // the cells of LED bars, rather than the bars
select({ region: { x: [-5, 0] } })             // stage-right half
washes.where(f => f.position.y > 5)
```

A selection by `has` or `type` has those attributes. Others have none until you ask, as their fixtures may have nothing in common.

Queries are **live**. They are re-evaluated when the rig changes on reload, so a selection by tag picks up fixtures you add later, even further down in the code.

## Ordering

Effects that spread across fixtures (fans, chases) need an order. By default a group keeps the order you gave it.

```ts
washes.leftToRight()          // by x
washes.frontToBack()          // by z
washes.byDistance([0, 0, 0])  // from a point
washes.reversed()
washes.mirrored()             // outside-in: [1,2,3,4] → index [0,1,1,0]
washes.byPatch()
bars.cells().leftToRight()    // the cells of LED bars, rather than the bars
```

Each of these returns a new ordered view. The original group is unchanged.

A function that sets an attribute can use a fixture's place in the order:

```ts
washes.leftToRight().dimmer.set(({ index, count }) => (index + 1) / count)
```

## Using groups in the UI

Groups appear in the programmer's selection list. What is selected there stands out in the [3D view](stage.md), and the other way round. See [Show Lock](show-lock.md) for what the programmer can do while locked.
