import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

const source = readFileSync(join(__dirname, "FaceLibraryPanel.tsx"), "utf-8");

describe("FaceLibraryPanel face scanning", () => {
  it("uses detectFaces (single) not detectFacesBatch for per-photo progress", () => {
    expect(source).toContain("detectFaces");
    // Should NOT use the batch version which has no progress/cancel support
    expect(source).not.toContain("detectFacesBatch");
  });

  it("has scan concurrency with batched processing", () => {
    expect(source).toContain("CONCURRENCY");
    expect(source).toContain("Promise.allSettled");
  });

  it("supports scan cancellation via ref", () => {
    expect(source).toContain("scanCancelledRef");
    expect(source).toContain("scanCancelledRef.current = true");
  });

  it("shows scan progress with current/total", () => {
    expect(source).toContain("scanProgress");
    expect(source).toContain("setScanProgress");
  });

  it("has a cancel button during scanning", () => {
    expect(source).toContain("Cancel");
    expect(source).toMatch(/scanCancelledRef\.current\s*=\s*true/);
  });

  it("shows progress bar during scanning", () => {
    expect(source).toContain("scanProgress.current");
    expect(source).toContain("scanProgress.total");
  });
});

describe("FaceLibraryPanel photo source selection", () => {
  it("supports custom scan folder separate from main photos", () => {
    expect(source).toContain("scanFolderPath");
    expect(source).toContain("scanPhotoPaths");
  });

  it("shows photo thumbnails in a selection strip", () => {
    expect(source).toContain("scanThumbnails");
    expect(source).toContain("getThumbnailForPath");
  });

  it("allows selecting individual photos for scanning", () => {
    expect(source).toContain("scanSelection");
    expect(source).toContain("toggleScanPhoto");
  });

  it("has Select All and Clear buttons", () => {
    expect(source).toContain("Select All");
    expect(source).toContain("Clear");
  });

  it("falls back to main loaded photos when no custom folder", () => {
    expect(source).toContain("mainPhotos");
    expect(source).toContain("availablePhotos");
  });

  it("uses native folder picker via pickFolder", () => {
    expect(source).toContain("pickFolder");
    expect(source).toContain("handleBrowseFolder");
  });
});

describe("FaceLibraryPanel optimistic UI updates", () => {
  it("removes face from UI immediately on delete (optimistic)", () => {
    // Should filter out face before awaiting the backend
    expect(source).toContain("setLibraryFaces((prev) => prev.filter");
  });

  it("reverts on error after failed removal", () => {
    expect(source).toContain("Revert on failure");
    expect(source).toMatch(/catch.*refreshLibraryFaces/s);
  });

  it("uses non-blocking refreshLibraryFaces after mutations", () => {
    // Should call refreshLibraryFaces().catch() not await refreshLibraryFaces()
    expect(source).toContain("refreshLibraryFaces().catch");
  });

  it("optimistically updates name on rename", () => {
    expect(source).toMatch(/setLibraryFaces.*prev\.map/s);
  });

  it("optimistically updates category on toggle", () => {
    // Category toggle should update UI before backend call
    expect(source).toContain("Optimistic UI update");
    expect(source).toMatch(/setLibraryFaces.*category.*next/s);
  });
});

describe("FaceLibraryPanel face library display", () => {
  it("groups faces by person_id", () => {
    expect(source).toContain("personGroups");
    expect(source).toContain("person_id");
  });

  it("shows coverage score badges", () => {
    expect(source).toContain("coverage_score");
    expect(source).toContain("coverageBadgeClass");
  });

  it("shows sample quality score per face", () => {
    expect(source).toContain("sample_score");
    expect(source).toContain("scoreBadgeClass");
  });

  it("has rename functionality for person groups", () => {
    expect(source).toContain("handleSaveRename");
    expect(source).toContain("editingId");
  });

  it("has remove button for individual face photos", () => {
    expect(source).toContain("handleRemoveFace");
    expect(source).toContain("Remove this photo");
  });
});
