import { defineFixture, fixture, group, type AnyFixture } from '../src'

const cell = (cell: number) =>
  [
    { name: `Red ${cell}`, attribute: 'color.red', cell },
    { name: `Green ${cell}`, attribute: 'color.green', cell },
  ] as const

const Bar = defineFixture({
  name: 'Bar',
  manufacturer: 'Test',
  shape: 'bar',
  cells: { columns: 2, spacing: 0.1 },
  modes: {
    pixels: [{ name: 'Strobe', attribute: 'strobe' }, ...cell(0), ...cell(1)],
    simple: [{ name: 'Dimmer', attribute: 'dimmer' }],
  },
})

const bar = fixture(Bar, { id: 'bar', patch: '1.1', mode: 'pixels' })
// The fixture has the attributes of its cells, but not the other way around.
bar.color.set('red')
bar.dimmer.set(1)
bar.strobe.set('open')
for (const cell of bar.cells) {
  cell.color.set('red')
  cell.dimmer.set(1)
  cell.position.x satisfies number
  // @ts-expect-error: only all of it can
  void cell.strobe
}
bar.cells satisfies readonly AnyFixture[]
// @ts-expect-error: cells have none
bar.pan.set(0)

const simple = fixture(Bar, { id: 'simple', patch: '1.11', mode: 'simple' })
simple.cells satisfies readonly []
// @ts-expect-error: this mode has no cells
void simple.cells[0].color

const bars = group('bars', [bar, bar])
bars.strobe.set('open')
bars.cells().leftToRight().color.set('red')
// @ts-expect-error: only all of it can
void bars.cells().strobe
// @ts-expect-error: the other does not have it
void group('both', [bar, simple]).cells().color
group('both', [bar, simple]).cells().dimmer.set(1)
