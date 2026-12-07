import { fixture, osc, surface, type OscMessage, type OscSignal } from '../src'
import { Dimmer } from './rig'

const front = fixture(Dimmer, { id: 'front', universe: 1, address: 1 })
const main = surface('Main')
const master = main.fader('Master', { at: [0, 0] })
const go = main.button('Go', { at: [1, 0], mode: 'trigger' })
const mode = main.select('Mode', { at: [2, 0], options: ['a', 'b'] })

front.dimmer.set(osc('/front'))
osc('/front') satisfies OscSignal
const unbind: () => void = osc('/main/master').bind(master)
unbind()
osc('/main/master').bind(master, { range: [0, 100], feedback: '192.168.1.20:9001' })
osc('/go').bind(go, { feedback: false })
const stop: () => void = osc.on('/cue/*/go', (message: OscMessage) => {
  const [first] = message.args
  if (typeof first === 'number') console.log(first * 2)
  // @ts-expect-error: it may be something else
  console.log(first * 2)
})
stop()
osc.send('192.168.1.20:53000', '/go')
osc.send('192.168.1.20:53000', '/go', [1, 'x', true, osc.float(1)])

// @ts-expect-error: only others can change it
osc('/front').value = 1
// @ts-expect-error: that is not a number
osc('/mode').bind(mode)
// @ts-expect-error: a range has two ends
osc('/main/master').bind(master, { range: [0] })
// @ts-expect-error: what is sent is a list
osc.send('192.168.1.20:53000', '/go', 1)
// @ts-expect-error: there is no such kind of value
osc.send('192.168.1.20:53000', '/go', [{}])
