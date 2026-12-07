import { surface } from '../src'

const main = surface('Main', { grid: [12, 8], color: '#7a3cff' })
surface('Plain')
main.name satisfies string
main.label('Washes', { at: [0, 4] })
main.label('Spots', { at: [1, 4], size: [2, 1] })
// @ts-expect-error: not two numbers
surface('Other', { grid: [12] })
// @ts-expect-error: not a colour
surface('Other', { color: 'purple' })
// @ts-expect-error: it has to be somewhere
main.label('Lost', {})
// @ts-expect-error: it has to be somewhere
main.label('Lost')
// @ts-expect-error: three numbers
main.label('Deep', { at: [0, 0, 0] })
// @ts-expect-error: a text has no value
void main.label('Text', { at: [0, 0] }).value
