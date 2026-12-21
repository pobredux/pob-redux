/** Loads each key once at a time, keeps successes, and does not retry a failure until `retryMs` has passed. */
export class BackoffCache<T> {
  private done = new Map<string, T>();
  private failed = new Map<string, number>();
  private pending = new Map<string, Promise<T | null>>();

  constructor(
    private retryMs: number,
    private now: () => number = Date.now,
  ) {}

  /** The value, null while a recent failure holds, or undefined when it has to be loaded. */
  peek(key: string): T | null | undefined {
    if (this.done.has(key)) return this.done.get(key);
    const at = this.failed.get(key);
    return at !== undefined && this.now() - at < this.retryMs ? null : undefined;
  }

  load(key: string, fetch: () => Promise<T | null>): Promise<T | null> {
    const known = this.peek(key);
    if (known !== undefined) return Promise.resolve(known);
    let inflight = this.pending.get(key);
    if (!inflight) {
      inflight = fetch()
        .catch(() => null)
        .then((value) => {
          if (value === null) this.failed.set(key, this.now());
          else {
            this.done.set(key, value);
            this.failed.delete(key);
          }
          this.pending.delete(key);
          return value;
        });
      this.pending.set(key, inflight);
    }
    return inflight;
  }

  /** Like `load`, but gives up waiting after `ms`; the load carries on for later callers. */
  async within(key: string, fetch: () => Promise<T | null>, ms: number): Promise<T | null> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<null>((resolve) => (timer = setTimeout(() => resolve(null), ms)));
    try {
      return await Promise.race([this.load(key, fetch), late]);
    } finally {
      clearTimeout(timer);
    }
  }
}
