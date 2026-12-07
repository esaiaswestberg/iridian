import { bridge, checkNumber, clamp } from './bridge'
import type { EmitterName } from './definition'

/**
 * A colour of light. Create one with {@link rgb}, {@link hsv}, {@link kelvin} or {@link color}.
 *
 * Its parts are amounts of light, from 0 to 1: twice the number is twice the light. Those of colour
 * codes and {@link rgb} are not.
 */
export class Color {
  /** @internal */
  constructor(
    readonly red: number,
    readonly green: number,
    readonly blue: number,
    /** Levels of certain emitters, instead of what the colour would need. */
    readonly emitters: EmitterLevels = {},
  ) {}

  /**
   * The same colour, but with certain emitters set to a level from 0 to 1. Use it for what is not
   * part of a colour:
   *
   * ```ts
   * par.color.set(color('blue').with({ uv: 1 }))
   * ```
   */
  with(emitters: EmitterLevels): Color {
    const levels: { [E in EmitterName]?: number } = { ...this.emitters }
    for (const [name, level] of Object.entries(emitters)) {
      if (!emitterNames.includes(name as EmitterName)) {
        throw new Error(`There is no emitter '${name}', only ${emitterNames.join(', ')}`)
      }
      checkNumber(level, `The level of the emitter '${name}'`)
      levels[name as EmitterName] = clamp(level, 0, 1)
    }
    return new Color(this.red, this.green, this.blue, levels)
  }
}

/** In the order of `EmitterKind` in crates/iridian-fixtures/src/path.rs. */
export const emitterNames: readonly EmitterName[] = [
  'red',
  'green',
  'blue',
  'white',
  'warmWhite',
  'coolWhite',
  'amber',
  'lime',
  'uv',
]

export type EmitterLevels = { readonly [E in EmitterName]?: number }

/** As colour codes. These are lights, so `green` is all of it, unlike in CSS. */
const names = {
  white: 'ffffff',
  black: '000000',
  red: 'ff0000',
  orange: 'ff8000',
  amber: 'ffbf00',
  yellow: 'ffff00',
  lime: 'bfff00',
  green: '00ff00',
  turquoise: '00ffbf',
  cyan: '00ffff',
  azure: '0080ff',
  blue: '0000ff',
  indigo: '4000ff',
  violet: '8000ff',
  purple: 'bf00ff',
  magenta: 'ff00ff',
  pink: 'ff80c0',
  rose: 'ff0080',
  lavender: 'c0a0ff',
} as const

export type ColorName = keyof typeof names

/** A colour, its name or its code, such as `'red'` or `'#ff8800'`. */
export type ColorInput = Color | ColorName | `#${string}`

/** A colour from its name or its code, such as `'red'` or `'#ff8800'`. */
export function color(input: ColorInput): Color {
  if (input instanceof Color) return input
  const cached = parsed.get(input)
  if (cached) return cached
  const color = parse(input)
  parsed.set(input, color)
  return color
}

/** Named colours and codes are often used in every frame. */
const parsed = new Map<string, Color>()

