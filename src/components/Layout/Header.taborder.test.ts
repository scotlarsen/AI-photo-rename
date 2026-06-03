import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const source = readFileSync(
  resolve(__dirname, "./Header.tsx"),
  "utf-8",
);

/**
 * Tab order follows the user workflow:
 *   1. Photos          — load / select photos
 *   2. Organize Faces  — label people so {people} works in the template
 *   3. Rename Preview  — preview and apply renames
 *   4. Settings        — configure everything
 *
 * The component used to render Rename Preview before Organize Faces; this
 * test pins the new step-order.
 */
describe("Header tab order", () => {
  it("renders the four tabs in step order: Photos, Organize Faces, Rename Preview, Settings", () => {
    // JSX indents the label text, so allow whitespace between `>` and the label.
    const find = (label: string) =>
      source.search(new RegExp(`>\\s*${label}\\s*<`));

    const idxPhotos = find("Photos");
    const idxOrganize = find("Organize Faces");
    const idxRename = find("Rename Preview");
    const idxSettings = find("Settings");

    expect(idxPhotos).toBeGreaterThan(-1);
    expect(idxOrganize).toBeGreaterThan(-1);
    expect(idxRename).toBeGreaterThan(-1);
    expect(idxSettings).toBeGreaterThan(-1);

    expect(idxPhotos).toBeLessThan(idxOrganize);
    expect(idxOrganize).toBeLessThan(idxRename);
    expect(idxRename).toBeLessThan(idxSettings);
  });
});
