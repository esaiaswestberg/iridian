import { color, hsv, kelvin, mix, rgb } from '../src'

color('red')
color('#ff8800')
color(rgb(1, 0.5, 0))
mix('red', hsv(30), 0.5).with({ uv: 1 })
kelvin(3200)
// @ts-expect-error: no such colour
color('beige')
// @ts-expect-error: a code starts with #
color('ff8800')
// @ts-expect-error: not a colour
color(1)
// @ts-expect-error: no such emitter
color('red').with({ beige: 1 })
// @ts-expect-error: needs all three
rgb(1, 0)
// @ts-expect-error: not a number
kelvin('3200')
