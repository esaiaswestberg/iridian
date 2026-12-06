# Groups & selection

## Static groups

```ts
import { group } from '@iridian/sdk'

export const washes = group('washes', [wash1, wash2, wash3, wash4])
export const all    = group('all', [washes, spots, pars])   // groups can nest; result is flattened
```

A group behaves like a fixture: it exposes the attributes *every* member supports, typed as the intersection.

```ts
washes.dimmer.set(0.5)
washes.color.set('blue')
```

Setting an attribute that only some members have is a type error on the group. Use `.where()` to narrow first (below).

## Queries

```ts
import { select } from '@iridian/sdk'

select({ tag: 'upstage' })
select({ type: MacAura })
select({ has: 'pan' })                         // anything that moves
select({ region: { x: [-5, 0] } })             // stage-right half
washes.where(f => f.position.y > 5)
```

Queries are **live**. They are re-evaluated when the rig changes on reload, so a selection by tag picks up fixtures you add later.

## Ordering

Effects that spread across fixtures (fans, chases) need an order. By default a group keeps the order you gave it.

```ts
washes.leftToRight()          // by x
washes.frontToBack()          // by z
washes.byDistance([0, 0, 0])  // from a point
washes.reversed()
washes.mirrored()             // outside-in: [1,2,3,4] → index [0,1,1,0]
washes.byPatch()
```

Each of these returns a new ordered view. The original group is unchanged.

## Using groups in the UI

Groups appear in the programmer's selection list and can be selected in the 3D view. See [Show Lock](show-lock.md) for what the programmer can do while locked.
