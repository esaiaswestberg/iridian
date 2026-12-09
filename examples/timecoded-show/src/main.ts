import { transport } from '@iridian-dmx/sdk'
import { song } from './looks'
import * as surface from './surface'
import './timeline'

// Change this to 'mtc', 'ltc' or 'artnet-tc' to follow timecode instead of playing the song.
transport.source = 'audio'
transport.frameRate = 25

surface.play.onPress(() => (transport.playing.value ? transport.pause() : transport.play()))
surface.start.onPress(() => transport.seek(0))
surface.verse.onPress(() => transport.seek(transport.markers.verse))
surface.chorus.onPress(() => transport.seek(transport.markers.chorus))

surface.main.cueStack(song, { at: [2, 0], size: [2, 4] })
