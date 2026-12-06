/** @jsxImportSource react */
// Each fader subscribes to its own value in an external store.
import { useSyncExternalStore } from 'react'
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { type Implementation, scale, text } from '../faders'

let current: Float32Array
const listeners: (() => void)[] = []

function Fader({ index }: { index: number }) {
  const value = useSyncExternalStore(
    (listener) => {
      listeners[index] = listener
      return () => {}
    },
    () => current[index]!,
  )
  return (
    <div className="fader">
      <div className="track">
        <div className="fill" style={{ transform: scale(value) }} />
      </div>
      <span>{`F${index}`}</span>
      <span>{text(value)}</span>
    </div>
  )
}

export default {
  mount(root, count) {
    current = new Float32Array(count)
    flushSync(() =>
      createRoot(root).render(
        <div className="grid">
          {Array.from({ length: count }, (_, i) => (
            <Fader key={i} index={i} />
          ))}
        </div>,
      ),
    )
  },
  update(values) {
    current = values.slice()
    flushSync(() => listeners.forEach((l) => l()))
  },
} satisfies Implementation
