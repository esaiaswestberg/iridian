import { computed, signal, tempo, type Signal } from '@iridian/sdk'

tempo.bpm = 128
tempo.bpm = signal(90)
tempo.bpm = (): number => 60 + tempo.beat
tempo.bpm = tempo.bpm + 1
tempo.beatsPerBar = 3
tempo.tap()
const half: Signal<number> = computed(() => tempo.bpm / 2 + tempo.value + tempo.beat)
half.onChange((value) => console.log(value))
tempo.onChange((bpm: number) => console.log(bpm))
const stop: () => void = tempo.onBeat(({ beat, bar, phase }) => console.log(beat + bar + phase))
stop()
tempo.onBar((beat) => console.log(beat.bar))
// @ts-expect-error: not a tempo
tempo.bpm = 'fast'
// @ts-expect-error: use bpm
tempo.value = 90
// @ts-expect-error: only time changes it
tempo.beat = 0
