// Writes a 50-module sample show, with stand-in SDK typings that follow docs/guide.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs'

export const project = new URL('./project/', import.meta.url).pathname

const sdk = `
export type Color = string | { r: number; g: number; b: number }
export interface Signal<T> { readonly value: T }
export interface Control<T> extends Signal<T> { value: T; onChange(fn: (v: T, prev: T) => void): void }
export type Source<T> = T | (() => T) | Generator<T>
export interface Generator<T> {
  fan(order?: Selection<any>): Generator<T>; offset(n: number): Generator<T>; scale(a: number, b: number): Generator<T>
  reverse(): Generator<T>; every(n: number): Generator<T>; blocks(n: number): Generator<T>
}
export interface Attribute<T> { set(source: Source<T>): void; readonly output: T }
export interface AttributeTypes {
  dimmer: number; pan: number; tilt: number; zoom: number; focus: number; iris: number; frost: number
  strobe: number | 'open' | 'closed'; gobo: string | number; prism: number; fog: number; fan: number
  'color.red': number; 'color.green': number; 'color.blue': number; 'color.white': number
}
export interface Channel { readonly name: string; readonly attribute?: keyof AttributeTypes }
export interface Definition { readonly name: string; readonly manufacturer: string; readonly modes: Record<string, readonly Channel[]> }
type Names<D extends Definition> = NonNullable<D['modes'][keyof D['modes']][number]['attribute']>
type Attributes<N extends keyof AttributeTypes> =
  { readonly [K in Exclude<N, \`color.\${string}\`>]: Attribute<AttributeTypes[K]> } & (Extract<N, \`color.\${string}\`> extends never ? {} : { readonly color: Attribute<Color> })
export type Fixture<D extends Definition> = Attributes<Names<D>> & { readonly id: string; raw(c: number | D['modes'][keyof D['modes']][number]['name']): Attribute<number> }
export type Selection<D extends Definition> = Attributes<Names<D>> & { leftToRight(): Selection<D>; readonly length: number }
export declare function defineFixture<const D extends Definition>(d: D): D
export declare function fixture<D extends Definition>(d: D, o: { id: string; patch: \`\${number}.\${number}\`; mode: keyof D['modes'] & string; position?: [number, number, number]; tags?: string[] }): Fixture<D>
export declare function group<D extends Definition>(name: string, fixtures: Fixture<D>[]): Selection<D>
export interface Surface {
  fader(label: string, o: { at: [number, number]; size?: [number, number]; range?: [number, number]; default?: number }): Control<number>
  select<const T extends string>(label: string, o: { at: [number, number]; options: readonly T[] }): Control<T>
}
export declare function surface(name: string, o: { grid: [number, number] }): Surface
export declare function sine<T = number>(o: { bpm?: number | Signal<number>; beats?: number; from?: T; to?: T }): Generator<T>
export declare function computed<T>(fn: () => T): Signal<T>
export declare function effect<D extends Definition>(name: string, o: { target: Selection<D>; layer?: string; attributes: { [K in keyof Attributes<Names<D>>]?: Attributes<Names<D>>[K] extends Attribute<infer T> ? Source<T> : never } }): { start(): void; stop(): void }
`

export function generate() {
  rmSync(project, { recursive: true, force: true })
  mkdirSync(`${project}src`, { recursive: true })
  mkdirSync(`${project}sdk`)
  writeFileSync(`${project}sdk/index.d.ts`, sdk)
  writeFileSync(
    `${project}tsconfig.json`,
    JSON.stringify({
      compilerOptions: {
        strict: true,
        noEmit: true,
        target: 'ES2023',
        module: 'ESNext',
        moduleResolution: 'bundler',
        lib: ['ES2023'],
        types: [],
        // The SDK's typings ship inside Iridian, so nothing needs installing.
        paths: { '@iridian-dmx/sdk': [`${project}sdk/index.d.ts`] },
      },
      include: ['src'],
    }),
  )
  const write = (name, text) => writeFileSync(`${project}src/${name}.ts`, text)
  const attrs = [
    'dimmer',
    'pan',
    'tilt',
    'zoom',
    'color.red',
    'color.green',
    'color.blue',
    'strobe',
    'gobo',
    'focus',
  ]
  let defs = `import { defineFixture } from '@iridian-dmx/sdk'\n`
  for (let i = 0; i < 24; i++) {
    const channels = (n) =>
      attrs
        .slice(0, n)
        .map((a, c) => `{ name: 'Ch${c}', attribute: '${a}' }`)
        .join(', ')
    defs += `export const Head${i} = defineFixture({ name: 'Head ${i}', manufacturer: 'Acme', modes: { Basic: [${channels(8)}], Extended: [${channels(10)}] } })\n`
  }
  write('definitions', defs)
  write(
    'surfaces',
    `import { surface } from '@iridian-dmx/sdk'\nexport const main = surface('Main', { grid: [12, 8] })\nexport const master = main.fader('Master', { at: [0, 0] })\nexport const look = main.select('Look', { at: [1, 0], options: ['warm', 'cold'] })\n`,
  )
  let index = ''
  for (let m = 0; m < 47; m++) {
    index += `import './part${m}'\n`
    let s = `import { computed, effect, fixture, group, sine } from '@iridian-dmx/sdk'\nimport { Head${m % 24} } from './definitions'\nimport { look, master } from './surfaces'\n`
    if (m) s += `import { level as before } from './part${m - 1}'\n`
    s += `export const level = computed(() => master.value * ${m ? 'before.value' : '1'})\n`
    for (let g = 0; g < 8; g++)
      s += `const heads${g} = group('heads${m}-${g}', [1, 2, 3, 4].map((i) => fixture(Head${m % 24}, { id: \`h${m}-${g}-\${i}\`, patch: \`${m + 1}.\${i * 16}\`, mode: 'Extended', position: [i, 6, ${g}], tags: ['wash'] })))
heads${g}.dimmer.set(() => level.value)
heads${g}.color.set(() => (look.value === 'warm' ? 'orange' : { r: 0, g: 0.2, b: 1 }))
export const wave${g} = effect('Wave ${m}-${g}', { target: heads${g}.leftToRight(), attributes: { dimmer: sine({ bpm: level, from: 0, to: 1 }).fan().offset(0.25), pan: () => level.value * 90, strobe: 'open' } })
`
    write(`part${m}`, s)
  }
  write('main', index)
}
