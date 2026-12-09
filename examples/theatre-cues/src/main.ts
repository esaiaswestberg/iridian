import { output } from '@iridian-dmx/sdk'
import { play } from './cues'
import { house } from './rig'
import * as surface from './surface'

// What is left when the cue stack sets nothing: the house lights are up. The cues are in a layer
// above this, so they take the house down, and releasing them brings it back.
house.dimmer.set(1)

output.grandMaster = surface.master

// The cue stack on the surface shows the current and next cue. Space is GO, as on many consoles.
surface.desk.cueStack(play, { at: [2, 0], size: [6, 4], key: 'Space' })

// BACK goes to the previous cue, in that cue's own fade time.
surface.back.onPress(() => play.back())
// goTo() jumps to a cue. What the cues in between start or stop is left out.
surface.preset.onPress(() => play.goTo('Preset'))
surface.soliloquy.onPress(() => play.goTo('3 Soliloquy'))
// If something goes wrong: everything that the stack has set goes away in 2 s.
surface.release.onPress(() => play.release(2))

// The room is in Preset when the project is opened. This only counts the first time: when you save,
// the stack stays at the cue that it is at.
play.goTo('Preset')
