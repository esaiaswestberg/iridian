import { currentStack, play } from './core'
import { allSurfaces, type ControlInfo, controlValue, pressControl, setControl } from './surfaces'

/** Has a control shown and focused. */
type Focus = (surface: string, control: ControlInfo) => void

let focus: Focus | undefined

/** Sets what happens when a control that cannot be pressed has a shortcut. */
export function onFocusControl(callback: Focus) {
  focus = callback
  return () => {
    if (focus === callback) focus = undefined
  }
}

/** The buttons that keys hold down, by the code of the key. */
const held = new Map<string, { surface: string; id: string }>()

function isTyping(target: EventTarget | null) {
  if (!(target instanceof HTMLElement)) return false
  if (target instanceof HTMLInputElement) {
    return !['checkbox', 'radio', 'button', 'range'].includes(target.type)
  }
  return target.isContentEditable || target.closest('textarea, select, .monaco-editor') !== null
}

function find(e: KeyboardEvent) {
  const key = e.key === ' ' ? 'space' : e.key.toLowerCase()
  for (const surface of allSurfaces()) {
    const control = surface.controls.find((control) => control.key?.toLowerCase() === key)
    if (control) return { surface: surface.name, control }
  }
  return undefined
}

function operate(surface: string, control: ControlInfo, code: string) {
  const { id, number, kind } = control
  if (kind.type === 'button') {
    held.set(code, { surface, id })
    pressControl({ surface, id }, true)
  } else if (kind.type === 'select') {
    const at = kind.options.indexOf((controlValue(number) ?? kind.default) as string)
    const next = kind.options[(at + 1) % kind.options.length]
    if (next !== undefined) setControl(surface, control, next)
  } else if (kind.type === 'cueStack') {
    play({ type: 'go', stack: kind.stack })
  } else {
    focus?.(surface, control)
  }
}

function release(code: string) {
  const control = held.get(code)
  held.delete(code)
  if (control) pressControl(control, false)
  return control !== undefined
}

/**
 * Has the keys that controls are given in code operate them, whatever is focused, and ⌘↩ and ⇧⌘↩
 * have a cue stack go and go back.
 */
export function startShortcuts() {
  window.addEventListener('keydown', (e) => {
    if (held.has(e.code)) {
      e.preventDefault()
      return
    }
    if (e.key === 'Enter' && e.metaKey && !e.ctrlKey && !e.altKey && !isTyping(e.target)) {
      const stack = currentStack()
      e.preventDefault()
      if (stack && !e.repeat) play({ type: e.shiftKey ? 'back' : 'go', stack: stack.name })
      return
    }
    // Controls that are focused use some keys themselves.
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || isTyping(e.target)) return
    const found = find(e)
    if (!found) return
    e.preventDefault()
    if (!e.repeat) operate(found.surface, found.control, e.code)
  })
  window.addEventListener('keyup', (e) => {
    // Or else the space bar would click the button that is focused.
    if (release(e.code)) e.preventDefault()
  })
  // Nobody hears keys that are let go of elsewhere.
  window.addEventListener('blur', () => {
    for (const code of [...held.keys()]) release(code)
  })
}
