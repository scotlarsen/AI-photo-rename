import { describe, it, expect, beforeEach } from "vitest";
import { useClusterStore } from "./clusterStore";
import type { FaceDetectionDTO } from "../lib/tauri-commands";

function mkDet(id: string, clusterId: string | null = null, category = "female"): FaceDetectionDTO {
  return {
    id,
    photo_hash: `h-${id}`,
    photo_path: `/photos/${id}.jpg`,
    bbox: [0, 0, 0.1, 0.1],
    crop_path: `/crops/${id}.jpg`,
    category,
    cluster_id: clusterId,
    detected_at: "2026-04-13T00:00:00Z",
  };
}

beforeEach(() => {
  useClusterStore.getState().reset();
});

describe("clusterStore", () => {
  it("starts idle with empty state", () => {
    const s = useClusterStore.getState();
    expect(s.stage).toBe("idle");
    expect(s.clusters).toEqual([]);
    expect(s.allDetections).toEqual([]);
    expect(s.orphans).toEqual([]);
    expect(s.error).toBeNull();
  });

  it("updateClusterCategory cascades to every detection in the cluster", () => {
    const s = useClusterStore.getState();
    s.setClusters([
      {
        cluster_id: "c1",
        category: "female",
        label: null,
        detections: [mkDet("a", "c1", "female"), mkDet("b", "c1", "female")],
      },
      {
        cluster_id: "c2",
        category: "male",
        label: null,
        detections: [mkDet("c", "c2", "male")],
      },
    ]);

    s.updateClusterCategory("c1", "male");

    const after = useClusterStore.getState().clusters;
    const c1 = after.find((c) => c.cluster_id === "c1")!;
    expect(c1.category).toBe("male");
    expect(c1.detections.every((d) => d.category === "male")).toBe(true);

    // Unrelated cluster untouched
    const c2 = after.find((c) => c.cluster_id === "c2")!;
    expect(c2.category).toBe("male");
    expect(c2.detections[0].category).toBe("male");
  });

  it("updateClusterLabel only touches the targeted cluster", () => {
    const s = useClusterStore.getState();
    s.setClusters([
      { cluster_id: "c1", category: "female", label: null, detections: [mkDet("a")] },
      { cluster_id: "c2", category: "male", label: null, detections: [mkDet("b")] },
    ]);
    s.updateClusterLabel("c1", "Alice");

    const after = useClusterStore.getState().clusters;
    expect(after.find((c) => c.cluster_id === "c1")?.label).toBe("Alice");
    expect(after.find((c) => c.cluster_id === "c2")?.label).toBeNull();
  });

  it("removeDetectionFromClusters drops the face and collapses empty clusters", () => {
    const s = useClusterStore.getState();
    s.setClusters([
      {
        cluster_id: "c1",
        category: "female",
        label: "Alice",
        detections: [mkDet("a1", "c1"), mkDet("a2", "c1")],
      },
      {
        cluster_id: "c2",
        category: "male",
        label: null,
        detections: [mkDet("b1", "c2")],
      },
    ]);

    s.removeDetectionFromClusters("a1");
    let after = useClusterStore.getState().clusters;
    expect(after).toHaveLength(2); // c1 still has a2
    expect(after.find((c) => c.cluster_id === "c1")?.detections).toHaveLength(1);

    // Removing the only member of c2 must delete the whole cluster card
    s.removeDetectionFromClusters("b1");
    after = useClusterStore.getState().clusters;
    expect(after).toHaveLength(1);
    expect(after[0].cluster_id).toBe("c1");
  });

  it("moveDetectionBetweenClusters transfers face and keeps counts consistent", () => {
    const s = useClusterStore.getState();
    s.setClusters([
      {
        cluster_id: "c1",
        category: "female",
        label: null,
        detections: [mkDet("a1", "c1"), mkDet("a2", "c1"), mkDet("a3", "c1")],
      },
      {
        cluster_id: "c2",
        category: "female",
        label: null,
        detections: [mkDet("b1", "c2")],
      },
    ]);

    s.moveDetectionBetweenClusters("a1", "c2");
    const after = useClusterStore.getState().clusters;

    const c1 = after.find((c) => c.cluster_id === "c1")!;
    const c2 = after.find((c) => c.cluster_id === "c2")!;
    expect(c1.detections.map((d) => d.id)).toEqual(["a2", "a3"]);
    expect(c2.detections.map((d) => d.id).sort()).toEqual(["a1", "b1"]);
    // Moved face's cluster_id is updated in the snapshot
    expect(c2.detections.find((d) => d.id === "a1")?.cluster_id).toBe("c2");
  });

  it("moveDetectionBetweenClusters with null target drops the face and collapses empty source", () => {
    const s = useClusterStore.getState();
    s.setClusters([
      {
        cluster_id: "solo",
        category: "female",
        label: null,
        detections: [mkDet("only", "solo")],
      },
    ]);

    s.moveDetectionBetweenClusters("only", null);
    expect(useClusterStore.getState().clusters).toHaveLength(0);
  });

  it("reset returns the store to its initial state", () => {
    const s = useClusterStore.getState();
    s.setStage("reviewing");
    s.setError("boom");
    s.setClusters([
      { cluster_id: "c", category: "female", label: null, detections: [mkDet("a")] },
    ]);
    s.setAllDetections([mkDet("a")]);

    s.reset();
    const after = useClusterStore.getState();
    expect(after.stage).toBe("idle");
    expect(after.error).toBeNull();
    expect(after.clusters).toEqual([]);
    expect(after.allDetections).toEqual([]);
  });
});
