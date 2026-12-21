export async function unlessStopped<T>(signal: AbortSignal, work: () => Promise<T>): Promise<{ value: T } | null> {
  if (signal.aborted) return null;
  try {
    const value = await work();
    return signal.aborted ? null : { value };
  } catch (e) {
    if (signal.aborted) return null;
    throw e;
  }
}
