# frontend

Recall's local console: setup, inspection and benchmark results. A client-side app built with Vite, React, TypeScript and Tailwind CSS.

```sh
npm install
npm run dev       # http://localhost:5173, proxies /api to the local API
npm run build     # type-check, then build static files into dist/
npm run lint      # Oxlint
npm run preview   # serve the production build locally
```

The console only calls relative `/api/...` URLs. In production, the Rust core embeds the built files from `dist/` and serves them and the API from the same origin. In development, Vite proxies `/api` to `http://127.0.0.1:8000`; copy `.env.example` to `.env.local` to change that.
