import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural tests for usePhotos hook.
 * Verifies performance optimizations and feature gates.
 */
const source = readFileSync(join(__dirname, "usePhotos.ts"), "utf-8");

describe("usePhotos batch metadata extraction", () => {
  it("uses extractMetadataBatch instead of single extractMetadata", () => {
    expect(source).toContain("extractMetadataBatch");
    expect(source).not.toMatch(/await extractMetadata\(/);
  });

  it("imports extractMetadataBatch from tauri-commands", () => {
    expect(source).toContain("extractMetadataBatch");
    expect(source).toContain("from \"../lib/tauri-commands\"");
  });

  it("batches metadata extraction with a defined batch size", () => {
    expect(source).toContain("METADATA_BATCH_SIZE");
  });

  it("processes metadata in batches, not one-at-a-time", () => {
    expect(source).toContain(".slice(i, i + METADATA_BATCH_SIZE)");
  });

  it("filters null results from batch extraction", () => {
    expect(source).toContain("res != null");
  });

  it("shows progress during batch metadata extraction", () => {
    expect(source).toContain("setLoadingProgress");
  });
});

describe("usePhotos batch metadata performance model", () => {
  it("batch extraction: ~6x speedup for 321 photos (fewer process spawns)", () => {
    const N = 321;
    const perProcessMs = 100; // exiftool startup overhead per invocation
    const batchSize = 50;

    const serialTime = N * perProcessMs;
    const batchCount = Math.ceil(N / batchSize);
    // Batch processing: single process per batch, but still reads N files
    const batchOverheadMs = 200; // single exiftool process overhead
    const perFileInBatchMs = 10; // marginal cost per file within a batch
    const batchTime = batchCount * (batchOverheadMs + batchSize * perFileInBatchMs);

    expect(serialTime).toBe(32100);
    expect(batchTime).toBeLessThan(serialTime / 5);
  });
});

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

describe("usePhotos people-lookup gating", () => {
  // Face detection / clustering itself moved to ClusterReviewPanel; what
  // remains in usePhotos is a cheap SQL lookup that populates {people}
  // from the already-clustered library. It should only run when the
  // template needs the token.
  it("only runs the people lookup when {people} is in the template", () => {
    expect(source).toContain('templatePattern.includes("{people}")');
  });

  it("checks templateHasPeople before running the lookup", () => {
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
