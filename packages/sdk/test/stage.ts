import { defineFixture, fixture } from '../src'
import { box, deck, screen, stage, truss, type Truss } from '../src/stage'

const Dimmer = defineFixture({
  name: 'Dimmer',
  manufacturer: 'Test',
  shape: 'dimmer',
  modes: { '1ch': [{ name: 'Dimmer', attribute: 'dimmer' }] },
})

stage.floor({ width: 12, depth: 8 })
deck({ position: [0, 0, -2], size: [4, 0.6, 2], name: 'Drum riser' })
box({ position: { x: 5, y: 0, z: 0 }, rotation: [0, 45, 0], size: [1, 2, 1] })
screen({ position: [0, 4, -7.5], size: [8, 4.5] })
// @ts-expect-error A screen has no depth.
screen({ position: [0, 4, -7.5], size: [8, 4.5, 1] })
// @ts-expect-error It needs a size.
deck({ position: [0, 0, 0] })

const front: Truss = truss({ from: [-6, 6, 1], to: [6, 6, 1], profile: 'triangle-30' })
// @ts-expect-error There is no such profile.
truss({ from: [-6, 6, 1], to: [6, 6, 1], profile: 'box' })

fixture(Dimmer, { id: 'a', patch: '1.1', on: front.at(0.25) })
// @ts-expect-error It is either in a position or on something.
fixture(Dimmer, { id: 'b', patch: '1.2', on: front.at(0.25), position: [0, 0, 0] })
// @ts-expect-error It needs a place on it.
fixture(Dimmer, { id: 'c', patch: '1.3', on: front })
