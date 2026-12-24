export const POB_CODE_SITE = "PoB code";
// Rust's str::trim set, so the approved host is the one the reader fetches.
const RUST_TRIM = /^[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+|[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]+$/g;

const BY_SOURCE = new Set(["read_build_source", "compare_build"]);

/** The host a lookup reads. A build tool fetches only `source`, so its `url` is ignored. */
export function lookupHost(name: string, args: unknown): string {
  const a = (args ?? {}) as { url?: unknown; source?: unknown };
  const raw = String((BY_SOURCE.has(name) ? a.source : a.url) ?? "").replace(RUST_TRIM, "");
  if (BY_SOURCE.has(name) && !/^https?:\/\//.test(raw)) return POB_CODE_SITE;
  try {
    return new URL(raw).hostname.replace(/^www\./, "");
  } catch {
    return "";
  }
}
