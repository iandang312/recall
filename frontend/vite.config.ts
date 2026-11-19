import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig, loadEnv } from 'vite'

// The console only calls relative /api/... URLs. In production the core serves
// the console and the API from the same origin. In development, Vite proxies
// /api to the local API (override with API_URL in .env.local).
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), '')
  const apiUrl = env.API_URL ?? 'http://127.0.0.1:8000'

  return {
    plugins: [react(), tailwindcss()],
    server: {
      proxy: {
        '/api': apiUrl,
      },
    },
  }
})
