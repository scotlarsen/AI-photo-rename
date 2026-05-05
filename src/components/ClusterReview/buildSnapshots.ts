import type { FaceDetectionDTO } from "../../lib/tauri-commands";
import type { ClusterSnapshot } from "../../stores/clusterStore";

/// Convert the backend's `new_clusters` response + full detection list into
/// the frontend's ClusterSnapshot shape (cluster-oriented, easier to render).
/// Stamps `cluster_id` onto each detection so later move/remove operations
/// know their current home. Unknown detection_ids are silently skipped to
/// tolerate any state drift between scan and cluster calls.
export function buildSnapshots(
  newClusters: { cluster_id: string; category: string; detection_ids: string[] }[],
  allDetections: FaceDetectionDTO[],
): ClusterSnapshot[] {
  const byId = new Map(allDetections.map((d) => [d.id, d]));
  return newClusters.map((nc) => ({
    cluster_id: nc.cluster_id,
    category: nc.category,
    label: null,
    detections: nc.detection_ids
      .map((id) => byId.get(id))
      .filter((d): d is FaceDetectionDTO => d != null)
      .map((d) => ({ ...d, cluster_id: nc.cluster_id })),
  }));
}
