/** @jsxImportSource solid-js */
import { type Accessor, batch, createSignal, For } from 'solid-js'
import { render } from 'solid-js/web'
import { type Implementation, scale, text } from '../faders'

let setters: ((v: number) => void)[] = []

const Fader = (props: { index: number; value: Accessor<number> }) => (
  <div class="fader">
    <div class="track">
      <div class="fill" style={{ transform: scale(props.value()) }} />
    </div>
    <span>{`F${props.index}`}</span>
    <span>{text(props.value())}</span>
  </div>
)

export default {
  mount(root, count) {
    const signals = Array.from({ length: count }, () => createSignal(0))
    setters = signals.map(([, set]) => set)
    render(
      () => (
        <div class="grid">
          <For each={signals}>{([value], i) => <Fader index={i()} value={value} />}</For>
        </div>
      ),
      root,
    )
  },
  update: (values) => batch(() => values.forEach((v, i) => setters[i]!(v))),
} satisfies Implementation
