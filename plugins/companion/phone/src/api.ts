const LINK = "pobredux-phone-token";
const PHONE = "pobredux-phone";
const HEX = /^[0-9a-f]{64}$/;

export const auth = { token: null as string | null, paired: false };

async function accepted(token: string): Promise<boolean> {
  const res = await fetch("/api/engine", {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify({ method: "build_rev", params: null }),
  }).catch(() => null);
  return !!res && res.status !== 401;
}

async function pair(link: string): Promise<string | null> {
  const res = await fetch("/api/pair", { method: "POST", headers: { Authorization: `Bearer ${link}` } }).catch(() => null);
  if (!res?.ok) return null;
  const body = (await res.json().catch(() => ({}))) as { token?: string };
  return body.token && HEX.test(body.token) ? body.token : null;
}

// The token stays in the address so a home screen shortcut keeps it: iOS gives home screen pages their own storage.
export async function signIn(): Promise<void> {
  const link = /[#&]t=([0-9a-f]{64})/.exec(location.hash)?.[1] ?? null;
  const fromUrl = new URLSearchParams(location.search).get("phone");
  let phone = (fromUrl && HEX.test(fromUrl) ? fromUrl : null) ?? localStorage.getItem(PHONE);
  if (phone && link && !(await accepted(phone))) phone = null;
  if (!phone && link) phone = await pair(link);
  if (phone) {
    localStorage.setItem(PHONE, phone);
    history.replaceState(null, "", `/?phone=${phone}`);
    auth.token = phone;
    auth.paired = true;
    return;
  }
  if (link) {
    sessionStorage.setItem(LINK, link);
    history.replaceState(null, "", "/");
  }
  auth.token = sessionStorage.getItem(LINK);
}

export function unpair() {
  localStorage.removeItem(PHONE);
  history.replaceState(null, "", "/");
}

export class Unauthorized extends Error {}

const headers = (): HeadersInit => ({ Authorization: `Bearer ${auth.token ?? ""}` });

export async function call<T>(method: string, params?: unknown): Promise<T> {
  const res = await fetch("/api/engine", {
    method: "POST",
    headers: { ...headers(), "Content-Type": "application/json" },
    body: JSON.stringify({ method, params: params ?? null }),
  });
  if (res.status === 401) throw new Unauthorized();
  const body = (await res.json().catch(() => ({}))) as { result?: T; error?: string };
  if (!res.ok) throw new Error(body.error ?? `${res.status}`);
  return body.result as T;
}

export async function get(path: string): Promise<Response> {
  const res = await fetch(path, { headers: headers() });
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
  const res = await fetch("/api/events", { headers: headers(), signal });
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