function parse(input: string): Color {
  if (typeof input === 'string') {
    let code = Object.hasOwn(names, input) ? names[input as ColorName] : input.replace(/^#/, '')
    const isCode = input.startsWith('#') || Object.hasOwn(names, input)
    if (/^[\da-f]{3}$/i.test(code)) code = code.replace(/./g, '$&$&')
    if (isCode && /^[\da-f]{6}$/i.test(code)) {
      const part = (at: number) => parseInt(code.slice(at, at + 2), 16) / 255
      return rgb(part(0), part(2), part(4))
    }
  }
  throw new Error(
    `A colour must be a name such as 'red' or a code such as '#ff8800', not ${bridge().inspect(input)}`,
  )
}

/** A colour from its red, green and blue as they are on a screen, from 0 to 1. */
export function rgb(red: number, green: number, blue: number): Color {
  checkNumber(red, 'Red')
  checkNumber(green, 'Green')
  checkNumber(blue, 'Blue')
  return new Color(toLight(red), toLight(green), toLight(blue))
}

/**
 * A colour from its hue, saturation and value.
 *
 * @param hue In degrees: 0 is red, 120 is green and 240 is blue.
 * @param saturation From 0, which is white, to 1. Defaults to 1.
 * @param value From 0, which is black, to 1. Defaults to 1.
 */
export function hsv(hue: number, saturation = 1, value = 1): Color {
  checkNumber(hue, 'The hue')
  checkNumber(saturation, 'The saturation')
  checkNumber(value, 'The value')
  const part = (offset: number) => {
    const k = (((offset + hue / 60) % 6) + 6) % 6
    return value * (1 - clamp(saturation, 0, 1) * clamp(Math.min(k, 4 - k), 0, 1))
  }
  return rgb(part(5), part(3), part(1))
}

/**
 * White light of a colour temperature: 2700 is like a light bulb and 6500 like daylight.
 *
 * @param temperature In kelvin, from 1667 to 25000.
 */
export function kelvin(temperature: number): Color {
  checkNumber(temperature, 'The colour temperature')
  const t = clamp(temperature, 1667, 25_000)
  // A fit of the colours of black bodies by Kim et al.
  const x =
    t <= 4000
      ? -0.2661239e9 / t ** 3 - 0.2343589e6 / t ** 2 + 0.8776956e3 / t + 0.17991
      : -3.0258469e9 / t ** 3 + 2.1070379e6 / t ** 2 + 0.2226347e3 / t + 0.24039
  const y =
    t <= 2222
      ? -1.1063814 * x ** 3 - 1.3481102 * x ** 2 + 2.18555832 * x - 0.20219683
      : t <= 4000
        ? -0.9549476 * x ** 3 - 1.37418593 * x ** 2 + 2.09137015 * x - 0.16748867
        : 3.081758 * x ** 3 - 5.8733867 * x ** 2 + 3.75112997 * x - 0.37001483
  const [X, Z] = [x / y, (1 - x - y) / y]
  const parts = [
    3.2404542 * X - 1.5371385 - 0.4985314 * Z,
    -0.969266 * X + 1.8760108 + 0.041556 * Z,
    0.0556434 * X - 0.2040259 + 1.0572252 * Z,
  ]
  const max = Math.max(...parts)
  const [red = 0, green = 0, blue = 0] = parts.map((part) => clamp(part / max, 0, 1))
  return new Color(red, green, blue)
}

/**
 * A colour between two others. Goes around the colour wheel, so it stays as bright and vivid:
 *
 * ```ts
 * mix('red', 'blue', 0.5)  // magenta
 * ```
 *
 * @param t 0 is the first colour and 1 is the second.
 */
export function mix(from: ColorInput, to: ColorInput, t: number): Color {
  checkNumber(t, 'The position between two colours')
  const [a, b] = [color(from), color(to)]
  if (t <= 0) return a
  if (t >= 1) return b
  // As in crates/iridian-fixtures/src/color.rs.
  const [p, q] = [oklch(a), oklch(b)]
  const [hueA, hueB] = [p.hue ?? q.hue ?? 0, q.hue ?? p.hue ?? 0]
  const turn = ((((hueB - hueA + Math.PI * 3) % TURN) + TURN) % TURN) - Math.PI
  const chroma = p.chroma + (q.chroma - p.chroma) * t
  const hue = hueA + turn * t
  const [red, green, blue] = fromOklab(
    p.lightness + (q.lightness - p.lightness) * t,
    chroma * Math.cos(hue),
    chroma * Math.sin(hue),
  )
  const emitters: { [E in EmitterName]?: number } = {}
  for (const name of emitterNames) {
    const [from, to] = [a.emitters[name], b.emitters[name]]
    const level =
      from !== undefined && to !== undefined ? from + (to - from) * t : t < 0.5 ? from : to
    if (level !== undefined) emitters[name] = level
  }
  return new Color(red, green, blue, emitters)
}

const TURN = Math.PI * 2

/** From the numbers that screens use, which are closer together in the dark. */
function toLight(value: number): number {
  const v = clamp(value, 0, 1)
  return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
}

function oklch({ red: r, green: g, blue: b }: Color) {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
  const [u, v] = [
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ]
  const chroma = Math.hypot(u, v)
  return {
    lightness: 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    chroma,
    // Grey has no hue.
    hue: chroma > 1e-3 ? Math.atan2(v, u) : undefined,
  }
}

function fromOklab(lightness: number, a: number, b: number): [number, number, number] {
  const l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const s = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3
  return [
    clamp(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, 0, 1),
    clamp(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, 0, 1),
    clamp(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s, 0, 1),
  ]
}
