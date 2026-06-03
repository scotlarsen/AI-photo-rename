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

describe("App auth gate (hard gate on first launch)", () => {
  const source = readFileSync(join(__dirname, "App.tsx"), "utf-8");

  it("imports the AuthGate component", () => {
    expect(source).toMatch(/import\s*{\s*AuthGate\s*}\s*from\s*["']\.\/components\/Auth\/AuthGate["']/);
  });

  it("renders AuthGate when the user is not authenticated", () => {
    expect(source).toContain("<AuthGate");
  });

  it("does not offer a 'Continue without account' escape hatch", () => {
    expect(source).not.toMatch(/continue without account/i);
  });

  it("does not listen for the legacy open-auth window event", () => {
    expect(source).not.toContain("open-auth");
  });
});

describe("No Paddle references remain", () => {
  const { readdirSync, readFileSync: readFile } = require("fs");
  const { join: joinPath } = require("path");

  function getSourceFiles(dir: string): string[] {
    const files: string[] = [];
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const full = joinPath(dir, entry.name);
      if (entry.isDirectory() && entry.name !== "node_modules" && entry.name !== ".git") {
        files.push(...getSourceFiles(full));
      } else if (/\.(ts|tsx)$/.test(entry.name) && !entry.name.includes(".test.")) {
        files.push(full);
      }
    }
    return files;
  }

  it("no source files import from lib/paddle", () => {
    const srcFiles = getSourceFiles(joinPath(__dirname));
    for (const file of srcFiles) {
      const content = readFile(file, "utf-8");
      expect(content, `Found paddle import in ${file}`).not.toMatch(/from\s+["'].*lib\/paddle["']/);
    }
  });
});
