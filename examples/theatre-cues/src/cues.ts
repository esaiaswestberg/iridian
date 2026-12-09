import { cue, cueStack, kelvin } from '@iridian-dmx/sdk'
import { back, cyc, front, hazer, house, spot, stage } from './rig'

/**
 * The cue list of the play. The stage manager calls each cue, and the operator presses GO.
 *
 * Consoles number their cues. Here a cue has a name, so its number goes at the start of the name. A
 * cue added later between 5 and 6 can be '5.5', like on a console.
 *
 * The stack is tracking, like most theatre consoles: a value stays until a later cue changes it. So a
 * cue only says what changes.
 */
export const play = cueStack('Play', {
  tracking: true,
  cues: [
    // While the audience comes in. The house lights are up: main.ts sets them, under the cues.
    cue('Preset', { fade: 2 }, () => {
      cyc.dimmer.set(0.3)
      cyc.color.set('indigo')
      hazer.fog.set(0.2)
      hazer.fan.set(0.3)
      // Moving lights move in the dark. The special gets ready for the soliloquy now, while it is
      // off, so that the audience never sees it move.
      spot.dimmer.set(0)
      spot.pan.set(10)
      spot.tilt.set(-35)
      spot.color.set('white')
      spot.gobo.set('Open')
    }),
    // The show is about to start. A slow fade, so that the audience notices and settles.
    cue('House to half', { fade: 5 }, () => {
      house.dimmer.set(0.5)
    }),
    // Goes on to 1 by itself, 2 s after the house is out. That is a follow cue: one GO, two cues.
    cue('House out', { fade: 4, follow: 2 }, () => {
      house.dimmer.set(0)
      cyc.dimmer.set(0)
    }),
    // A sunrise. The colour of the cyc takes longer than its brightness, so it starts deep and warms
    // up as it gets brighter.
    cue('1 Dawn', { fade: 8, fades: { color: 12 } }, () => {
      cyc.dimmer.set(0.8)
      cyc.color.set('amber')
      back.dimmer.set(0.4)
      back.color.set(kelvin(4500))
    }),
    // Waits for 1 s after GO, then fades. The actor enters on GO and is in light a moment later.
    cue('2 Morning', { fade: 3, delay: 1 }, () => {
      front.dimmer.set(0.8)
      back.dimmer.set(0.6)
      back.color.set(kelvin(3200))
      cyc.color.set('azure')
    }),
    // Everything else goes down and the special comes up on the actor. It was aimed in Preset.
    cue('3 Soliloquy', { fade: 4 }, () => {
      front.dimmer.set(0.15)
      back.dimmer.set(0.2)
      back.color.set('blue')
      cyc.dimmer.set(0.3)
      cyc.color.set('indigo')
      spot.dimmer.set(1)
    }),
    // Back to the room. The special goes out, and stays where it is.
    cue('4 Afternoon', { fade: 3 }, () => {
      front.dimmer.set(0.8)
      back.dimmer.set(0.6)
      back.color.set(kelvin(3200))
      cyc.dimmer.set(0.8)
      cyc.color.set('azure')
      spot.dimmer.set(0)
    }),
    // A flash of lightning. A fade of 0 is a snap. It follows on into the storm by itself.
    cue('5 Lightning', { fade: 0, follow: 0.1 }, () => {
      stage.dimmer.set(1)
      back.color.set('white')
      cyc.color.set('white')
    }),
    cue('5.5 Storm', { fade: 1.5 }, () => {
      front.dimmer.set(0.3)
      back.dimmer.set(0.5)
      back.color.set('azure')
      cyc.dimmer.set(0.4)
      cyc.color.set('blue')
      spot.dimmer.set(0)
      hazer.fog.set(0.6)
    }),
    // The end of the play: a snap to black. The colours are not mentioned, so they stay as they are.
    cue('6 Blackout', { fade: 0 }, () => {
      stage.dimmer.set(0)
      hazer.fog.set(0)
    }),
    // The bows. Out of the dark, in warm light.
    cue('7 Bows', { fade: 2 }, () => {
      front.dimmer.set(1)
      back.dimmer.set(0.7)
      back.color.set(kelvin(3200))
      cyc.dimmer.set(0.6)
    }),
    // Takes back everything that the stack has set, in 5 s. What is under it is left: the house
    // lights come up and the stage goes dark. GO after this starts over at Preset, for the next night.
    cue('House up', { fade: 5, release: true }),
  ],
})
