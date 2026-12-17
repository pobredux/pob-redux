const KEY = "pobredux-phone-token";

function takeToken(): string | null {
  const m = /[#&]t=([0-9a-f]{64})/.exec(location.hash);
  if (m) {
    sessionStorage.setItem(KEY, m[1]);
    history.replaceState(null, "", location.pathname);
  }
  return sessionStorage.getItem(KEY);
}

export const token = takeToken();

export class Unauthorized extends Error {}

const auth = (): HeadersInit => ({ Authorization: `Bearer ${token ?? ""}` });

export async function call<T>(method: string, params?: unknown): Promise<T> {
  const res = await fetch("/api/engine", {
    method: "POST",
    headers: { ...auth(), "Content-Type": "application/json" },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  if (res.status === 401) throw new Unauthorized();
  const body = (await res.json().catch(() => ({}))) as { result?: T; error?: string };
  if (!res.ok) throw new Error(body.error ?? `${res.status}`);
  return body.result as T;
}

export async function get(path: string): Promise<Response> {
  const res = await fetch(path, { headers: auth() });
  if (res.status === 401) throw new Unauthorized();
  return res;
}

const blobs = new Map<string, Promise<string | null>>();

/** An object URL for a file behind the token, since an `<img>` cannot send the header. */
export function blobUrl(path: string): Promise<string | null> {
  let url = blobs.get(path);
  if (!url) {
    url = get(path)
      .then((r) => (r.ok ? r.blob() : null))
      .then((b) => (b ? URL.createObjectURL(b) : null))
      .catch(() => null);
    blobs.set(path, url);
  }
  return url;
}

export type Rev = { rev: number; build: string | null; game: string };

export async function watch(onRev: (r: Rev) => void, signal: AbortSignal): Promise<void> {
  const res = await fetch("/api/events", { headers: auth(), signal });
  if (res.status === 401) throw new Unauthorized();
  if (!res.ok || !res.body) throw new Error(`${res.status}`);
  const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
  let buf = "";
  for (;;) {
    const { value, done } = await reader.read();
    if (done) return;
    buf += value;
    let end: number;
    while ((end = buf.indexOf("\n\n")) >= 0) {
      const frame = buf.slice(0, end);
      buf = buf.slice(end + 2);
      const data = frame.split("\n").find((l) => l.startsWith("data: "));
      if (data) onRev(JSON.parse(data.slice(6)) as Rev);
    }
  }
}
