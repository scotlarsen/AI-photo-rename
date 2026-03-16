import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural tests for RenamePreview layout.
 *
 * The rename button was previously invisible because the action bar scrolled
 * off-screen with the content. The fix uses a flex column layout:
 *   - Outer: flex-1 flex flex-col overflow-hidden
 *   - Scrollable content: flex-1 overflow-y-auto
 *   - Action bar (with rename button): shrink-0 (fixed at bottom)
 *
 * These tests verify the layout constraints remain in place.
 */
describe("RenamePreview layout structure", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("outer container uses flex column layout with overflow-hidden", () => {
    // The editing view's return must have a flex column container
    expect(source).toContain('className="flex-1 flex flex-col overflow-hidden"');
  });

  it("scrollable content area uses flex-1 overflow-y-auto", () => {
    expect(source).toContain('className="flex-1 overflow-y-auto');
  });

  it("action button bar uses shrink-0 to stay fixed at bottom", () => {
    expect(source).toContain('className="shrink-0');
  });

  it("contains a Rename button", () => {
    expect(source).toMatch(/Rename \$\{targetPhotos\.length\} Photos/);
  });

  it("contains a Back to Photos button in action bar", () => {
    // The action bar (shrink-0 section) should contain a Back button
    const shrinkSection = source.slice(source.lastIndexOf('shrink-0'));
    expect(shrinkSection).toContain("Back to Photos");
  });
});

describe("RenamePreview face library thumbnails", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("renders face library thumbnail images", () => {
    expect(source).toContain("face.data_url");
    expect(source).toContain("rounded-full");
  });

  it("displays face names under thumbnails", () => {
    expect(source).toContain("face.name");
  });

  it("shows face library section only when faces exist", () => {
    expect(source).toContain("faces.length > 0");
  });
});

describe("RenamePreview auto-rotate description", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("describes AI detection, not just EXIF", () => {
    expect(source).toContain("AI detection");
    expect(source).not.toContain("lossless for JPEGs");
  });
});
