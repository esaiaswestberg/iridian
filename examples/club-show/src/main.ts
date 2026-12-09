import { output, tempo } from '@iridian-dmx/sdk'
import { song } from './cues'
import { shimmer, strobe, sway, wave } from './effects'
import { all, pars } from './rig'
import * as surface from './surface'

// What is left when nothing else is on.
all.color.set('blue')
pars.dimmer.set(0.1)

output.grandMaster = surface.master

tempo.bpm = 124
surface.tap.onPress(() => tempo.tap())

surface.waveButton.bind(wave)
surface.swayButton.bind(sway)
surface.shimmerButton.bind(shimmer)
surface.strobeButton.bind(strobe)

// Space is GO.
surface.main.cueStack(song, { at: [4, 0], size: [4, 4], key: 'Space' })
surface.back.onPress(() => song.back())
surface.release.onPress(() => song.release(2))
