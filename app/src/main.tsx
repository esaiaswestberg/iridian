import { createRoot } from 'react-dom/client'
import 'dockview-react/dist/styles/dockview.css'
import { App } from './App'
import { connect } from './core'
import { loadLayout } from './layout'
import { connectSurfaces } from './surfaces'
import './styles.css'

const root = document.getElementById('root')
if (!root) throw new Error('Missing #root element')

// Loaded before the first render so that nothing flashes up.
const [savedLayout] = await Promise.all([loadLayout(), connect(), connectSurfaces()])
createRoot(root).render(<App savedLayout={savedLayout} />)
