# Code primer (for lighting designers)

Iridian shows are written in **TypeScript**, JavaScript with type annotations. You only need a small part of the language. This page covers it.

## Files and imports

A project is a folder of `.ts` files. Each file can **export** things for other files to **import**:

```ts
// rig.ts
import { fixture } from '@iridian-dmx/sdk'
import { RgbPar } from '@iridian-dmx/fixtures-generic'

export const par1 = fixture(RgbPar, { id: 'par1', universe: 1, address: 1, mode: '3ch' })
```

```ts
// controls.ts
import { surface } from '@iridian-dmx/sdk'
import { par1 } from './rig'

const main = surface('Main')
const level = main.fader('Par 1', { at: [0, 0] })
par1.dimmer.set(() => level.value)
```

<!--
```ts
import { effect, fixture, group, square, surface } from '@iridian-dmx/sdk'
import { RgbPar } from '@iridian-dmx/fixtures-generic'

const washes = group('washes', [fixture(RgbPar, { id: 'wash1', universe: 2, address: 1, mode: '3ch' })])
const desk = surface('Desk')
const master = desk.fader('Master', { at: [0, 0] })
const button = desk.button('Strobe', { at: [1, 0] })
const strobe = effect('Strobe', { target: washes, attributes: { dimmer: square({ beats: 0.25 }) } })
```
-->

## Values

```ts
const universe = 1             // number
const name = 'Front wash'      // text (string)
const on = true                // boolean
const pos = [0, 6, -2]         // array: [x, y, z] in metres
const opts = { universe: 1, address: 17 }   // object
```

`const` means the name always refers to the same thing. You'll rarely need `let`.

## Functions

Most of Iridian is "when X happens, do Y" or "this value is computed from that value". Both use **arrow functions**:

```ts
const half = () => master.value * 0.5                     // takes nothing and returns a number
const report = (v: number) => console.log('fader moved', v)  // takes v and does something
```

The `: number` says what `v` is. Where Iridian calls the function, it already knows, and you can leave it out.

So:

```ts
washes.dimmer.set(() => master.value)   // dimmer is always master's value
master.onChange((v) => report(v))       // whenever the fader moves
button.onPress(() => strobe.start())    // when pressed, start the strobe
```

## Loops for many fixtures

```ts
const pars = [1, 2, 3, 4, 5, 6].map(i =>
  fixture(RgbPar, { id: `par${i}`, universe: 1, address: 1 + (i - 1) * 3, mode: '3ch' })
)
```

`.map` turns each number into a fixture. The backtick string `` `par${i}` `` inserts `i`, producing `par1`, `par2`, and so on.

## Types help you

When you type `par1.` the editor lists everything that fixture can do. If you misspell an attribute or pass the wrong kind of value, the editor underlines it *before* you hit save. In Programming mode, code with type errors still loads, and the errors are shown as warnings. In Show Lock, saved changes wait until you **Apply** them, and Apply refuses them while there are type errors.

## When something goes wrong

If your code throws an error, Iridian keeps the lights running on the last working version and shows the error with the file and line. Fix it and save, and the change applies (in Show Lock, once you press **Apply**).
