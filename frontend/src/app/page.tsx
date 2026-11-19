import { Suspense } from "react";

import { getHealth, type Health } from "@/lib/api";

async function BackendStatus() {
  let health: Health | null = null;
  try {
    health = await getHealth();
  } catch {
    // Rendered below as "unreachable".
  }

  if (!health) {
    return (
      <p className="text-red-700 dark:text-red-400">
        Backend unreachable. Start it with <code>uv run recall-api</code> in{" "}
        <code>backend/</code>.
      </p>
    );
  }
  return (
    <p className="text-green-700 dark:text-green-400">
      Backend {health.status} (v{health.version})
    </p>
  );
}

export default function Home() {
  return (
    <main className="mx-auto flex w-full max-w-2xl flex-1 flex-col gap-4 px-4 py-16">
      <h1 className="text-3xl font-semibold tracking-tight">Recall</h1>
      <Suspense fallback={<p className="text-zinc-500">Checking backend…</p>}>
        <BackendStatus />
      </Suspense>
    </main>
  );
}
