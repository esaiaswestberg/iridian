// Makes the 3D models of examples/concert-stage: node scripts/make-example-models.js
import { Buffer } from 'node:buffer'
import { mkdirSync, writeFileSync } from 'node:fs'
import { URL } from 'node:url'

const folder = new URL('../examples/concert-stage/models/', import.meta.url)
mkdirSync(folder, { recursive: true })

/** The corners of a box around a place, and its sides, counterclockwise as seen from outside. */
function box([x, y, z], [width, height, depth], turned = 0) {
  const corners = []
  for (const [a, b, c] of [0, 1, 2, 3, 4, 5, 6, 7].map((n) => [n & 1, (n >> 1) & 1, n >> 2])) {
    const [along, up] = [(a - 0.5) * width, (b - 0.5) * height]
    const [sin, cos] = [Math.sin(turned), Math.cos(turned)]
    corners.push([x + along * cos - up * sin, y + along * sin + up * cos, z + (c - 0.5) * depth])
  }
  const sides = [
    [0, 2, 3, 1],
    [4, 5, 7, 6],
    [0, 1, 5, 4],
    [2, 6, 7, 3],
    [0, 4, 6, 2],
    [1, 3, 7, 5],
  ]
  return { corners, sides }
}

/** The hall, as it might come from a CAD program: an OBJ file in millimetres, with Z up. */
function hall() {
  const [width, height, back] = [18, 6, -9]
  const pieces = { brick: [box([0, height / 2 + 1, back], [width, height + 2, 0.3])], steel: [] }
  for (const side of [-1, 1]) {
    pieces.brick.push(box([(side * width) / 2, 0.6, -3], [0.3, 1.2, 12]))
  }
  // Arches that the roof would be on.
  const segments = 14
  for (let i = 0; i < 4; i++) {
    const z = back + 0.5 + i * 4
    for (const side of [-1, 1]) {
      pieces.steel.push(box([(side * width) / 2, height / 2, z], [0.35, height, 0.35]))
    }
    for (let j = 0; j < segments; j++) {
      const angle = ((j + 0.5) / segments) * Math.PI
      const at = [(Math.cos(angle) * width) / 2, height + Math.sin(angle) * 3, z]
      const direction = Math.atan2(Math.cos(angle) * 3, (-Math.sin(angle) * width) / 2)
      const length = Math.hypot((Math.sin(angle) * width) / 2, Math.cos(angle) * 3)
      pieces.steel.push(box(at, [(length * Math.PI) / segments + 0.05, 0.3, 0.3], direction))
    }
  }
  const lines = ['# Made by scripts/make-example-models.js', 'mtllib hall.mtl']
  let before = 1
  for (const [material, boxes] of Object.entries(pieces)) {
    lines.push(`usemtl ${material}`)
    for (const { corners, sides } of boxes) {
      for (const [x, y, z] of corners) {
        lines.push(`v ${[x, -z, y].map((metres) => Math.round(metres * 1000)).join(' ')}`)
      }
      for (const side of sides) lines.push(`f ${side.map((n) => n + before).join(' ')}`)
      before += corners.length
    }
  }
  writeFileSync(new URL('hall.obj', folder), `${lines.join('\n')}\n`)
  const materials = ['newmtl brick', 'Kd 0.16 0.08 0.06', 'newmtl steel', 'Kd 0.12 0.13 0.15']
  writeFileSync(new URL('hall.mtl', folder), `${materials.join('\n')}\n`)
}

/** Speakers, as a GLB file in metres, with Y up. Its origin is on the floor. */
function speakers() {
  const boxes = [box([0, 0.45, 0], [1.1, 0.9, 0.9])]
  for (let i = 0; i < 6; i++) {
    const bend = (i * i) / 200
    boxes.push(box([0, 4.6 - i * 0.36, bend * 2], [1, 0.34, 0.55]))
  }
  const positions = []
  const indices = []
  for (const { corners, sides } of boxes) {
    const first = positions.length / 3
    positions.push(...corners.flat())
    for (const [a, b, c, d] of sides) indices.push(...[a, b, c, a, c, d].map((n) => first + n))
  }
  const data = Buffer.concat([
    Buffer.from(new Float32Array(positions).buffer),
    Buffer.from(new Uint32Array(indices).buffer),
  ])
  const axis = (n) => positions.filter((_, i) => i % 3 === n)
  const json = {
    asset: { version: '2.0', generator: 'scripts/make-example-models.js' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ name: 'Speakers', mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, indices: 1, material: 0 }] }],
    materials: [{ pbrMetallicRoughness: { baseColorFactor: [0.03, 0.03, 0.035, 1] } }],
    accessors: [
      {
        bufferView: 0,
        componentType: 5126,
        count: positions.length / 3,
        type: 'VEC3',
        min: [0, 1, 2].map((n) => Math.fround(Math.min(...axis(n)))),
        max: [0, 1, 2].map((n) => Math.fround(Math.max(...axis(n)))),
      },
      { bufferView: 1, componentType: 5125, count: indices.length, type: 'SCALAR' },
    ],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: positions.length * 4 },
      { buffer: 0, byteOffset: positions.length * 4, byteLength: indices.length * 4 },
    ],
    buffers: [{ byteLength: data.length }],
  }
  const text = JSON.stringify(json)
  const padded = Buffer.from(text.padEnd(Math.ceil(text.length / 4) * 4))
  const header = (numbers) => Buffer.from(new Uint32Array(numbers).buffer)
  const length = 12 + 8 + padded.length + 8 + data.length
  writeFileSync(
    new URL('speakers.glb', folder),
    Buffer.concat([
      header([0x46546c67, 2, length]),
      header([padded.length, 0x4e4f534a]),
      padded,
      header([data.length, 0x004e4942]),
      data,
    ]),
  )
}

hall()
speakers()
