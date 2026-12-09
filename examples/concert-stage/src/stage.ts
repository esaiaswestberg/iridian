import { box, deck, model, screen, stage, truss } from '@iridian-dmx/sdk/stage'

// Metres to the audience's right, up, and towards the audience. The front edge of the stage is at 0.
stage.floor({ width: 14, depth: 8 })
deck({ position: [0, 0, -5], size: [4, 0.6, 2.5], name: 'Drum riser' })
for (const x of [-2.2, 2.2]) {
  box({ position: [x, 0, -0.8], size: [0.6, 0.35, 0.45], rotation: [0, x * 8, 0], name: 'Monitor' })
}
screen({ position: [0, 3.6, -7.8], size: [6.4, 3.6] })

export const frontTruss = truss({ from: [-6, 6, 1], to: [6, 6, 1] })
export const backTruss = truss({ from: [-6, 6.5, -6], to: [6, 6.5, -6] })
export const towers = [-6.5, 6.5].map((x) =>
  truss({ from: [x, 0, -4], to: [x, 4, -4], profile: 'triangle-30' }),
)

// The hall is from a CAD program: in millimetres, and Z is up.
model('models/hall.obj', { scale: 0.001, up: 'z' })
for (const x of [-7.8, 7.8]) model('models/speakers.glb', { position: [x, 0, 0.5] })
