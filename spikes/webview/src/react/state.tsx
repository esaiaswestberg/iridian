/** @jsxImportSource react */
// The straightforward way: all values in one state, passed down as props.
import { memo, useState } from 'react'
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { type Implementation, scale, text } from '../faders'

const Fader = memo(({ name, value }: { name: string; value: number }) => (
  <div className="fader">
    <div className="track">
      <div className="fill" style={{ transform: scale(value) }} />
    </div>
    <span>{name}</span>
    <span>{text(value)}</span>
  </div>
))

let set: (values: number[]) => void

function App({ count }: { count: number }) {
  const [values, setValues] = useState<number[]>(() => Array<number>(count).fill(0))
  set = setValues
  return (
    <div className="grid">
      {values.map((v, i) => (
        <Fader key={i} name={`F${i}`} value={v} />
      ))}
    </div>
  )
}

export default {
  mount: (root, count) => flushSync(() => createRoot(root).render(<App count={count} />)),
  update: (values) => flushSync(() => set(Array.from(values))),
} satisfies Implementation
