import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

const source = readFileSync(join(__dirname, "DropZone.tsx"), "utf-8");

describe("DropZone last folder persistence", () => {
  it("reads lastFolder from settings store", () => {
    expect(source).toContain("lastFolder");
    expect(source).toContain("useSettingsStore");
  });

  it("saves the selected folder via setLastFolder", () => {
    expect(source).toContain("setLastFolder");
  });

  it("opens the FolderPickerModal seeded with the last folder", () => {
    // The native pickFolder/dialog flow was replaced with an in-app modal —
    // the persistence guarantee is now that lastFolder is passed as the
    // modal's initialPath so the picker re-opens at the same location.
    expect(source).toContain("FolderPickerModal");
    expect(source).toMatch(/initialPath=\{lastFolder/);
  });
});
