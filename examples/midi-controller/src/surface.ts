import { surface } from '@iridian-dmx/sdk'

const main = surface('Main', { grid: [8, 5] })

export const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
export const parLevel = main.fader('Pars', { at: [1, 0], size: [1, 4], default: 0.8 })
export const washLevel = main.fader('Washes', { at: [2, 0], size: [1, 4], default: 0.5 })
export const speed = main.encoder('Speed', { at: [3, 0], range: [0, 2], default: 0.5, unit: 'Hz' })
export const aim = main.xy('Aim', { at: [4, 0], size: [2, 2], x: [-90, 90], y: [-45, 45] })
export const tint = main.colorPicker('Tint', { at: [6, 0], size: [2, 2], default: 'blue' })

export const move = main.button('Move', { at: [3, 1], mode: 'toggle', key: 'm' })
// Lights that are very bright do not come back on by themselves.
export const blinder = main.button('Blinder', { at: [3, 2], key: 'b', persist: false })
export const next = main.button('Next colour', { at: [3, 3], mode: 'trigger', key: 'Space' })
