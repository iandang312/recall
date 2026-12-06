// Client for the local API. URLs are relative: in production the core serves
// the console and the API from the same origin; in development Vite proxies /api.

export type Health = {
  status: 'ok'
  version: string
  protocol: number
}

export async function getHealth(signal?: AbortSignal): Promise<Health> {
  const res = await fetch('/api/health', { signal })
  if (!res.ok) {
    throw new Error(`GET /api/health failed: ${res.status}`)
  }
  return res.json()
}
