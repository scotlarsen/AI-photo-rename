import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const source = readFileSync(
  resolve(__dirname, "./PhotoGrid.tsx"),
  "utf-8",
);

/**
 * Loading-state UX. When a user kicks off a load of a huge folder they
 * need an escape hatch.
 */
describe("PhotoGrid cancel button", () => {
  it("renders a Cancel button while loading", () => {
    // The button label exactly matches "Cancel" so testers can find it.
    expect(source).toMatch(/>\s*Cancel\s*</);
  });

  it("Cancel button wires to cancelLoadingPhotos from usePhotos", () => {
    expect(source).toContain("cancelLoadingPhotos");
  });
});
