import { effect, gen, group, releaseAll, signal, sine, steps, surface, type Effect } from '../src'
import { head, par } from './rig'

const pars = group('effect pars', [par])
const wave: Effect = effect('Wave', {
  target: pars.leftToRight(),
  layer: 'fx',
  attributes: {
    dimmer: sine({ beats: 2 }).fan(),
    color: steps(['red', 'blue'], { beats: 4 }),
  },
  fadeIn: 1,
  fadeOut: 2,
  size: signal(1),
  speed: () => 2,
  bpm: 90,
  keepRunningOnReload: false,
})
effect('Single', { target: head, attributes: { pan: ({ beat }) => beat, gobo: steps(['Dots']) } })
effect('Custom', { target: head, attributes: { dimmer: gen(({ index }) => index), gobo: 'Open' } })
effect('Waves', { target: pars, attributes: { color: sine({ from: 'red', to: 'blue' }) } })

const running: boolean = wave.running
wave.start()
wave.stop()
wave.toggle()
releaseAll()
releaseAll(2)
wave.speed = signal(2)
wave.size = wave.size / 2
const main = surface('effects')
const speed = main.fader('Speed', { at: [0, 0], range: [60, 180] })
wave.bpm = speed
main.button('a', { at: [0, 1] }).bind(wave)
main.button('b', { at: [0, 2], mode: 'toggle' }).bind(wave)
main.button('c', { at: [0, 3], mode: 'trigger' }).bind(wave)

// @ts-expect-error: pars do not move
effect('x', { target: pars, attributes: { pan: sine() } })
// @ts-expect-error: not a colour
effect('x', { target: pars, attributes: { color: sine({ from: 0 }) } })
// @ts-expect-error: no such gobo
effect('x', { target: head, attributes: { gobo: steps(['Stars']) } })
// @ts-expect-error: it needs a target
effect('x', { attributes: { dimmer: sine() } })
// @ts-expect-error: use start()
wave.running = true
// @ts-expect-error: not an effect
main.button('d', { at: [0, 4] }).bind(speed)
console.log(running)
