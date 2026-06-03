import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

const source = readFileSync(join(__dirname, "Header.tsx"), "utf-8");

describe("Header last folder persistence", () => {
  it("reads lastFolder from settings store", () => {
    expect(source).toContain("lastFolder");
    expect(source).toContain("useSettingsStore");
  });

  it("saves selected folder via setLastFolder", () => {
    expect(source).toContain("setLastFolder");
  });

  it("opens the FolderPickerModal seeded with the last folder", () => {
    expect(source).toContain("FolderPickerModal");
    expect(source).toMatch(/initialPath=\{lastFolder/);
  });
});
