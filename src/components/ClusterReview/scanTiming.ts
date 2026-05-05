/**
 * Per-photo scan-time tracking for ETA display.
 *
 * Stored as a simple exponentially-weighted moving average in localStorage
 * so estimates improve across sessions without unbounded drift from old
 * outliers. First-run callers get `null` and show "timing unknown" in the UI.
 *
 * Separated from the component so it can be unit-tested without touching
 * Zustand, Tauri, or React.
 */

const STORAGE_KEY = "scenestamp_scan_avg_ms_per_photo";
const EWMA_ALPHA = 0.3; // weight of the latest run vs. historical average

export function getSavedAverage(): number | null {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return null;
    const n = parseFloat(raw);
    return Number.isFinite(n) && n > 0 ? n : null;
  } catch {
    return null;
  }
}

export function saveAverage(avgMs: number): void {
  if (!Number.isFinite(avgMs) || avgMs <= 0) return;
  try {
    localStorage.setItem(STORAGE_KEY, avgMs.toString());
  } catch {
    // Ignore storage errors; estimate is advisory
  }
}

/// Blend a fresh sample (this run's avg) into the stored historical average.
/// Returns the new average WITHOUT persisting — caller decides when to save.
export function blendAverage(
  stored: number | null,
  freshAvgMs: number,
): number {
  if (stored === null) return freshAvgMs;
  return EWMA_ALPHA * freshAvgMs + (1 - EWMA_ALPHA) * stored;
}

/// Format ms as "Xm Ys" / "Xs" / "<1s". Uses whole seconds, no fractions,
/// so the display doesn't jitter.
export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return "?";
  const seconds = Math.round(ms / 1000);
  if (seconds < 1) return "<1s";
  if (seconds < 60) return `${seconds}s`;
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return s === 0 ? `${m}m` : `${m}m ${s}s`;
}

/// Given historical per-photo ms and photos remaining, compute an estimated
/// time-to-completion in ms accounting for concurrency.
export function estimateRemainingMs(
  avgMsPerPhoto: number,
  photosRemaining: number,
  concurrency: number,
): number {
  if (photosRemaining <= 0) return 0;
  const effectiveConcurrency = Math.max(1, concurrency);
  return (avgMsPerPhoto * photosRemaining) / effectiveConcurrency;
}

/// Format an estimate range (±30%) for the pre-scan display.
export function formatEstimateRange(
  avgMsPerPhoto: number,
  photosTotal: number,
  concurrency: number,
): string {
  const mid = estimateRemainingMs(avgMsPerPhoto, photosTotal, concurrency);
  const low = mid * 0.7;
  const high = mid * 1.3;
  return `~${formatDuration(low)}\u2013${formatDuration(high)}`;
}
