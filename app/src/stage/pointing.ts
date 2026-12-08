/** How far the pointer moves before that is not a click, in points. */
const STILL = 4

/** A rectangle, in points from the top left. */
export interface Area {
  left: number
  top: number
  right: number
  bottom: number
}

/** What is to become of the selection: it is replaced, added to, or what is in it is taken out of it. */
export type How = 'replace' | 'add' | 'toggle'

interface Handlers {
  /** Something is pointed at, or nothing any more. */
  onHover: (x: number, y: number) => void
  onLeave: () => void
  onClick: (x: number, y: number, how: How) => void
  /** Everything in a rectangle is wanted. */
  onArea: (area: Area) => void
  onEscape: () => void
}

/**
 * Tells clicks from drags, which the camera has to know of, and from those that mark a rectangle. Returns a
 * function that stops it.
 */
export function watchPointer(container: HTMLElement, handlers: Handlers): () => void {
  const marker = document.createElement('div')
  marker.className = 'stage-marker'
  marker.hidden = true
  container.append(marker)
  container.tabIndex = 0

  let start: { x: number; y: number; moved: boolean; marks: boolean } | undefined
  const place = (event: PointerEvent): [number, number] => {
    const { left, top } = container.getBoundingClientRect()
    return [event.clientX - left, event.clientY - top]
  }
  const area = (x: number, y: number): Area => {
    const from = start ?? { x, y }
    return {
      left: Math.min(from.x, x),
      top: Math.min(from.y, y),
      right: Math.max(from.x, x),
      bottom: Math.max(from.y, y),
    }
  }
  const stop = () => {
    start = undefined
    marker.hidden = true
  }

  const down = (event: PointerEvent) => {
    handlers.onLeave()
    if (!event.isPrimary || event.button !== 0) return stop()
    const [x, y] = place(event)
    start = { x, y, moved: false, marks: event.shiftKey }
    container.focus({ preventScroll: true })
    if (!event.shiftKey) return
    // It is not the camera that moves.
    event.stopPropagation()
    event.preventDefault()
    container.setPointerCapture(event.pointerId)
  }
  const move = (event: PointerEvent) => {
    const [x, y] = place(event)
    if (!start) {
      const isHere = container.contains(event.target as Node | null)
      if (isHere && event.buttons === 0 && event.pointerType !== 'touch') handlers.onHover(x, y)
      return
    }
    start.moved ||= Math.hypot(x - start.x, y - start.y) > STILL
    if (!start.marks || !start.moved) return
    const { left, top, right, bottom } = area(x, y)
    marker.hidden = false
    marker.style.translate = `${left}px ${top}px`
    marker.style.width = `${right - left}px`
    marker.style.height = `${bottom - top}px`
  }
  const up = (event: PointerEvent) => {
    if (!start) return
    const [x, y] = place(event)
    if (!start.moved) {
      const how = event.metaKey || event.ctrlKey ? 'toggle' : event.shiftKey ? 'add' : 'replace'
      handlers.onClick(x, y, how)
    } else if (start.marks) handlers.onArea(area(x, y))
    stop()
  }
  const leave = () => handlers.onLeave()
  const key = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') return
    // Only the rectangle, if there is one.
    if (start) stop()
    else handlers.onEscape()
  }

  // Before the camera gets to know.
  container.addEventListener('pointerdown', down, { capture: true })
  // Even if the pointer is elsewhere by then.
  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', up)
  window.addEventListener('pointercancel', stop)
  container.addEventListener('pointerleave', leave)
  container.addEventListener('wheel', leave, { passive: true })
  container.addEventListener('keydown', key)
  return () => {
    container.removeEventListener('pointerdown', down, { capture: true })
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', up)
    window.removeEventListener('pointercancel', stop)
    container.removeEventListener('pointerleave', leave)
    container.removeEventListener('wheel', leave)
    container.removeEventListener('keydown', key)
    marker.remove()
  }
}
