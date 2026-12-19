// Builds the editor's web side; the dev port comes from the environment so parallel checkouts never collide.

import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// Tauri's own default; scripts/dev.sh passes a per-checkout port to both Vite and Tauri.
const DEFAULT_DEV_PORT = 1420

const devPort = Number(process.env.TINYPANE_EDITOR_DEV_PORT ?? DEFAULT_DEV_PORT)

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { tsconfigPaths: true },
  // Vite would otherwise wipe the Rust compiler's errors from the terminal.
  clearScreen: false,
  server: {
    port: devPort,
    // Tauri is told one port; silently moving to another would leave its window blank.
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
  },
})
