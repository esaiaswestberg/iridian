import './controller'
import { pars, washes } from './rig'
import { aim, blinder, master, move, next, parLevel, speed, tint, washLevel } from './surface'

pars.dimmer.set(() => (blinder.value ? 1 : parLevel.value * master.value))
pars.color.set(() => (blinder.value ? 'white' : tint.value))

washes.dimmer.set(() => washLevel.value * master.value)
washes.color.set(tint)
washes.pan.set(({ time }) => {
  const swing = move.value ? Math.sin(time * speed.value * 2 * Math.PI) * 30 : 0
  return aim.value.x + swing
})
washes.tilt.set(() => aim.value.y)

const colors = ['blue', 'magenta', 'amber', 'cyan'] as const
let color = 0
next.onPress(() => {
  color = (color + 1) % colors.length
  tint.value = colors[color] ?? 'blue'
})
