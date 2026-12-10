# @iridian-dmx/fixtures-generic

Generic fixture types for [Iridian](https://github.com/esaiaswestberg/iridian), a DMX lighting app for macOS in which your show is code. They are like many real fixtures, so you can start a show before you know exactly what you will have, or use them for fixtures that no library has.

```ts
import { fixture } from '@iridian-dmx/sdk'
import { RgbwPar, ledBar } from '@iridian-dmx/fixtures-generic'

const par = fixture(RgbwPar, { id: 'par1', universe: 1, address: 1, mode: '5ch' })
par.dimmer.set(1)
par.color.set('orange')

const bar = fixture(ledBar(16), { id: 'bar', universe: 2, address: 1, mode: 'rgb' })
bar.cells[0].color.set('red')
```

## Fixtures

| Fixture | Modes | Channels |
| --- | --- | --- |
| `Dimmer` | `1ch` | Dimmer |
| `RgbPar` | `3ch`, `4ch` | Red, green, blue; `4ch` starts with a dimmer |
| `RgbwPar` | `4ch`, `5ch` | Red, green, blue, white; `5ch` starts with a dimmer |
| `RgbaPar` | `4ch`, `5ch` | Red, green, blue, amber; `5ch` starts with a dimmer |
| `RgbwauvPar` | `6ch`, `7ch` | Red, green, blue, white, amber, UV; `7ch` starts with a dimmer |
| `MovingWash` | `11ch` | Pan, pan fine, tilt, tilt fine, dimmer, strobe, red, green, blue, white, zoom |
| `MovingSpot` | `10ch` | A moving head with a wheel of 7 colours, 3 gobos, a shutter, focus and the rest |
| `Hazer` | `1ch`, `2ch` | Fog; `2ch` adds a fan |
| `SmokeMachine` | `1ch`, `2ch` | Smoke; `2ch` adds a fan |
| `ledBar(cells)` | `rgb`, `rgbw` | A bar one metre long with 1–128 cells, each with red, green and blue, and white in `rgbw` |

Check your fixture's manual for the order of its channels. If it differs, define your own type with `defineFixture` from `@iridian-dmx/sdk`, or import it from the Open Fixture Library, GDTF or QLC+ in Iridian.

## Installing

Projects made with `npx @iridian-dmx/create my-show` have it already. Otherwise:

```bash
npm install --save-dev @iridian-dmx/sdk @iridian-dmx/fixtures-generic
```

It needs `@iridian-dmx/sdk` of the same version.

## Documentation

- [Fixtures](https://github.com/esaiaswestberg/iridian/blob/main/docs/guide/fixtures.md), including defining your own
- [Fixture libraries](https://github.com/esaiaswestberg/iridian/blob/main/docs/guide/fixture-libraries.md)
- [The API reference](https://esaiaswestberg.github.io/iridian/)

## Licence

MIT, so that your shows can have any licence.
