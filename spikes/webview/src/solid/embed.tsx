/** @jsxImportSource solid-js */
import { onCleanup, onMount } from 'solid-js'
import { render } from 'solid-js/web'
import { embedEditor, embedScene } from '../embed'

function Embed(props: { start: (el: HTMLElement) => () => void }) {
  let el!: HTMLDivElement
  onMount(() => onCleanup(props.start(el)))
  return <div ref={el} style={{ height: '300px' }} />
}

export default (root: HTMLElement) =>
  render(() => [<Embed start={embedEditor} />, <Embed start={embedScene} />], root)
