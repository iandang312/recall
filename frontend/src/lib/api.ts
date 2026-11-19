// Server-side client for the Recall backend (backend/).
const API_URL = process.env.RECALL_API_URL ?? "http://127.0.0.1:8000";

export type Health = {
  status: "ok";
  version: string;
};

export async function getHealth(): Promise<Health> {
  const res = await fetch(`${API_URL}/api/health`);
  if (!res.ok) {
    throw new Error(`GET /api/health failed: ${res.status}`);
  }
  return res.json();
}
