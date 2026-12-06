/** @jsxImportSource react */
import { useEffect, useRef } from 'react'
import { createRoot } from 'react-dom/client'
import { embedEditor, embedScene } from '../embed'

function Embed({ start }: { start: (el: HTMLElement) => () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => start(ref.current!), [start])
  return <div ref={ref} style={{ height: 300 }} />
}

export default (root: HTMLElement) => {
  const r = createRoot(root)
  r.render([<Embed key="e" start={embedEditor} />, <Embed key="s" start={embedScene} />])
  return () => r.unmount()
}
