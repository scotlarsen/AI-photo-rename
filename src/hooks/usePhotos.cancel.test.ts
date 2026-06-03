import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const source = readFileSync(
  resolve(__dirname, "./usePhotos.ts"),
  "utf-8",
);

/**
 * Cancel-load wiring. Loading a giant folder (e.g. 25k photos) can take
 * minutes — the user needs a way to abort without killing the app.
 */
describe("usePhotos cancel-load", () => {
  it("exports cancelLoadingPhotos from the hook", () => {
    expect(source).toContain("cancelLoadingPhotos");
    expect(source).toMatch(/return\s*\{[^}]*cancelLoadingPhotos/);
  });

  it("uses an AbortController for the load path", () => {
    // There's already one for AI generation; loading needs its own so
    // cancelling a load doesn't also kill an in-flight AI run (or vice
    // versa).
    expect(source).toMatch(/loadAbortRef|loadAbortController/);
  });

  it("checks the abort signal between metadata batches so cancel is responsive", () => {
    const loadFn = source.slice(
      source.indexOf("loadPhotosFromFolder"),
      source.indexOf("generateAiDescriptions"),
    );
    // Some form of abort-check must appear inside the metadata-batch loop.
    expect(loadFn).toMatch(/signal\.aborted|loadAbortRef\.current/);
  });
});
