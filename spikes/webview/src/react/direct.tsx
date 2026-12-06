/** @jsxImportSource react */
// React renders the structure. Values are written straight to the DOM.
import { useLayoutEffect, useRef } from 'react'
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { type Implementation, scale, text } from '../faders'

const listeners: ((v: number) => void)[] = []

function Fader({ index }: { index: number }) {
  const fill = useRef<HTMLDivElement>(null)
  const label = useRef<HTMLSpanElement>(null)
  useLayoutEffect(() => {
    listeners[index] = (v) => {
      fill.current!.style.transform = scale(v)
      ;(label.current!.firstChild as Text).data = text(v)
    }
  }, [index])
  return (
    <div className="fader">
      <div className="track">
        <div className="fill" ref={fill} style={{ transform: scale(0) }} />
      </div>
      <span>{`F${index}`}</span>
      <span ref={label}>0</span>
    </div>
  )
}

export default {
  mount(root, count) {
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
  update: (values) => values.forEach((v, i) => listeners[i]!(v)),
} satisfies Implementation
