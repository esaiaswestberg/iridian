import { createRoot } from 'react-dom/client'
import 'dockview-react/dist/styles/dockview.css'
import { App } from './App'
import { loadLayout } from './layout'
import './styles.css'

const root = document.getElementById('root')
if (!root) throw new Error('Missing #root element')

// Loaded before the first render so the default layout never flashes up.
const savedLayout = await loadLayout()
createRoot(root).render(<App savedLayout={savedLayout} />)
