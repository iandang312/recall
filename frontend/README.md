# frontend

Next.js (App Router, TypeScript, Tailwind CSS) frontend for Recall.

```sh
npm install
npm run dev      # http://localhost:3000
npm run build
npm run lint
```

Copy `.env.example` to `.env.local` to point at a backend other than `http://127.0.0.1:8000`.

This Next.js version differs from older releases (for example, Cache Components is on by default). Read `AGENTS.md` and the bundled docs in `node_modules/next/dist/docs/` before changing framework-level code.
