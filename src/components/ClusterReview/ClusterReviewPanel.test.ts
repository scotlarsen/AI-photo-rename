import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { buildSnapshots } from "./buildSnapshots";
import type { FaceDetectionDTO } from "../../lib/tauri-commands";

const source = readFileSync(
  resolve(__dirname, "./ClusterReviewPanel.tsx"),
  "utf-8",
);

describe("ClusterReviewPanel wiring", () => {
  it("imports the Tauri command wrappers it actually uses", () => {
    for (const name of [
      "scanPhotoForFaces",
      "clusterDetections",
      "labelCluster",
      "moveFaceToCluster",
      "removeDetection",
    ]) {
      expect(source).toContain(name);
    }
  });

  it("renders thumbnails from embedded data_url (not asset protocol, which is flaky in dev)", () => {
    expect(source).toContain("detection.data_url");
    // Must render <img> when data_url is present, fallback otherwise
    expect(source).toMatch(/detection\.data_url \?/);
  });

  it("supports HTML5 drag-and-drop between cluster cards", () => {
    expect(source).toContain("draggable");
    expect(source).toContain("onDragStart");
    expect(source).toContain("onDrop");
    expect(source).toContain("DRAG_MIME");
  });

  it("drag payload includes category so drop target can guard cross-category moves", () => {
    expect(source).toContain("application/x-scenestamp-category");
  });

  it("face thumbnails have an always-visible remove (\u00d7) button", () => {
    // Button is positioned absolutely and calls onRemove, not hidden behind hover
    expect(source).toMatch(/aria-label="Remove face"/);
    expect(source).toContain("onRemove()");
  });

  it("cluster label propagates to the Move-to dropdown of other clusters", () => {
    // The option renders c.label first, falling back to a short cluster id
    expect(source).toMatch(/c\.label \?\?\s*`Cluster/);
  });

  it("scan button exposes a time estimate range when history exists", () => {
    expect(source).toContain("scanButtonLabel");
    expect(source).toContain("formatEstimateRange");
  });

  it("progress bar shows a live ETA during the scan", () => {
    expect(source).toContain("etaMs");
    expect(source).toContain("remaining");
  });

  it("saves the updated per-photo average after the scan completes", () => {
    expect(source).toContain("saveAverage(");
    expect(source).toContain("blendAverage(");
  });

  it("computes face ring position from bbox using the crop algorithm from face_recognition.rs", () => {
    expect(source).toContain("computeFaceRectInCrop");
    // The geometry must match the Rust crop: square, 20% padding, centered
    expect(source).toContain("faceSize * 0.2");
    expect(source).toContain("faceSize + padding * 2");
  });

  it("has a Remove group button on each cluster card", () => {
    expect(source).toContain("onRemoveCluster");
    expect(source).toContain("Remove group");
  });

  it("routes errors through setError / setOpError state", () => {
    expect(source).toContain("setError(");
    expect(source).toContain("setOpError(");
  });

  it("guards against missing geminiEndpoint before scanning", () => {
    expect(source).toContain("AI endpoint not configured");
  });

  it("passes the cluster's category when labeling so the backend category can update", () => {
    expect(source).toMatch(/labelCluster\([^)]*cluster\.category[^)]*\)/);
  });
});

describe("buildSnapshots", () => {
  const det = (id: string, category = "female"): FaceDetectionDTO => ({
    id,
    photo_hash: `h-${id}`,
    photo_path: `/p/${id}.jpg`,
    bbox: [0, 0, 0.1, 0.1],
    crop_path: `/c/${id}.jpg`,
    category,
    detected_at: "2026-04-13",
  });

  it("groups detections by cluster and stamps cluster_id onto each", () => {
    const all = [det("a1"), det("a2"), det("b1", "male")];
    const snapshots = buildSnapshots(
      [
        {
          cluster_id: "C1",
          category: "female",
          detection_ids: ["a1", "a2"],
        },
        { cluster_id: "C2", category: "male", detection_ids: ["b1"] },
      ],
      all,
    );

    expect(snapshots).toHaveLength(2);
    const c1 = snapshots.find((c) => c.cluster_id === "C1")!;
    expect(c1.detections).toHaveLength(2);
    expect(c1.detections.every((d) => d.cluster_id === "C1")).toBe(true);

    const c2 = snapshots.find((c) => c.cluster_id === "C2")!;
    expect(c2.detections).toHaveLength(1);
    expect(c2.detections[0].cluster_id).toBe("C2");
  });

  it("silently skips unknown detection_ids (backend-frontend sync lag)", () => {
    const snapshots = buildSnapshots(
      [{ cluster_id: "C1", category: "female", detection_ids: ["known", "unknown"] }],
      [det("known")],
    );
    expect(snapshots[0].detections).toHaveLength(1);
    expect(snapshots[0].detections[0].id).toBe("known");
  });

  it("preserves null label on newly created clusters", () => {
    const snapshots = buildSnapshots(
      [{ cluster_id: "C1", category: "female", detection_ids: ["a"] }],
      [det("a")],
    );
    expect(snapshots[0].label).toBeNull();
  });
});
