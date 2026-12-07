import { signal } from '../src'

const level = signal(0)
const id = setTimeout(() => (level.value = 1), 500)
id satisfies number
clearTimeout(id)
clearTimeout(undefined)
clearInterval(setInterval(() => {}, 100))
setTimeout(() => {})
// @ts-expect-error: not a time
setTimeout(() => {}, '500 ms')
// @ts-expect-error: not a timer
clearTimeout('all')
