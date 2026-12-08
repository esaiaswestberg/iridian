import { createRoot } from 'react-dom/client'
import 'dockview-react/dist/styles/dockview.css'
import { App } from './App'
import { connect } from './core'
import { loadLayout } from './layout'
import { connectSurfaces } from './surfaces'
import { startShortcuts } from './shortcuts'
import './styles.css'

const root = document.getElementById('root')
if (!root) throw new Error('Missing #root element')

startShortcuts()

// A file that is dropped next to the Library panel must not replace the app.
for (const event of ['dragover', 'drop'] as const) {
  window.addEventListener(event, (e) => {
    if (e.dataTransfer?.types.includes('Files')) e.preventDefault()
  })
}

// Loaded before the first render so that nothing flashes up.
const [savedLayout] = await Promise.all([loadLayout(), connect(), connectSurfaces()])
createRoot(root).render(<App savedLayout={savedLayout} />)
