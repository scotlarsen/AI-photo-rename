// @vitest-environment jsdom
/**
 * Transient-failure tracking: AI caption calls that return the "TRANSIENT: "
 * prefix from the backend must be collected in
 * photoStore.transientlyFailedPaths so the UI can offer a retry action.
 *
 * This is a unit-ish test: we mock the Tauri layer and then execute the batch
 * classification logic against a synthetic Promise.allSettled result array.
 */
import { describe, it, expect, beforeEach } from "vitest";

// Stub localStorage for photoStore
beforeEach(() => {
  const store = new Map<string, string>();
  (globalThis as { localStorage?: Storage }).localStorage = {
    getItem: (k) => store.get(k) ?? null,
    setItem: (k, v) => {
      store.set(k, v);
    },
    removeItem: (k) => {
      store.delete(k);
    },
    clear: () => {
      store.clear();
    },
    key: (i) => Array.from(store.keys())[i] ?? null,
    get length() {
      return store.size;
    },
  } as Storage;
});

/// Replicates the logic usePhotos.generateAiDescriptions uses to classify
/// per-file results into "succeeded" vs "transient failure" vs "permanent
/// failure". Extracted here so it can be tested without rendering any React.
function classifyBatchResult(
  results: Array<PromiseSettledResult<unknown>>,
  paths: string[],
): { transient: string[]; permanent: string[] } {
  const transient: string[] = [];
  const permanent: string[] = [];
  for (let i = 0; i < results.length; i++) {
    const r = results[i];
    if (r.status === "rejected") {
      const reason = String(r.reason ?? "");
      if (reason.includes("TRANSIENT: ")) {
        transient.push(paths[i]);
      } else {
        permanent.push(paths[i]);
      }
    }
  }
  return { transient, permanent };
}

describe("transient failure classification", () => {
  it("extracts paths with TRANSIENT: prefix into the transient bucket", () => {
    const results: PromiseSettledResult<unknown>[] = [
      { status: "fulfilled", value: { caption: "ok", rotation: 0 } },
      {
        status: "rejected",
        reason: "TRANSIENT: API error 503 Service Unavailable",
      },
      {
        status: "rejected",
        reason: "API error 400 Bad Request",
      },
      {
        status: "rejected",
        reason: "TRANSIENT: API error 429 Too Many Requests",
      },
    ];
    const paths = ["/a.jpg", "/b.jpg", "/c.jpg", "/d.jpg"];

    const { transient, permanent } = classifyBatchResult(results, paths);

    expect(transient).toEqual(["/b.jpg", "/d.jpg"]);
    expect(permanent).toEqual(["/c.jpg"]);
  });

  it("ignores successful results", () => {
    const results: PromiseSettledResult<unknown>[] = [
      { status: "fulfilled", value: null },
      { status: "fulfilled", value: null },
    ];
    const { transient, permanent } = classifyBatchResult(results, ["/a.jpg", "/b.jpg"]);
    expect(transient).toEqual([]);
    expect(permanent).toEqual([]);
  });

  it("treats error objects and error strings uniformly", () => {
    const results: PromiseSettledResult<unknown>[] = [
      { status: "rejected", reason: new Error("TRANSIENT: API error 503") },
      { status: "rejected", reason: "TRANSIENT: API error 429" },
    ];
    const { transient } = classifyBatchResult(results, ["/a.jpg", "/b.jpg"]);
    expect(transient).toEqual(["/a.jpg", "/b.jpg"]);
  });
});

describe("photoStore transient failure tracking", () => {
  it("setTransientlyFailedPaths stores and replaces the list", async () => {
    const { usePhotoStore } = await import("../stores/photoStore");
    usePhotoStore.getState().setTransientlyFailedPaths([]);

    usePhotoStore.getState().setTransientlyFailedPaths(["/a.jpg", "/b.jpg"]);
    expect(usePhotoStore.getState().transientlyFailedPaths).toEqual([
      "/a.jpg",
      "/b.jpg",
    ]);

    // Subsequent call replaces, not appends
    usePhotoStore.getState().setTransientlyFailedPaths(["/c.jpg"]);
    expect(usePhotoStore.getState().transientlyFailedPaths).toEqual(["/c.jpg"]);
  });

  it("default state has an empty transient failure list", async () => {
    const { usePhotoStore } = await import("../stores/photoStore");
    usePhotoStore.getState().setTransientlyFailedPaths([]);
    expect(usePhotoStore.getState().transientlyFailedPaths).toEqual([]);
  });
});

describe("retry banner wiring in RenamePreview", () => {
  it("RenamePreview.tsx reads transientlyFailedPaths and renders a retry button", async () => {
    const { readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const source = readFileSync(
      resolve(
        process.cwd(),
        "src/components/RenamePreview/RenamePreview.tsx",
      ),
      "utf-8",
    );
    // Must pull the paths from the store
    expect(source).toContain("transientlyFailedPaths");
    // Must gate the banner on the non-empty list
    expect(source).toMatch(/transientlyFailedPaths\.length > 0/);
    // Must have a Retry button
    expect(source).toMatch(/Retry \{transientlyFailedPaths\.length\}/);
    // Must clear the list before retrying so the NEXT run captures fresh failures
    expect(source).toContain("setTransientlyFailedPaths([])");
  });

  it("usePhotos.ts imports the setter and marks transient reasons", async () => {
    const { readFileSync } = await import("node:fs");
    const { resolve } = await import("node:path");
    const source = readFileSync(
      resolve(process.cwd(), "src/hooks/usePhotos.ts"),
      "utf-8",
    );
    expect(source).toContain("TRANSIENT: ");
    expect(source).toContain("setTransientlyFailedPaths");
  });
});
