import { surface } from '@iridian-dmx/sdk'

/** What the operator uses. */
export const desk = surface('Desk', { grid: [8, 4] })

export const master = desk.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })

export const back = desk.button('Back', { at: [1, 0], mode: 'trigger', key: 'b' })
// For rehearsals: straight to the top of the show, or to the soliloquy.
export const preset = desk.button('Preset', { at: [1, 1], mode: 'trigger', key: 'p' })
export const soliloquy = desk.button('Soliloquy', { at: [1, 2], mode: 'trigger' })
export const release = desk.button('Release', { at: [1, 3], mode: 'trigger', key: 'r' })
