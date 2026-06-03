import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { runWithTimeout, TimeoutError } from "./runWithTimeout";

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("runWithTimeout", () => {
  it("resolves with the inner promise's value when it beats the timeout", async () => {
    const inner = Promise.resolve("ok");
    const result = await runWithTimeout(inner, 1000, "tag");
    expect(result).toBe("ok");
  });

  it("rejects with TimeoutError after the deadline if the inner never settles", async () => {
    // A promise that never settles — simulates a hung Tauri invoke.
    const inner = new Promise<string>(() => {});
    const racing = runWithTimeout(inner, 5000, "photo:hung.jpg");

    vi.advanceTimersByTime(5000);

    await expect(racing).rejects.toBeInstanceOf(TimeoutError);
    await racing.catch((e: TimeoutError) => {
      expect(e.tag).toBe("photo:hung.jpg");
      expect(e.timeoutMs).toBe(5000);
    });
  });

  it("propagates the inner rejection unchanged when it loses the race", async () => {
    const inner = Promise.reject(new Error("backend boom"));
    await expect(runWithTimeout(inner, 1000, "tag")).rejects.toThrow("backend boom");
  });

  it("does not leave a stray timer running after the inner resolves", async () => {
    const inner = Promise.resolve(42);
    await runWithTimeout(inner, 60_000, "tag");
    // If we forgot to clearTimeout, the fake-timer queue would still have a
    // pending callback — assert it's empty so the host process can exit.
    expect(vi.getTimerCount()).toBe(0);
  });
});
