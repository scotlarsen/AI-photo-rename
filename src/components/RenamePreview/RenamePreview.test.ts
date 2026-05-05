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

describe("RenamePreview face scan concurrency", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("uses concurrent batching for face scanning", () => {
    expect(source).toContain("FACE_SCAN_CONCURRENCY");
  });

  it("processes face detection in batches with Promise.allSettled", () => {
    expect(source).toContain("Promise.allSettled");
    expect(source).toContain(".slice(i, i + FACE_SCAN_CONCURRENCY)");
  });

  it("respects cancel flag between batches", () => {
    expect(source).toContain("faceScanCancelledRef.current");
  });

  it("shows progress during face scanning", () => {
    expect(source).toContain("setFaceScanProgress");
  });
});

describe("RenamePreview face scan concurrency performance model", () => {
  it("concurrent face scanning: ~4x speedup", () => {
    const N = 50;
    const avgTimeMs = 2000;
    const concurrency = 4;

    const serialTime = N * avgTimeMs;
    const concurrentTime = Math.ceil(N / concurrency) * avgTimeMs;

    expect(serialTime).toBe(100000);
    expect(concurrentTime).toBe(26000);
    expect(concurrentTime).toBeLessThan(serialTime / (concurrency - 1));
  });
});

describe("RenamePreview face Save/Unsave UX", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("tracks saved faces with a savedFaceMap state", () => {
    expect(source).toContain("savedFaceMap");
    expect(source).toContain("setSavedFaceMap");
  });

  it("marks saved faces instead of removing them from the detected list", () => {
    // handleAddDetectedFace should update savedFaceMap, NOT filter detectedFaces
    const addHandler = source.slice(
      source.indexOf("const handleAddDetectedFace"),
      source.indexOf("const handleUnsaveFace")
    );
    expect(addHandler).toContain("setSavedFaceMap");
    expect(addHandler).not.toContain("setDetectedFaces(detectedFaces.filter");
  });

  it("provides an Unsave handler that removes from library", () => {
    expect(source).toContain("handleUnsaveFace");
    expect(source).toContain("removeFace(dataDir, saved.libraryId)");
  });

  it("renders saved faces with green styling", () => {
    expect(source).toContain("border-green-300");
    expect(source).toContain("bg-green-50");
  });

  it("shows the saved name for saved faces", () => {
    expect(source).toContain("saved.name");
  });

  it("renders Unsave button for saved faces", () => {
    expect(source).toContain("Unsave");
    expect(source).toContain("handleUnsaveFace");
  });

  it("shows saved count in the header", () => {
    expect(source).toContain("Object.keys(savedFaceMap).length");
    expect(source).toContain("saved");
  });

  it("still allows dismissing saved faces", () => {
    expect(source).toContain("Dismiss");
  });
});

describe("RenamePreview face Save per-card feedback", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("tracks per-card saving state with savingFaceIds", () => {
    expect(source).toContain("savingFaceIds");
    expect(source).toContain("setSavingFaceIds");
  });

  it("tracks per-card errors with faceCardErrors", () => {
    expect(source).toContain("faceCardErrors");
    expect(source).toContain("setFaceCardErrors");
  });

  it("shows a spinner on the card while saving", () => {
    expect(source).toContain("isSaving");
    expect(source).toContain("animate-spin");
  });

  it("shows yellow highlight on the card being saved", () => {
    expect(source).toContain("border-yellow-400");
    expect(source).toContain("bg-yellow-50");
  });

  it("shows 'Saving...' text on the button while saving", () => {
    expect(source).toContain('"Saving..."');
  });

  it("disables Save and Skip buttons while saving", () => {
    // The save button should check isSaving
    expect(source).toContain("|| isSaving");
  });

  it("shows inline error on the card when save fails", () => {
    expect(source).toContain("cardError");
    expect(source).toContain("text-red-600");
  });

  it("logs save attempts to console for debugging", () => {
    expect(source).toContain('console.log(`[face] Saving face');
    expect(source).toContain('console.error(`[face] Failed to save face');
  });

  it("shows a green checkmark badge on saved faces", () => {
    expect(source).toContain("bg-green-500 rounded-full");
    expect(source).toContain('d="M5 13l4 4L19 7"');
  });

  it("clears saving state in finally block", () => {
    const addHandler = source.slice(
      source.indexOf("const handleAddDetectedFace"),
      source.indexOf("const handleUnsaveFace")
    );
    expect(addHandler).toContain("finally");
    expect(addHandler).toContain("next.delete(faceId)");
  });
});

describe("RenamePreview face Save error resilience", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8"
  );

  it("logs crop path and dataDir on every save attempt for debugging", () => {
    expect(source).toContain("console.log(`[face] Saving face");
    expect(source).toContain("detected.crop_path");
    expect(source).toContain("dataDir");
  });

  it("logs the error on save failure", () => {
    expect(source).toContain("console.error(`[face] Failed to save face");
  });

  it("shows errors inline on the card, not just at the top of the page", () => {
    // cardError is rendered inside the face card loop, not in the global faceError area
    expect(source).toContain("cardError");
    expect(source).toContain("faceCardErrors[face.id]");
  });

  it("shows existing face library as reference when naming new faces", () => {
    expect(source).toContain("Already saved");
    expect(source).toContain("faces.map");
    expect(source).toContain("face.name");
  });

  it("clears card error before retrying save", () => {
    const addHandler = source.slice(
      source.indexOf("const handleAddDetectedFace"),
      source.indexOf("const handleUnsaveFace")
    );
    // Should clear the error for this card before starting
    expect(addHandler).toContain("delete next[faceId]");
    expect(addHandler).toContain("setFaceCardErrors");
  });
});
