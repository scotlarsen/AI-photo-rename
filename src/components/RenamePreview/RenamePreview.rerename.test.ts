import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural tests for the "keep Rename button visible after success"
 * feature. The Results view used to switch away from Preview after a
 * successful rename; now Preview stays visible with an inline banner and
 * the same Rename button (disabled until inputs change).
 *
 * These tests assert the wiring stays in place — they're cheap and
 * resilient to most cosmetic edits. Component-render tests for this
 * feature are intentionally skipped: RenamePreview imports Tauri command
 * helpers and Supabase that would require heavy mocking, and the existing
 * file-level test pattern in this directory is structural.
 */
describe("RenamePreview re-rename behavior", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8",
  );

  it("does not show a separate Results view after rename completes", () => {
    // The old "if (completedPlan) { return <Results /> }" branch is gone.
    // Both halves of the signal must be absent: the early-return branch
    // and the "Rename More" button it contained.
    expect(source).not.toMatch(/if\s*\(\s*completedPlan\s*\)\s*\{[\s\S]*return\s*\(/);
    expect(source).not.toContain("Rename More");
  });

  it("shows an inline success banner after rename completes", () => {
    expect(source).toContain("recentRenameBanner");
    expect(source).toMatch(/Successfully \{recentRenameBanner\.isCopy/);
  });

  it("tracks last-renamed names per file path", () => {
    expect(source).toContain("lastRenamedNames");
    expect(source).toContain("setLastRenamedNames");
  });

  it("disables the rename button when no inputs have changed since last rename", () => {
    expect(source).toContain("hasPendingChanges");
    // The button's disabled prop must include !hasPendingChanges
    expect(source).toMatch(/disabled=\{[^}]*!hasPendingChanges/);
  });

  it("labels the button 'Re-rename' / 'Re-copy' after a completed plan", () => {
    expect(source).toMatch(/Re-rename \$\{targetPhotos\.length\} Photos/);
    expect(source).toMatch(/Re-copy \$\{targetPhotos\.length\} Photos/);
  });

  it("shows a '✓ Renamed' / '✓ Copied' label when disabled-after-success", () => {
    expect(source).toContain("✓ Renamed");
    expect(source).toContain("✓ Copied");
  });

  it("updates the photo store to reflect on-disk renames so subsequent renames work", () => {
    // Without this update, the in-memory file_path points at a file that
    // no longer exists, and re-rename targets the wrong path.
    expect(source).toMatch(/updatePhoto\(entry\.original_path,\s*\{[\s\S]*file_path:\s*entry\.new_path/);
  });

  it("rebuilds the selectedPhotos set with new paths after a successful rename", () => {
    // Selection keys are file_path strings — they have to migrate to the
    // new paths or selection silently empties.
    expect(source).toContain("selectedPhotos");
    expect(source).toMatch(/newSelection\.add\(oldToNew\.get\(path\)/);
  });

  it("reverses the photo-store update on Undo so the preview re-points at original files", () => {
    expect(source).toMatch(/updatePhoto\(entry\.new_path,\s*\{[\s\S]*file_path:\s*entry\.original_path/);
  });

  it("clears banner and last-renamed snapshot on Back-to-grid", () => {
    expect(source).toMatch(/setRecentRenameBanner\(null\)[\s\S]*setLastRenamedNames\(\{\}\)/);
  });
});
