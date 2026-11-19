import { useEffect, useState } from 'react'

import { getHealth } from './lib/api'

type Status = 'checking' | 'ok' | 'unreachable'

function BackendStatus() {
  const [status, setStatus] = useState<Status>('checking')

  useEffect(() => {
    const controller = new AbortController()
    getHealth(controller.signal)
      .then(() => setStatus('ok'))
      .catch((err: unknown) => {
        if (!controller.signal.aborted) setStatus('unreachable')
        if (!(err instanceof DOMException && err.name === 'AbortError')) console.debug(err)
      })
    return () => controller.abort()
  }, [])

  if (status === 'checking') {
    return <p className="text-zinc-500">Checking backend…</p>
  }
  if (status === 'unreachable') {
    return (
      <p className="text-red-700 dark:text-red-400">
        Backend unreachable. Start it with <code>uv run fastapi dev</code> in <code>backend/</code>.
      </p>
    )
  }
  return <p className="text-green-700 dark:text-green-400">Backend ok</p>
}

export default function App() {
  return (
    <main className="mx-auto flex min-h-screen w-full max-w-2xl flex-col gap-4 px-4 py-16">
      <h1 className="text-3xl font-semibold tracking-tight">Recall</h1>
      <BackendStatus />
    </main>
  )
}
