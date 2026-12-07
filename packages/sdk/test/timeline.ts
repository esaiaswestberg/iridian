import { at, between, type Marker, tempo, transport } from '../src'

at('00:00:12:00', () => transport.pause())
at(30.5, () => {}, { chase: false })
between('00:01:00:00', 90, () => {})
between(1, 2, () => {}, { chase: false })
// @ts-expect-error: when?
at(() => {})
// @ts-expect-error: until when?
between(1, () => {})

transport.marker('chorus', '00:00:58:00') satisfies Marker
transport.marker('verse', { bar: 9 })
// Projects do not have `noUncheckedIndexedAccess`.
const chorus = transport.markers.chorus as Marker
at(chorus, () => {})
at({ bar: 17 }, () => {})
at({ bar: 17, beat: 3 }, () => {})
// @ts-expect-error: of which bar?
at({ beat: 3 }, () => {})
transport.seek(chorus)
transport.tempoMap([
  { at: 0, bpm: 128 },
  { at: '00:02:10:00', bpm: 140 },
])
tempo.source = 'timeline'
// @ts-expect-error: not a source
tempo.source = 'sundial'
tempo.source = 'midi-clock'
tempo.midiClockDevice = 'APC40'
