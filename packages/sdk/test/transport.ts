import { computed, onChange, transport, type Signal, type Transport } from '../src'

transport satisfies Transport
transport.source = 'internal'
transport.source = 'artnet-tc'
// @ts-expect-error: not a source
transport.source = 'smpte'
transport.frameRate = 30
transport.frameRate = '29.97df'
// @ts-expect-error: not a frame rate
transport.frameRate = 29.97
transport.freewheel = 2

transport.position satisfies Signal<number>
transport.timecode satisfies Signal<string>
transport.playing satisfies Signal<boolean>
// @ts-expect-error: use seek()
transport.position.value = 5
computed(() => transport.position.value * 2)
onChange(transport.playing, (playing) => playing satisfies boolean)

transport.play()
transport.pause()
transport.seek('00:01:00:00')
transport.seek(12.5)
// @ts-expect-error: where to?
transport.seek()
