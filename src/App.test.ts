import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural test: the main content area in App.tsx must be a flex column
 * container so that child views (like RenamePreview) can use flex-1 to
 * fill available height and keep fixed footers visible.
 */
describe("App layout structure", () => {
  const source = readFileSync(join(__dirname, "App.tsx"), "utf-8");

  it("main content area is a flex column container", () => {
    expect(source).toContain('className="flex-1 flex flex-col overflow-hidden"');
  });

  it("outer shell uses flex-col h-screen", () => {
    expect(source).toContain("flex flex-col h-screen");
  });
});
