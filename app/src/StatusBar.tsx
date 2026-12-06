// Placeholders until the core reports real status. See docs/architecture/app.md.
const items = ['Mode', 'Engine', 'Script', 'Output', 'Clock', 'Tempo', 'MIDI', 'OSC']

export function StatusBar() {
  return (
    <footer className="status-bar">
      {items.map((label) => (
        <span key={label}>
          {label} <span className="status-value">–</span>
        </span>
      ))}
    </footer>
  )
}
