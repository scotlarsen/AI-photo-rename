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
 *
 * Note: Face-management tests that used to live in this file were removed
 * when the cluster-based face workflow was introduced — face Save/Unsave
 * UX now lives in FaceLibraryPanel and ClusterReviewPanel and is covered
 * by their own test files.
 */
describe("RenamePreview layout structure", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("outer container uses flex column layout with overflow-hidden", () => {
    expect(source).toContain('className="flex-1 flex flex-col overflow-hidden"');
  });

  it("scrollable content area uses flex-1 + overflow-y-auto", () => {
    // The current layout adds min-h-0 between the two so the flex child
    // shrinks past its content height — accept any classes between.
    expect(source).toMatch(/className="flex-1[^"]*overflow-y-auto/);
  });

  it("action button bar uses shrink-0 to stay fixed at bottom", () => {
    expect(source).toContain('className="shrink-0');
  });

  it("contains a Rename button", () => {
    expect(source).toMatch(/Rename \$\{targetPhotos\.length\} Photos/);
  });

  it("contains a Back to Photos button in action bar", () => {
    const shrinkSection = source.slice(source.lastIndexOf('shrink-0'));
    expect(shrinkSection).toContain("Back to Photos");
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
