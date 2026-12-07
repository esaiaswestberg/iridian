import { at, between, transport } from '../src'

at('00:00:12:00', () => transport.pause())
at(30.5, () => {}, { chase: false })
between('00:01:00:00', 90, () => {})
between(1, 2, () => {}, { chase: false })
// @ts-expect-error: when?
at(() => {})
// @ts-expect-error: until when?
between(1, () => {})
