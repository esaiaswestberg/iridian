// Never run. `pnpm typecheck` fails if any of this has the wrong type, or if a line that should be
// an error is not.

import { fixture } from '@iridian-dmx/sdk'

import {
  Dimmer,
  Hazer,
  ledBar,
  MovingSpot,
  MovingWash,
  RgbaPar,
  RgbPar,
  RgbwauvPar,
  RgbwPar,
  SmokeMachine,
} from '../src'

const dimmer = fixture(Dimmer, { id: 'a', patch: '1.1' })
dimmer.dimmer.set(1)
// @ts-expect-error: no colour
void dimmer.color

fixture(RgbPar, { id: 'a', patch: '1.1', mode: '3ch' }).dimmer.set(1)
fixture(RgbwPar, { id: 'a', patch: '1.1', mode: '5ch' }).color.set('red')
fixture(RgbaPar, { id: 'a', patch: '1.1', mode: '4ch' }).color.set('amber')
fixture(RgbwauvPar, { id: 'a', patch: '1.1', mode: '7ch' }).color.set('red')
// @ts-expect-error: no such mode
fixture(RgbPar, { id: 'a', patch: '1.1', mode: '5ch' })

const wash = fixture(MovingWash, { id: 'a', patch: '1.1' })
wash.pan.set(90)
wash.tilt.set(-45)
wash.zoom.set(20)
wash.strobe.set(10)
wash.color.set('red')
// @ts-expect-error: no gobos
void wash.gobo

const spot = fixture(MovingSpot, { id: 'a', patch: '1.1' })
spot.color.set('blue')
spot.gobo.set('Stars')
spot.control.set('reset')
// @ts-expect-error: no such gobo
spot.gobo.set('Moon')
// @ts-expect-error: no zoom
void spot.zoom

const hazer = fixture(Hazer, { id: 'a', patch: '1.1', mode: '2ch' })
hazer.fog.set(0.2)
hazer.fan.set(0.5)
// @ts-expect-error: no fan in this mode
void fixture(SmokeMachine, { id: 'a', patch: '1.1', mode: '1ch' }).fan
// @ts-expect-error: not a light
void hazer.dimmer

const bar = fixture(ledBar(16), { id: 'a', patch: '1.1', mode: 'rgb' })
bar.color.set('red')
for (const cell of bar.cells) {
  cell.color.set('blue')
  cell.dimmer.set(0.5)
  // @ts-expect-error: it does not move
  void cell.pan
}
// @ts-expect-error: no such mode
fixture(ledBar(16), { id: 'a', patch: '1.1', mode: '48ch' })
