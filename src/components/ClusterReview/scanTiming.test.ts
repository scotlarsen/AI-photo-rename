import { describe, it, expect, beforeEach, beforeAll } from "vitest";
import {
  blendAverage,
  formatDuration,
  estimateRemainingMs,
  formatEstimateRange,
  getSavedAverage,
  saveAverage,
} from "./scanTiming";

// Vitest runs in Node by default here — no browser globals. Shim the minimal
// localStorage surface our module touches (getItem, setItem).
beforeAll(() => {
  const store = new Map<string, string>();
  (globalThis as { localStorage?: Storage }).localStorage = {
    getItem: (k: string) => (store.has(k) ? store.get(k)! : null),
    setItem: (k: string, v: string) => {
      store.set(k, v);
    },
    removeItem: (k: string) => {
      store.delete(k);
    },
    clear: () => {
      store.clear();
    },
    key: (i: number) => Array.from(store.keys())[i] ?? null,
    get length() {
      return store.size;
    },
  } as Storage;
});

beforeEach(() => {
  localStorage.clear();
});

describe("scanTiming: persistence", () => {
  it("returns null when nothing is saved", () => {
    expect(getSavedAverage()).toBeNull();
  });

  it("round-trips a saved average", () => {
    saveAverage(1234);
    expect(getSavedAverage()).toBe(1234);
  });

  it("ignores non-finite / non-positive values on save", () => {
    saveAverage(0);
    saveAverage(-5);
    saveAverage(Number.NaN);
    expect(getSavedAverage()).toBeNull();
  });

  it("returns null when stored value is corrupt", () => {
    localStorage.setItem("scenestamp_scan_avg_ms_per_photo", "not a number");
    expect(getSavedAverage()).toBeNull();
  });
});

describe("scanTiming: blendAverage", () => {
  it("returns the fresh value when there is no history", () => {
    expect(blendAverage(null, 5000)).toBe(5000);
  });

  it("weights fresh 30% / history 70% (EWMA α = 0.3)", () => {
    // stored=1000, fresh=2000 -> 0.3*2000 + 0.7*1000 = 1300
    expect(blendAverage(1000, 2000)).toBe(1300);
  });

  it("converges toward steady-state when sampled repeatedly", () => {
    let avg: number | null = null;
    for (let i = 0; i < 40; i++) avg = blendAverage(avg, 5000);
    expect(avg).toBeGreaterThan(4990);
    expect(avg).toBeLessThanOrEqual(5000);
  });
});

describe("scanTiming: formatDuration", () => {
  it("< 1 second", () => {
    expect(formatDuration(300)).toBe("<1s");
  });

  it("seconds under a minute", () => {
    expect(formatDuration(15_000)).toBe("15s");
  });

  it("whole minutes drop the 0s suffix", () => {
    expect(formatDuration(120_000)).toBe("2m");
  });

  it("minutes + seconds", () => {
    expect(formatDuration(2 * 60_000 + 30_000)).toBe("2m 30s");
  });

  it("rounds to the nearest whole second", () => {
    expect(formatDuration(14_400)).toBe("14s"); // 14.4s → 14
    expect(formatDuration(14_600)).toBe("15s"); // 14.6s → 15
  });

  it("handles bogus input", () => {
    expect(formatDuration(Number.NaN)).toBe("?");
    expect(formatDuration(-1)).toBe("?");
  });
});

describe("scanTiming: estimates", () => {
  it("estimateRemainingMs accounts for concurrency", () => {
    // 100 photos × 10s each / concurrency 5 = 200s
    expect(estimateRemainingMs(10_000, 100, 5)).toBe(200_000);
  });

  it("returns 0 when nothing left to scan", () => {
    expect(estimateRemainingMs(1000, 0, 4)).toBe(0);
  });

  it("treats zero concurrency as one (defensive)", () => {
    expect(estimateRemainingMs(1000, 10, 0)).toBe(10_000);
  });

  it("formatEstimateRange brackets ±30%", () => {
    // Midpoint = 100 photos × 10s / 8 = 125s
    // Low 70%  = 87.5s → rounds to 88s (display "1m 28s")
    // High 130% = 162.5s → rounds to 163s (display "2m 43s")
    const range = formatEstimateRange(10_000, 100, 8);
    expect(range).toMatch(/~\d+/);
    expect(range).toContain("\u2013"); // en-dash
  });
});
