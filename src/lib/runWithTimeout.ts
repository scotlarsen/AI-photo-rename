/**
 * Wrap a promise with a hard timeout. If the promise doesn't settle before
 * `timeoutMs`, the returned promise rejects with `TimeoutError` carrying
 * `tag` (used to identify which input timed out — e.g. a file path).
 *
 * The underlying promise is NOT cancelled (JS has no way to cancel a fetch
 * or Tauri invoke), so the caller must tolerate it eventually settling on
 * its own. The timer is cleared in either branch so the host process can
 * exit cleanly.
 */
export class TimeoutError extends Error {
  readonly tag: string;
  readonly timeoutMs: number;
  constructor(tag: string, timeoutMs: number) {
    super(`Timed out after ${timeoutMs}ms: ${tag}`);
    this.name = "TimeoutError";
    this.tag = tag;
    this.timeoutMs = timeoutMs;
  }
}

export function runWithTimeout<T>(
  promise: Promise<T>,
  timeoutMs: number,
  tag: string,
): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | null = null;
  const timeoutPromise = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new TimeoutError(tag, timeoutMs)), timeoutMs);
  });
  return Promise.race([promise, timeoutPromise]).finally(() => {
    if (timer) clearTimeout(timer);
  });
}
