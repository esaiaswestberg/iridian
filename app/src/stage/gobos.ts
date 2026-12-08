import {
  DataArrayTexture,
  LinearFilter,
  LinearMipmapLinearFilter,
  RedFormat,
  UnsignedByteType,
} from 'three'

/** In pixels. */
const SIZE = 128
/** For smooth edges. */
const SUBPIXELS = 3

/** Whether light comes through, at a distance from the middle of up to 1 and at an angle. */
type Pattern = (x: number, y: number, distance: number, angle: number) => boolean

const turn = Math.PI * 2
/** How far into one of so many equal parts of a circle, from -0.5 to 0.5. */
const sector = (angle: number, parts: number) => {
  const part = (angle / turn) * parts
  return part - Math.round(part)
}
/** Likewise for a grid. */
const cell = (position: number, size: number) => position / size - Math.round(position / size)

/** What gobos look like, and what people call them. As nothing says what a name means, they are only alike. */
const patterns: [names: RegExp, pattern: Pattern][] = [
  [/dot|circle|hole|bubble/i, (x, y) => Math.hypot(cell(x, 0.36), cell(y, 0.36)) < 0.3],
  [
    /star|sky|night/i,
    (_x, _y, distance, angle) => {
      const around = Math.round((angle / turn) * 6)
      const [cx, cy] = [Math.cos((around / 6) * turn), Math.sin((around / 6) * turn)]
      const star = (x: number, y: number, size: number) => {
        const point = Math.abs(sector(Math.atan2(y, x), 5)) * 2
        return Math.hypot(x, y) < size * (1 - point * 0.6)
      }
      const [x, y] = [Math.cos(angle) * distance, Math.sin(angle) * distance]
      return star(x, y, 0.3) || star(x - cx * 0.65, y - cy * 0.65, 0.24)
    },
  ],
  [
    /spiral|swirl|twist|vortex/i,
    (_x, _y, distance, angle) => Math.abs(sector(angle + distance * 5, 3)) < 0.22,
  ],
  [/ring|tunnel|target/i, (_x, _y, distance) => Math.abs(cell(distance, 0.4)) > 0.28],
  [/line|bar|stripe|blind/i, (x) => Math.abs(cell(x, 0.3)) < 0.25],
  [
    /window|grid|square|brick|mesh/i,
    (x, y) => Math.abs(cell(x - 0.2, 0.4)) < 0.36 && Math.abs(cell(y - 0.2, 0.4)) < 0.36,
  ],
  [
    /triang|tri\b/i,
    (_x, _y, distance, angle) => {
      const side = Math.abs(sector(angle + turn / 4, 3)) * (turn / 3)
      const edge = distance * Math.cos(side)
      return edge > 0.25 && edge < 0.45
    },
  ],
  [
    /flower|petal|rose/i,
    (_x, _y, distance, angle) => {
      return distance > 0.15 && distance < 0.35 + 0.55 * Math.abs(Math.cos(angle * 3))
    },
  ],
  [
    /ray|fan|sun|wheel/i,
    (_x, _y, distance, angle) => {
      return distance < 0.15 || Math.abs(sector(angle, 10)) < 0.22
    },
  ],
  [
    /break|leaf|leaves|foliage|water|cloud|fire|flame|glass/i,
    (x, y) => {
      const wave = (a: number, b: number) => Math.sin(a * 7.1 + 1.3 * Math.sin(b * 5.3))
      return wave(x + 0.3, y) + wave(y, x - 0.2) + wave(x + y, x - y) > 0.25
    },
  ],
]

/** Which pattern a gobo is like, from 1, or 0 if it is none. */
export function goboLayer(name: string | undefined): number {
  if (name === undefined || /^(open|none|no gobo|off|)$/i.test(name.trim())) return 0
  const known = patterns.findIndex(([names]) => names.test(name))
  if (known >= 0) return known + 1
  // At least it differs from others.
  let hash = 0
  for (const character of name) hash = (hash * 31 + character.charCodeAt(0)) >>> 0
  return (hash % patterns.length) + 1
}

/** All patterns. */
export function goboTexture(): DataArrayTexture {
  const data = new Uint8Array(SIZE * SIZE * patterns.length)
  let at = 0
  for (const [, pattern] of patterns) {
    for (let row = 0; row < SIZE; row++) {
      for (let column = 0; column < SIZE; column++) {
        let bright = 0
        for (let i = 0; i < SUBPIXELS ** 2; i++) {
          const [dx, dy] = [(i % SUBPIXELS) + 0.5, Math.floor(i / SUBPIXELS) + 0.5]
          const x = ((column + dx / SUBPIXELS) / SIZE) * 2 - 1
          const y = ((row + dy / SUBPIXELS) / SIZE) * 2 - 1
          const distance = Math.hypot(x, y)
          if (distance < 0.95 && pattern(x, y, distance, Math.atan2(y, x))) bright++
        }
        data[at++] = (bright / SUBPIXELS ** 2) * 255
      }
    }
  }
  const texture = new DataArrayTexture(data, SIZE, SIZE, patterns.length)
  texture.format = RedFormat
  texture.type = UnsignedByteType
  texture.magFilter = LinearFilter
  texture.minFilter = LinearMipmapLinearFilter
  texture.generateMipmaps = true
  texture.needsUpdate = true
  return texture
}

/** Into how many beams a prism splits one, or 1 if it does not. */
export function facets(name: string | undefined): number {
  if (name === undefined || /^(open|none|no prism|off|)$/i.test(name.trim())) return 1
  const number = Number(/\d+/.exec(name)?.[0] ?? 3)
  return Math.min(Math.max(number, 2), 8)
}
