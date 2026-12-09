import { midi, osc } from '@iridian-dmx/sdk'
import { aim, blinder, master, move, next, parLevel, speed, washLevel } from './surface'

// A Korg nanoKONTROL2, as it comes from the factory. `iridian.json` says which device 'Controller'
// is, and other controllers have other numbers. To find them out:
//
//   controller.onMessage((message) => console.log(message))
const controller = midi('Controller')

// The first three faders, and the first knob.
controller.cc(1, 0).bind(master)
controller.cc(1, 1).bind(parLevel)
controller.cc(1, 2).bind(washLevel)
controller.cc(1, 16).bind(speed)

// Its other knobs have no control of their own.
controller.cc(1, 17).onChange((value) => {
  aim.value = { ...aim.value, x: (value - 0.5) * 180 }
})
controller.cc(1, 18).onChange((value) => {
  aim.value = { ...aim.value, y: (value - 0.5) * 90 }
})

// The buttons in the first columns. Their lights show what is on, if the Korg Kontrol Editor has
// 'LED Mode' set to 'External'.
controller.cc(1, 32).bind(move, { feedback: true })
controller.cc(1, 33).bind(blinder, { feedback: true })
controller.cc(1, 41).bind(next) // play

// The same for TouchOSC and the like. These show where controls are.
osc('/master').bind(master)
osc('/pars').bind(parLevel)
osc('/washes').bind(washLevel)
osc('/move').bind(move)
osc('/blinder').bind(blinder)
osc.on('/next/*', () => {
  next.press()
  next.release()
})
