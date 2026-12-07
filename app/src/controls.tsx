import {
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  useEffect,
  useRef,
  useState,
} from 'react'
import {
  type ControlInfo,
  type ControlKind,
  controlValue,
  hold,
  pressControl,
  release,
  setControl,
  useControlValue,
} from './surfaces'

export interface ControlProps<T extends ControlKind['type']> {
  surface: string
  control: ControlInfo
  kind: Extract<ControlKind, { type: T }>
}

const useNumber = (control: ControlInfo, otherwise: number) =>
  (useControlValue(control.number) as number | undefined) ?? otherwise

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
  return unit === null ? text : `${text} ${unit}`.replace(' °', '°')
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
  const value = useNumber(control, kind.default)
  const vertical = control.size[1] >= control.size[0]
  const track = useRef<HTMLDivElement>(null)
  // Where it would be without steps.
  const exact = useRef(value)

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

  return (
    <div
      ref={wheel}
      className={vertical ? 'fader-body vertical' : 'fader-body horizontal'}
      role="slider"
      tabIndex={0}
      aria-label={control.label}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={format(value, range, unit)}
      aria-orientation={vertical ? 'vertical' : 'horizontal'}
      style={{ '--level': (value - min) / (max - min) } as CSSProperties}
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
        <div className="fader-cap" />
      </div>
      <span className="control-value">{format(value, range, unit)}</span>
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
  const value = useNumber(control, kind.default)
  const exact = useRef(value)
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
  const angle = range ? ((value - min) / (max - min) - 0.5) * TURN : (value / step) * 10

  return (
    <div
      ref={wheel}
      className="encoder-body"
      role="slider"
      tabIndex={0}
      aria-label={control.label}
      aria-valuemin={range?.[0]}
      aria-valuemax={range?.[1]}
      aria-valuenow={value}
      aria-valuetext={format(value, range, unit)}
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
        <line y1="-38" y2="-18" transform={`rotate(${angle})`} />
      </svg>
      <span className="control-value">{format(value, range, unit)}</span>
      <span className="control-label">{control.label}</span>
    </div>
  )
}

export function Button({ surface, control, kind }: ControlProps<'button'>) {
  const on = useControlValue(control.number) === true
  const [pressed, setPressed] = useState(false)
  const down = useRef(false)
  const change = (pressed: boolean) => {
    if (down.current === pressed) return
    down.current = pressed
    setPressed(pressed)
    pressControl({ surface, id: control.id }, pressed)
  }
  const { id } = control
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
