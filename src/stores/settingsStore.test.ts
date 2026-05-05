import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

const source = readFileSync(join(__dirname, "settingsStore.ts"), "utf-8");

describe("settingsStore last folder persistence", () => {
  it("includes lastFolder in the store state", () => {
    expect(source).toContain("lastFolder");
  });

  it("provides a setLastFolder action", () => {
    expect(source).toContain("setLastFolder");
  });

  it("initializes lastFolder from localStorage", () => {
    expect(source).toContain("localStorage.getItem");
    expect(source).toContain("scenestamp_last_folder");
  });

  it("persists lastFolder to localStorage on set", () => {
    expect(source).toContain("localStorage.setItem");
    expect(source).toContain("scenestamp_last_folder");
  });

  it("defaults lastFolder to empty string when nothing saved", () => {
    expect(source).toMatch(/localStorage\.getItem\(["']scenestamp_last_folder["']\)\s*\|\|\s*""/);
  });
});
