import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural test for the "Include subfolders" affordance in the folder
 * picker. The setting already exists (settingsStore.recursiveScan, default
 * true) and is consumed by usePhotos.loadPhotosFromFolder — this test
 * verifies the picker exposes it to the user at folder-selection time so
 * they don't have to dig into Settings to change it.
 */
describe("FolderPickerModal include-subfolders checkbox", () => {
  const source = readFileSync(
    join(__dirname, "FolderPickerModal.tsx"),
    "utf-8",
  );

  it("reads recursiveScan from useSettingsStore", () => {
    expect(source).toContain("useSettingsStore");
    expect(source).toContain("recursiveScan");
  });

  it("renders an Include subfolders checkbox bound to the setting", () => {
    expect(source).toMatch(/Include subfolders/i);
    expect(source).toMatch(/type="checkbox"[\s\S]*checked=\{recursiveScan\}/);
  });

  it("toggles recursiveScan via setRecursiveScan", () => {
    expect(source).toContain("setRecursiveScan");
  });
});
