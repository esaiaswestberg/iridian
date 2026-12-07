import {
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react'
import {
  type ControlInfo,
  type ControlKind,
  controlValue,
  hold,
  type LightColor,
  type Point,
  pressControl,
  release,
  setControl,
  useControlValue,
  usePressed,
  watchControl,
} from './surfaces'

export interface ControlProps<T extends ControlKind['type']> {
  surface: string
  control: ControlInfo
  kind: Extract<ControlKind, { type: T }>
}

/** What is to be shown differently in the next frame. */
const dirty = new Set<() => void>()

function drawSoon(draw: () => void) {
  if (dirty.size === 0) {
    requestAnimationFrame(() => {
      const draws = [...dirty]
      dirty.clear()
      for (const draw of draws) draw()
    })
  }
  dirty.add(draw)
}

/** How long it takes for others to hear of a value, as with screen readers. */
const ARIA_MS = 300

/**
 * Shows a number, without rendering anything: hundreds of controls can move at once.
 *
 * @param draw Shows the number on the element.
 */
function useDrawnNumber(
  control: ControlInfo,
  otherwise: number,
  element: RefObject<HTMLElement | null>,
  text: (value: number) => string,
  draw: (element: HTMLElement, value: number) => void,
) {
  useLayoutEffect(() => {
    const body = element.current
    const label = body?.querySelector('.control-value')
    if (!body || !label) return
    let shownText: string | undefined
    let timer: ReturnType<typeof setTimeout> | undefined
    const current = () => (controlValue(control.number) as number | undefined) ?? otherwise
    const describe = () => {
      timer = undefined
      body.setAttribute('aria-valuenow', String(current()))
      body.setAttribute('aria-valuetext', text(current()))
    }
    const update = () => {
      const value = current()
      draw(body, value)
      const now = text(value)
      if (now !== shownText) label.textContent = shownText = now
      timer ??= setTimeout(describe, ARIA_MS)
    }
    update()
    describe()
    const stop = watchControl(control.number, () => drawSoon(update))
    return () => {
      stop()
      dirty.delete(update)
      clearTimeout(timer)
    }
  })
}

function setTransform(element: HTMLElement, selector: string, transform: string) {
  const part = element.querySelector<HTMLElement | SVGElement>(selector)
  if (part) part.style.transform = transform
}

/** How much slower things move with shift. */
const FINE = 0.1

const clamp = (value: number, min: number, max: number) => Math.min(Math.max(value, min), max)

/** To a multiple of the step, without the errors that computing with fractions makes. */
function snap(value: number, step: number | null, from = 0) {
  if (step === null) return value
  return Number((from + Math.round((value - from) / step) * step).toPrecision(12))
}

/** Text for a value, with as many digits as make sense. */
function format(value: number, range: [number, number] | null, unit: string | null) {
  if (unit === null && range?.[0] === 0 && range[1] === 1) return `${Math.round(value * 100)}%`
  const span = range ? range[1] - range[0] : Math.max(Math.abs(value) * 10, 10)
  const text = value.toFixed(span > 50 ? 0 : span > 5 ? 1 : 2)
  return !unit ? text : `${text} ${unit}`.replace(' °', '°')
}

/**
 * Lets a control be dragged, with a mouse or with any number of fingers.
 *
 * @param move Called with how far the pointer has moved, in pixels.
 */
function useDrag(number: number, move: (dx: number, dy: number) => void) {
  const last = useRef<{ id: number; x: number; y: number }>(undefined)
  const end = (e: PointerEvent) => {
    if (last.current?.id !== e.pointerId) return
    last.current = undefined
    release(number)
  }
  return {
    onPointerDown(e: PointerEvent) {
      if (e.button !== 0 || last.current) return
      e.currentTarget.setPointerCapture(e.pointerId)
      last.current = { id: e.pointerId, x: e.clientX, y: e.clientY }
      hold(number)
    },
    onPointerMove(e: PointerEvent) {
      const from = last.current
      if (from?.id !== e.pointerId) return
      const speed = e.shiftKey ? FINE : 1
      last.current = { id: e.pointerId, x: e.clientX, y: e.clientY }
      move((e.clientX - from.x) * speed, (e.clientY - from.y) * speed)
    },
    onPointerUp: end,
    onPointerCancel: end,
    onLostPointerCapture: end,
  }
}

/** Calls back with how far the mouse wheel was turned, in pixels. Up is positive. */
function useWheel(onTurn: (pixels: number, fine: boolean) => void) {
  const element = useRef<HTMLDivElement>(null)
  const callback = useRef(onTurn)
  useEffect(() => {
    callback.current = onTurn
  })
  useEffect(() => {
    const listener = (e: WheelEvent) => {
      e.preventDefault()
      // With shift, the wheel scrolls sideways.
      callback.current(-(e.deltaY || e.deltaX) * (e.deltaMode === 1 ? 20 : 1), e.shiftKey)
    }
    // React's listeners cannot keep the page from scrolling.
    const target = element.current
    target?.addEventListener('wheel', listener, { passive: false })
    return () => target?.removeEventListener('wheel', listener)
  }, [])
  return element
}

/** How many steps a key moves a control by. */
function keySteps(e: KeyboardEvent): number {
  if (e.metaKey || e.ctrlKey || e.altKey) return 0
  const size = e.shiftKey ? 10 : 1
  switch (e.key) {
    case 'ArrowUp':
    case 'ArrowRight':
      return size
    case 'ArrowDown':
    case 'ArrowLeft':
      return -size
    case 'PageUp':
      return 10
    case 'PageDown':
      return -10
    default:
      return 0
  }
}

/** Pixels that the mouse wheel has to turn for one step. */
const WHEEL_STEP = 8

export function Fader({ surface, control, kind }: ControlProps<'fader'>) {
  const { range, step, unit } = kind
  const [min, max] = range
  const vertical = control.size[1] >= control.size[0]
  const track = useRef<HTMLDivElement>(null)
  // Where it would be without steps.
  const exact = useRef(kind.default)

  const set = (value: number) => {
    exact.current = clamp(value, min, max)
    setControl(surface, control, clamp(snap(exact.current, step, min), min, max))
  }
  const current = () => (controlValue(control.number) as number | undefined) ?? kind.default
  const drag = useDrag(control.number, (dx, dy) => {
    const { width = 1, height = 1 } = track.current?.getBoundingClientRect() ?? {}
    set(exact.current + (vertical ? -dy / height : dx / width) * (max - min))
  })
  const small = step ?? (max - min) / 100
  const turned = useRef(0)
  const wheel = useWheel((pixels, fine) => {
    if (step === null) return set(current() + pixels * (max - min) * (fine ? 0.0001 : 0.001))
    turned.current += pixels / WHEEL_STEP
    const steps = Math.trunc(turned.current)
    turned.current -= steps
    if (steps !== 0) set(current() + steps * step)
  })

  useDrawnNumber(
    control,
    kind.default,
    wheel,
    (value) => format(value, range, unit),
    (element, value) => {
      const level = (value - min) / (max - min)
      const move = vertical
        ? `translateY(${(1 - level) * 100}%)`
        : `translateX(${(level - 1) * 100}%)`
      setTransform(element, '.fader-fill', move)
    },
  )

  return (
    <div
      ref={wheel}
      className={vertical ? 'fader-body vertical' : 'fader-body horizontal'}
      role="slider"
      tabIndex={0}
      aria-label={control.label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-orientation={vertical ? 'vertical' : 'horizontal'}
      {...drag}
      onPointerDown={(e) => {
        exact.current = current()
        drag.onPointerDown(e)
      }}
      onDoubleClick={() => set(kind.default)}
      onKeyDown={(e) => {
        const steps = keySteps(e)
        if (steps === 0) return
        e.preventDefault()
        set(current() + steps * small)
      }}
    >
      <div ref={track} className="fader-track">
        <div className="fader-fill" />
      </div>
      <span className="control-value" />
      <span className="control-label">{control.label}</span>
    </div>
  )
}

/** How far to drag an encoder for its whole range, or for a step if it has none. */
const ENCODER_PIXELS = 200
const ENCODER_STEP_PIXELS = 4
/** How far it turns, in degrees. */
const TURN = 270

export function Encoder({ surface, control, kind }: ControlProps<'encoder'>) {
  const { range, step, unit } = kind
  const exact = useRef(kind.default)
  const [min, max] = range ?? [-Number.MAX_VALUE, Number.MAX_VALUE]

  const set = (value: number) => {
    exact.current = clamp(value, min, max)
    const from = range ? min : 0
    setControl(surface, control, clamp(snap(exact.current, step, from), min, max))
  }
  const current = () => (controlValue(control.number) as number | undefined) ?? kind.default
  const drag = useDrag(control.number, (dx, dy) => {
    const pixels = dx - dy
    const change = range
      ? (pixels / ENCODER_PIXELS) * (max - min)
      : (pixels / ENCODER_STEP_PIXELS) * step
    set(exact.current + change)
  })
  const turned = useRef(0)
  const wheel = useWheel((pixels) => {
    turned.current += pixels / WHEEL_STEP
    const steps = Math.trunc(turned.current)
    turned.current -= steps
    if (steps !== 0) set(current() + steps * step)
  })
  useDrawnNumber(
    control,
    kind.default,
    wheel,
    (value) => format(value, range, unit),
    (element, value) => {
      const angle = range ? ((value - min) / (max - min) - 0.5) * TURN : (value / step) * 10
      setTransform(element, 'line', `rotate(${angle}deg)`)
    },
  )

  return (
    <div
      ref={wheel}
      className="encoder-body"
      role="slider"
      tabIndex={0}
      aria-label={control.label}
      aria-valuemin={range?.[0]}
      aria-valuemax={range?.[1]}
      {...drag}
      onPointerDown={(e) => {
        exact.current = current()
        drag.onPointerDown(e)
      }}
      onDoubleClick={() => set(kind.default)}
      onKeyDown={(e) => {
        const steps = keySteps(e)
        if (steps === 0) return
        e.preventDefault()
        set(current() + steps * step)
      }}
    >
      <svg className="encoder-knob" viewBox="-50 -50 100 100" aria-hidden="true">
        <circle r="42" />
        <line y1="-38" y2="-18" />
      </svg>
      <span className="control-value" />
      <span className="control-label">{control.label}</span>
    </div>
  )
}

export function Button({ surface, control, kind }: ControlProps<'button'>) {
  const on = useControlValue(control.number) === true
  const { id } = control
  const pressed = usePressed({ surface, id })
  // By a pointer or a key here, and not by its shortcut.
  const down = useRef(false)
  const change = (pressed: boolean) => {
    if (down.current === pressed) return
    down.current = pressed
    pressControl({ surface, id }, pressed)
  }
  useEffect(
    () => () => {
      // Nobody could let go of it any more.
      if (down.current) pressControl({ surface, id }, false)
      down.current = false
    },
    [surface, id],
  )
  const isKey = ({ key }: KeyboardEvent) => key === ' ' || key === 'Enter'
  const up = () => change(false)

  return (
    <div
      className="button-body"
      role="button"
      tabIndex={0}
      aria-pressed={kind.mode === 'trigger' ? undefined : on}
      data-on={on || (pressed && kind.mode === 'trigger')}
      data-pressed={pressed}
      onPointerDown={(e) => {
        if (e.button !== 0) return
        e.currentTarget.setPointerCapture(e.pointerId)
        change(true)
      }}
      onPointerUp={up}
      onPointerCancel={up}
      onLostPointerCapture={up}
      onBlur={up}
      onKeyDown={(e) => {
        if (!isKey(e) || e.metaKey || e.ctrlKey || e.altKey) return
        e.preventDefault()
        change(true)
      }}
      onKeyUp={(e) => {
        if (isKey(e)) up()
      }}
    >
      {control.label}
    </div>
  )
}

/**
 * An area with a point that can be moved.
 *
 * @param x From 0 on the left to 1 on the right.
 * @param y From 0 at the bottom to 1 at the top.
 */
function Area(props: {
  label: string
  className: string
  text: string
  x: number
  y: number
  pointColor?: string
  onMove: (x: number, y: number) => void
  onReset?: () => void
  onHold?: () => void
  onRelease?: () => void
}) {
  const { label, className, text, x, y, pointColor, onMove, onReset, onHold, onRelease } = props
  const pointer = useRef<number>(undefined)
  const area = useRef<HTMLDivElement>(null)
  const move = (e: PointerEvent) => {
    const box = area.current?.getBoundingClientRect()
    if (!box) return
    onMove(
      clamp((e.clientX - box.left) / box.width, 0, 1),
      clamp((box.bottom - e.clientY) / box.height, 0, 1),
    )
  }
  const end = (e: PointerEvent) => {
    if (pointer.current !== e.pointerId) return
    pointer.current = undefined
    onRelease?.()
  }
  return (
    <div
      className="area-body"
      role="group"
      tabIndex={0}
      aria-label={`${label}: ${text}`}
      onPointerDown={(e) => {
        if (e.button !== 0 || pointer.current !== undefined) return
        e.currentTarget.setPointerCapture(e.pointerId)
        pointer.current = e.pointerId
        onHold?.()
        move(e)
      }}
      onPointerMove={(e) => {
        if (pointer.current === e.pointerId) move(e)
      }}
      onPointerUp={end}
      onPointerCancel={end}
      onLostPointerCapture={end}
      onDoubleClick={onReset}
      onKeyDown={(e) => {
        const steps = keySteps(e) / 100
        if (steps === 0) return
        e.preventDefault()
        if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') onMove(clamp(x + steps, 0, 1), y)
        else onMove(x, clamp(y + steps, 0, 1))
      }}
    >
      <div ref={area} className={`area ${className}`}>
        <div
          className="area-point"
          style={{ left: `${x * 100}%`, top: `${(1 - y) * 100}%`, background: pointColor }}
        />
      </div>
      <span className="control-label">
        {label} <span className="area-value">{text}</span>
      </span>
    </div>
  )
}

export function XY({ surface, control, kind }: ControlProps<'xy'>) {
  const value = (useControlValue(control.number) as Point | undefined) ?? kind.default
  const { x, y } = kind
  const part = (value: number, [min, max]: [number, number]) => (value - min) / (max - min)
  const at = (part: number, [min, max]: [number, number]) => min + part * (max - min)
  return (
    <Area
      label={control.label}
      onHold={() => hold(control.number)}
      onRelease={() => release(control.number)}
      className="xy"
      text={`${format(value.x, x, '')}, ${format(value.y, y, '')}`}
      x={part(value.x, x)}
      y={part(value.y, y)}
      onMove={(px, py) => setControl(surface, control, { x: at(px, x), y: at(py, y) })}
      onReset={() => setControl(surface, control, kind.default)}
    />
  )
}

const toLight = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
const toScreen = (v: number) => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055)

/** Hue and saturation, from 0 to 1. Black and white have no hue. */
function hueAndSaturation({ red, green, blue }: LightColor): [number | undefined, number] {
  const [r, g, b] = [toScreen(red), toScreen(green), toScreen(blue)]
  const max = Math.max(r, g, b)
  const range = max - Math.min(r, g, b)
  if (range < 1e-4) return [undefined, 0]
  const hue = max === r ? (g - b) / range : max === g ? 2 + (b - r) / range : 4 + (r - g) / range
  return [((hue + 6) % 6) / 6, range / max]
}

function fromHue(hue: number, saturation: number): LightColor {
  const part = (offset: number) => {
    const k = (offset + hue * 6) % 6
    return toLight(1 - saturation * clamp(Math.min(k, 4 - k), 0, 1))
  }
  return { red: part(5), green: part(3), blue: part(1) }
}

function cssColor({ red, green, blue }: LightColor) {
  const [r, g, b] = [red, green, blue].map((v) => Math.round(toScreen(v) * 255))
  return `rgb(${r} ${g} ${b})`
}

/** Colours to choose from. */
export function ColorArea(props: {
  label: string
  value: LightColor
  onChange: (value: LightColor) => void
  onReset?: () => void
  onHold?: () => void
  onRelease?: () => void
}) {
  const { value, onChange, ...rest } = props
  // Where the point is if the colour does not say.
  const [lastHue, setLastHue] = useState(0)
  const [hue, saturation] = hueAndSaturation(value)
  // Red is at both ends.
  const x = hue === undefined || (hue === 0 && lastHue === 1) ? lastHue : hue
  return (
    <Area
      {...rest}
      className="colors"
      text=""
      x={x}
      y={saturation}
      pointColor={cssColor(value)}
      onMove={(x, y) => {
        setLastHue(x)
        onChange(fromHue(x, y))
      }}
    />
  )
}

export function ColorPicker({ surface, control, kind }: ControlProps<'colorPicker'>) {
  const value = (useControlValue(control.number) as LightColor | undefined) ?? kind.default
  return (
    <ColorArea
      label={control.label}
      value={value}
      onChange={(value) => setControl(surface, control, value)}
      onReset={() => setControl(surface, control, kind.default)}
      onHold={() => hold(control.number)}
      onRelease={() => release(control.number)}
    />
  )
}

export function Select({ surface, control, kind }: ControlProps<'select'>) {
  const value = (useControlValue(control.number) as string | undefined) ?? kind.default
  const { options } = kind
  const [columns, rows] = control.size
  const set = (option: string) => setControl(surface, control, option)
  // One button needs about as much room as a control.
  const roomy = columns * rows >= options.length
  return (
    <div className="select-body">
      {roomy ? (
        <div
          className="select-options"
          role="radiogroup"
          aria-label={control.label}
          style={columns >= rows ? { gridAutoFlow: 'column', gridAutoColumns: '1fr' } : {}}
        >
          {options.map((option) => (
            <button
              key={option}
              type="button"
              role="radio"
              aria-checked={option === value}
              onClick={() => set(option)}
            >
              {option}
            </button>
          ))}
        </div>
      ) : (
        <select
          aria-label={control.label}
          value={value}
          onChange={(e) => set(e.currentTarget.value)}
        >
          {options.map((option) => (
            <option key={option}>{option}</option>
          ))}
        </select>
      )}
      <span className="select-label">{control.label}</span>
    </div>
  )
}
