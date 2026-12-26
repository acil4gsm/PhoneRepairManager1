import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import AppErrorBoundary from './app/components/AppErrorBoundary'

async function startApplication() {
  // The WebDriverIO bridge is loaded only by the dedicated E2E Vite mode.
  // It is excluded from normal production frontend bundles.
  if (import.meta.env.MODE === 'e2e') {
    await import('@wdio/tauri-plugin')
  }

  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <AppErrorBoundary>
        <App />
      </AppErrorBoundary>
    </StrictMode>,
  )
}

void startApplication()
