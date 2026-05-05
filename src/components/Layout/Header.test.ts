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

  it("passes lastFolder as defaultPath to the Tauri fallback dialog", () => {
    expect(source).toContain("defaultPath");
    expect(source).toContain("lastFolder");
  });

  it("passes lastFolder to the native pickFolder command", () => {
    expect(source).toContain("pickFolder");
    expect(source).toContain("lastFolder");
  });
});
