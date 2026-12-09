import { surface } from '@iridian-dmx/sdk'

export const main = surface('Main', { grid: [4, 4] })

export const play = main.button('Play', { at: [0, 0], size: [2, 2], mode: 'trigger', key: 'Space' })
export const start = main.button('Start', { at: [0, 2], mode: 'trigger', key: 's' })
export const verse = main.button('Verse', { at: [1, 2], mode: 'trigger', key: 'v' })
export const chorus = main.button('Chorus', { at: [0, 3], mode: 'trigger', key: 'c' })
