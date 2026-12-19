// Mounts the editor into the Tauri window.

import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { App } from '@/app'

import './app.css'

const rootElement = document.getElementById('root')

if (rootElement) {
  createRoot(rootElement).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
}
