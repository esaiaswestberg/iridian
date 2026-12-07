import { computed, fixture, group, layer, output, surface, type Layer } from '../src'
import { Dimmer } from './rig'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })
const all = group('all', [front])
const master = surface('Main').fader('Master', { at: [0, 0] })

const fx: Layer = layer('fx')
layer('a', { priority: 1 })
layer('b', { priority: 1, blend: 'add', attributes: ['dimmer', 'pan'], level: 0.5 })
layer('c', { priority: 1, level: master })
layer('d', { priority: 1, level: () => master.value / 2 })
// @ts-expect-error: no such blend
layer('e', { priority: 1, blend: 'max' })
// @ts-expect-error: no such attribute
layer('f', { priority: 1, attributes: ['brightness'] })

front.dimmer.set(1, { layer: fx })
front.dimmer.set(master, { layer: 'fx' })
all.dimmer.set(() => 1, { layer: fx })
front.dimmer.release()
all.dimmer.release({ layer: fx, fade: 2 })
// @ts-expect-error: not a layer
front.dimmer.set(1, { layer: 1 })
// @ts-expect-error: not a time
front.dimmer.release({ fade: '2s' })

fx.level = 0.5
fx.level = master
fx.level = computed(() => 1)
fx.level satisfies number
fx.release()
fx.release(1)
output.grandMaster = master
output.grandMaster satisfies number
// @ts-expect-error: not a number
output.grandMaster = 'full'
