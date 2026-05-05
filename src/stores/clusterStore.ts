import { create } from "zustand";
import type { FaceDetectionDTO } from "../lib/tauri-commands";

/// UI-side snapshot of a cluster. The `member_count` and `label` are
/// authoritative in the DB — we refresh from backend after any mutation —
/// but keep a copy locally for optimistic rendering.
export interface ClusterSnapshot {
  cluster_id: string;
  category: string;
  label: string | null;
  detections: FaceDetectionDTO[];
}

export type ScanStage = "idle" | "scanning" | "clustering" | "reviewing" | "error";

interface ClusterState {
  // Scan/cluster lifecycle
  stage: ScanStage;
  scanProgress: { current: number; total: number } | null;
  error: string | null;

  // All detections collected during the current scan session (pre-clustering)
  allDetections: FaceDetectionDTO[];

  // Cluster snapshots for review
  clusters: ClusterSnapshot[];

  // Orphan detections (no embedding, can't be clustered)
  orphans: string[];

  // Actions
  setStage: (stage: ScanStage) => void;
  setScanProgress: (p: { current: number; total: number } | null) => void;
  setError: (e: string | null) => void;
  setAllDetections: (ds: FaceDetectionDTO[]) => void;
  setClusters: (cs: ClusterSnapshot[]) => void;
  setOrphans: (o: string[]) => void;
  updateClusterLabel: (clusterId: string, label: string) => void;
  updateClusterCategory: (clusterId: string, category: string) => void;
  removeDetectionFromClusters: (detectionId: string) => void;
  moveDetectionBetweenClusters: (
    detectionId: string,
    targetClusterId: string | null,
  ) => void;
  splitDetectionToNewCluster: (
    detectionId: string,
    newClusterId: string,
  ) => void;
  reset: () => void;
}

export const useClusterStore = create<ClusterState>((set) => ({
  stage: "idle",
  scanProgress: null,
  error: null,
  allDetections: [],
  clusters: [],
  orphans: [],

  setStage: (stage) => set({ stage }),
  setScanProgress: (scanProgress) => set({ scanProgress }),
  setError: (error) => set({ error }),
  setAllDetections: (allDetections) => set({ allDetections }),
  setClusters: (clusters) => set({ clusters }),
  setOrphans: (orphans) => set({ orphans }),

  updateClusterLabel: (clusterId, label) =>
    set((s) => ({
      clusters: s.clusters.map((c) =>
        c.cluster_id === clusterId ? { ...c, label } : c,
      ),
    })),

  updateClusterCategory: (clusterId, category) =>
    set((s) => ({
      // Update BOTH the cluster's category AND every member detection's
      // category so the move-target filter (same-category only) stays right.
      clusters: s.clusters.map((c) =>
        c.cluster_id === clusterId
          ? {
              ...c,
              category,
              detections: c.detections.map((d) => ({ ...d, category })),
            }
          : c,
      ),
    })),

  removeDetectionFromClusters: (detectionId) =>
    set((s) => ({
      clusters: s.clusters
        .map((c) => ({
          ...c,
          detections: c.detections.filter((d) => d.id !== detectionId),
        }))
        // Empty clusters disappear — mirrors backend behavior
        .filter((c) => c.detections.length > 0),
    })),

  moveDetectionBetweenClusters: (detectionId, targetClusterId) =>
    set((s) => {
      let moved: FaceDetectionDTO | null = null;

      // Find and remove from source
      const intermediate = s.clusters.map((c) => {
        const idx = c.detections.findIndex((d) => d.id === detectionId);
        if (idx >= 0) {
          moved = { ...c.detections[idx], cluster_id: targetClusterId };
          return {
            ...c,
            detections: c.detections.filter((d) => d.id !== detectionId),
          };
        }
        return c;
      });

      if (!moved || !targetClusterId) {
        // Orphaned move — drop empty clusters and we're done
        return { clusters: intermediate.filter((c) => c.detections.length > 0) };
      }

      // Insert into target
      const withTarget = intermediate.map((c) =>
        c.cluster_id === targetClusterId
          ? { ...c, detections: [...c.detections, moved!] }
          : c,
      );

      return { clusters: withTarget.filter((c) => c.detections.length > 0) };
    }),

  splitDetectionToNewCluster: (detectionId, newClusterId) =>
    set((s) => {
      let moved: FaceDetectionDTO | null = null;
      // Remove from source cluster
      const intermediate = s.clusters
        .map((c) => {
          const idx = c.detections.findIndex((d) => d.id === detectionId);
          if (idx >= 0) {
            moved = { ...c.detections[idx], cluster_id: newClusterId };
            return {
              ...c,
              detections: c.detections.filter((d) => d.id !== detectionId),
            };
          }
          return c;
        })
        .filter((c) => c.detections.length > 0);

      if (!moved) {
        return { clusters: intermediate };
      }

      // Append a fresh single-detection cluster. The non-null assertion
      // is safe — we just guarded against `moved` being null above. TS
      // can't narrow across the .map closure, so we tell it explicitly.
      const movedNonNull = moved as FaceDetectionDTO;
      const newCluster: ClusterSnapshot = {
        cluster_id: newClusterId,
        category: movedNonNull.category,
        label: null,
        detections: [movedNonNull],
      };
      return { clusters: [...intermediate, newCluster] };
    }),

  reset: () =>
    set({
      stage: "idle",
      scanProgress: null,
      error: null,
      allDetections: [],
      clusters: [],
      orphans: [],
    }),
}));
