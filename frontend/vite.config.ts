import { existsSync, readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'

import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig, loadEnv } from 'vite'

/** Recall's data folder, matching the core's `default_data_dir`. */
function dataDir(): string {
  if (process.platform === 'win32') {
    return join(process.env.LOCALAPPDATA ?? join(homedir(), 'AppData', 'Local'), 'recall')
  }
  if (process.platform === 'darwin') {
    return join(homedir(), 'Library', 'Application Support', 'recall')
  }
  return join(process.env.XDG_DATA_HOME ?? join(homedir(), '.local', 'share'), 'recall')
}

/**
 * The running core's URL, read from the `core.json` it publishes. The core's port is
 * picked by the OS, so this is how the dev server finds it. Undefined when no core is
 * running; start the core first, or restart Vite after the core restarts.
 */
function runningCoreUrl(): string | undefined {
  const file = join(dataDir(), 'core.json')
  if (!existsSync(file)) return undefined
  const { port } = JSON.parse(readFileSync(file, 'utf8')) as { port: number }
  return `http://127.0.0.1:${port}`
}

/**
 * The console only calls relative /api/... URLs. In production the core serves the
 * console and the API from the same origin. In development, Vite proxies /api to the
 * running core, or to API_URL when set (in .env.local).
 */
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), '')
  const apiUrl = env.API_URL || runningCoreUrl()
  if (!apiUrl) {
    console.warn('No Recall core is running: start it (cargo run in core/), then restart Vite.')
  }

  return {
    plugins: [react(), tailwindcss()],
    server: {
      proxy: apiUrl ? { '/api': apiUrl } : undefined,
    },
  }
})
