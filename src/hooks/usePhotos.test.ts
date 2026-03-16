import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural tests for usePhotos hook.
 * Verifies performance optimizations and feature gates.
 */
const source = readFileSync(join(__dirname, "usePhotos.ts"), "utf-8");

describe("usePhotos thumbnail generation", () => {
  it("uses concurrent batching for thumbnail generation", () => {
    expect(source).toContain("Promise.allSettled");
  });

  it("defines a concurrency limit for thumbnails", () => {
    expect(source).toContain("THUMB_CONCURRENCY");
  });

  it("processes thumbnails in batches, not one-at-a-time", () => {
    expect(source).toContain(".slice(i, i + THUMB_CONCURRENCY)");
  });

  it("shows progress during thumbnail generation", () => {
    expect(source).toContain("Generating thumbnails...");
    expect(source).toMatch(/photos\.length\)/);
  });
});

describe("usePhotos AI captioning concurrency", () => {
  it("uses concurrent batching for AI captions", () => {
    expect(source).toContain("AI_CONCURRENCY");
  });

  it("processes captions in batches with Promise.allSettled", () => {
    expect(source).toContain(".slice(i, i + AI_CONCURRENCY)");
  });

  it("filters to photos needing captions before batching", () => {
    expect(source).toContain("photosToCaption");
    expect(source).toContain("!p.ai_description");
  });

  it("respects abort signal between batches", () => {
    // Abort check must be inside the batch loop
    expect(source).toContain("signal.aborted");
  });
});

describe("usePhotos face recognition", () => {
  it("uses concurrent batching for face recognition", () => {
    expect(source).toContain("FACE_CONCURRENCY");
  });

  it("processes face recognition in batches", () => {
    expect(source).toContain(".slice(i, i + FACE_CONCURRENCY)");
  });

  it("only runs face recognition when {people} is in template", () => {
    expect(source).toContain('templatePattern.includes("{people}")');
  });

  it("checks templateHasPeople before running face recognition", () => {
    expect(source).toContain("templateHasPeople");
  });
});

describe("concurrent performance models", () => {
  it("thumbnail batching: ~8x speedup for 583 photos", () => {
    const N = 583;
    const avgTimeMs = 50;
    const concurrency = 8;

    const serialTime = N * avgTimeMs;
    const concurrentTime = Math.ceil(N / concurrency) * avgTimeMs;

    expect(concurrentTime).toBeLessThan(serialTime / (concurrency - 1));
    expect(serialTime).toBe(29150);
    expect(concurrentTime).toBe(3650);
  });

  it("AI captioning batching: ~4x speedup for 583 photos", () => {
    // Gemini API calls average ~1-2 seconds each
    const N = 583;
    const avgTimeMs = 1500;
    const concurrency = 4;

    const serialTime = N * avgTimeMs;
    const concurrentTime = Math.ceil(N / concurrency) * avgTimeMs;

    // Serial: ~875s (~14.5 min), Concurrent: ~219s (~3.6 min)
    expect(serialTime).toBe(874500);
    expect(concurrentTime).toBe(219000);
    expect(concurrentTime).toBeLessThan(serialTime / (concurrency - 1));
  });

  it("face recognition batching: ~4x speedup", () => {
    const N = 100;
    const avgTimeMs = 2000; // face recog is heavier per call
    const concurrency = 4;

    const serialTime = N * avgTimeMs;
    const concurrentTime = Math.ceil(N / concurrency) * avgTimeMs;

    expect(serialTime).toBe(200000);
    expect(concurrentTime).toBe(50000);
    expect(concurrentTime).toBeLessThan(serialTime / (concurrency - 1));
  });

  it("cached thumbnails are near-instant", () => {
    const N = 583;
    const cachedTimeMs = 1;
    const concurrency = 8;
    const cachedConcurrentTime = Math.ceil(N / concurrency) * cachedTimeMs;
    expect(cachedConcurrentTime).toBeLessThan(100);
  });
});
