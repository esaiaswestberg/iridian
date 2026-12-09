import { surface } from '@iridian-dmx/sdk'

export const main = surface('Main', { grid: [8, 4] })

export const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
export const fxLevel = main.fader('Effects', { at: [1, 0], size: [1, 4], default: 1 })

export const tap = main.button('Tap', { at: [2, 0], mode: 'trigger', key: 't' })
export const speed = main.encoder('Speed', { at: [2, 1], range: [0.25, 4], default: 1, step: 0.25 })
// Nothing flashes by itself when the project is opened.
export const strobeButton = main.button('Strobe', { at: [2, 2], key: 's', persist: false })
export const release = main.button('Release', { at: [2, 3], mode: 'trigger', key: 'r' })

export const waveButton = main.button('Wave', { at: [3, 0], mode: 'toggle', key: 'w' })
export const swayButton = main.button('Sway', { at: [3, 1], mode: 'toggle', key: 'y' })
export const shimmerButton = main.button('Shimmer', { at: [3, 2], mode: 'toggle', key: 'h' })
export const back = main.button('Back', { at: [3, 3], mode: 'trigger', key: 'b' })
