import { useState, useEffect, useMemo } from "react";
import { appDataDir } from "@tauri-apps/api/path";
import { usePhotoStore } from "../../stores/photoStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { useClusterStore, type ClusterSnapshot } from "../../stores/clusterStore";
import {
  scanPhotoForFaces,
  clusterDetections,
  labelCluster,
  updateClusterCategory,
  moveFaceToCluster,
  removeCluster,
  removeDetection,
  splitCluster,
  checkInsightfaceHealth,
  type FaceDetectionDTO,
  type ScanEndpoints,
} from "../../lib/tauri-commands";
import { buildSnapshots } from "./buildSnapshots";
import {
  blendAverage,
  estimateRemainingMs,
  formatDuration,
  formatEstimateRange,
  getSavedAverage,
  saveAverage,
} from "./scanTiming";
import { runWithTimeout, TimeoutError } from "../../lib/runWithTimeout";

const INSIGHTFACE_ENDPOINT = "http://localhost:18081";
const SCAN_CONCURRENCY = 8;
/// Faces smaller than this fraction of the image dimension are dropped.
/// 0.08 = face must span at least 8% of the image in its larger axis.
/// This filters out tiny background faces in group/landscape shots.
const MIN_FACE_FRACTION = 0.08;
/// Hard cap on per-photo scan time. Even with the Rust retry budget cut to
/// ~3min worst-case, a photo that exhausts every fallback (primary → 2nd-pass
/// → 4× tiled → InsightFace) can run longer. Anything past this is treated
/// as a stuck photo and skipped so the batch can complete.
const PER_PHOTO_TIMEOUT_MS = 180_000;

export function ClusterReviewPanel() {
  const { photos, selectedPhotos, pendingOrganizeThenRename, setPendingOrganizeThenRename, setCurrentView } = usePhotoStore();
  const { geminiEndpoint } = useSettingsStore();

  const {
    stage,
    scanProgress,
    error,
    allDetections,
    clusters,
    orphans,
    setStage,
    setScanProgress,
    setError,
    setAllDetections,
    setClusters,
    setOrphans,
    updateClusterLabel,
    updateClusterCategory: updateClusterCategoryInStore,
    removeDetectionFromClusters,
    moveDetectionBetweenClusters,
    splitDetectionToNewCluster,
  } = useClusterStore();

  const [dataDir, setDataDir] = useState("");
  const [labelDrafts, setLabelDrafts] = useState<Record<string, string>>({});
  const [labelSaving, setLabelSaving] = useState<Set<string>>(new Set());
  const [opError, setOpError] = useState<string | null>(null);
  const [forceRescan, setForceRescan] = useState(false);
  const [showRemoveUnlabeledConfirm, setShowRemoveUnlabeledConfirm] = useState(false);
  const [sortMode, setSortMode] = useState<"default" | "name-asc" | "name-desc">(
    "default",
  );

  // Scan-time estimation state
  const [savedAvgMs, setSavedAvgMs] = useState<number | null>(null);
  const [etaMs, setEtaMs] = useState<number | null>(null);

  useEffect(() => {
    void appDataDir().then(setDataDir);
    setSavedAvgMs(getSavedAverage());
  }, []);

  const handleContinueToRenamePreview = () => {
    setPendingOrganizeThenRename(false);
    setCurrentView("preview");
  };

  // Which photos are we going to scan?
  const targetPhotos = useMemo(
    () =>
      selectedPhotos.size > 0
        ? photos.filter((p) => selectedPhotos.has(p.file_path))
        : photos,
    [photos, selectedPhotos],
  );

  const handleScan = async (forceArg?: boolean) => {
    if (!geminiEndpoint) {
      setError("AI endpoint not configured. Enable AI in Settings.");
      return;
    }
    if (!dataDir) {
      setError("App data directory not yet loaded. Try again in a moment.");
      return;
    }
    if (targetPhotos.length === 0) {
      setError("No photos selected.");
      return;
    }

    setError(null);
    setOpError(null);

    // Fail fast if the InsightFace sidecar isn't running. Without it, every
    // embedding silently becomes null and the entire batch ends up as orphans
    // — looks identical to "no faces found" to the user, masking the real
    // problem. A 2-second probe up-front avoids the silent failure mode.
    try {
      await checkInsightfaceHealth(INSIGHTFACE_ENDPOINT);
    } catch (e) {
      setError(
        `Face recognition service is not running.\n\n${e}\n\n` +
          `On this machine, start it with: python tools/insightface_server.py`,
      );
      setStage("error");
      return;
    }

    setStage("scanning");
    setScanProgress({ current: 0, total: targetPhotos.length });
    // Honor explicit force from the caller; otherwise fall back to whatever
    // forceRescan state was previously set to (legacy path).
    const useForce = forceArg ?? forceRescan;
    setForceRescan(false);
    setAllDetections([]);
    setClusters([]);
    setOrphans([]);

    const endpoints: ScanEndpoints = {
      gemini_api_endpoint: geminiEndpoint,
      insightface_endpoint: INSIGHTFACE_ENDPOINT,
      min_face_fraction: MIN_FACE_FRACTION,
    };

    const collected: FaceDetectionDTO[] = [];
    const total = targetPhotos.length;
    let completed = 0;
    let nextIdx = 0;
    let inFlight = 0;
    let freshOnly = 0; // # of photos that actually hit the APIs (not cached)

    const t0 = performance.now();
    setEtaMs(null);
    console.log(
      `[cluster-scan] starting ${total} photos at concurrency ${SCAN_CONCURRENCY}`,
    );

    // Worker-pool pattern: keep SCAN_CONCURRENCY scans in flight at all times;
    // update progress the moment ANY photo finishes, not per-batch.
    await new Promise<void>((resolve) => {
      const pump = () => {
        while (inFlight < SCAN_CONCURRENCY && nextIdx < total) {
          const p = targetPhotos[nextIdx++];
          const photoT0 = performance.now();
          inFlight++;
          runWithTimeout(
            scanPhotoForFaces(p.file_path, dataDir, endpoints, useForce),
            PER_PHOTO_TIMEOUT_MS,
            p.file_path,
          )
            .then((result) => {
              collected.push(...result.detections);
              if (!result.from_cache) freshOnly++;
              console.log(
                `[cluster-scan] ${p.file_path.split(/[/\\]/).pop()}: ` +
                  `${result.detections.length} face(s) in ${((performance.now() - photoT0) / 1000).toFixed(1)}s` +
                  (result.from_cache ? " (cached)" : ""),
              );
            })
            .catch((err) => {
              if (err instanceof TimeoutError) {
                console.warn(
                  `[cluster-scan] ${p.file_path.split(/[/\\]/).pop()} TIMED OUT after ${(err.timeoutMs / 1000).toFixed(0)}s — skipping. Path: ${err.tag}`,
                );
              } else {
                console.warn(
                  `[cluster-scan] ${p.file_path.split(/[/\\]/).pop()} failed:`,
                  err,
                );
              }
            })
            .finally(() => {
              inFlight--;
              completed++;
              setScanProgress({ current: completed, total });

              // Live ETA: use THIS run's running average of fresh (non-cached)
              // per-photo time. Falls back to saved historical average until
              // enough fresh samples come in.
              const elapsedFresh = performance.now() - t0;
              const liveAvg =
                freshOnly > 0 ? elapsedFresh / freshOnly : savedAvgMs;
              if (liveAvg) {
                const remaining = total - completed;
                setEtaMs(
                  estimateRemainingMs(liveAvg, remaining, SCAN_CONCURRENCY),
                );
              }

              if (completed === total) resolve();
              else pump();
            });
        }
      };
      pump();
    });

    const elapsedMs = performance.now() - t0;
    console.log(
      `[cluster-scan] all ${total} photos done in ${(elapsedMs / 1000).toFixed(1)}s. ` +
        `Collected ${collected.length} detections.`,
    );

    // Update stored average from THIS run's fresh samples (cached hits are
    // not representative of scan time).
    if (freshOnly > 0) {
      const freshAvg = elapsedMs / freshOnly;
      const blended = blendAverage(savedAvgMs, freshAvg);
      saveAverage(blended);
      setSavedAvgMs(blended);
    }
    setEtaMs(null);

    setAllDetections(collected);

    if (collected.length === 0) {
      setError("No faces detected in the scanned photos.");
      setStage("idle");
      setScanProgress(null);
      return;
    }

    // Auto-cluster after scan
    setStage("clustering");
    setScanProgress(null);
    try {
      const embeddedIds = collected
        .filter((d) => d.embedding != null)
        .map((d) => d.id);

      const review = await clusterDetections(embeddedIds, dataDir);
      // Prefer the full `clusters` snapshot (labeled + unlabeled) — this is
      // what keeps labeled clusters visible across rescans. Fall back to the
      // old new_clusters-only reconstruction if an older backend doesn't
      // populate `clusters` yet.
      const snapshots: ClusterSnapshot[] = review.clusters?.length
        ? review.clusters.map((c) => ({
            cluster_id: c.cluster_id,
            category: c.category,
            label: c.label,
            detections: c.detections,
          }))
        : buildSnapshots(review.new_clusters, collected);
      setClusters(snapshots);
      setOrphans(review.orphans);
      setStage("reviewing");
    } catch (e) {
      setError(`Clustering failed: ${e}`);
      setStage("error");
    }
  };

  // Auto-start scan when the user arrived via "Detect & organize faces first"
  // in the photo grid. We only fire once per pending flag — handleScan
  // transitions stage away from "idle" which breaks the condition.
  useEffect(() => {
    if (
      pendingOrganizeThenRename &&
      dataDir &&
      stage === "idle" &&
      targetPhotos.length > 0 &&
      geminiEndpoint
    ) {
      void handleScan();
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pendingOrganizeThenRename, dataDir, stage, targetPhotos.length, geminiEndpoint]);

  const handleSaveLabel = async (cluster: ClusterSnapshot) => {
    const name = (labelDrafts[cluster.cluster_id] ?? cluster.label ?? "").trim();
    if (!name) {
      setOpError("Label cannot be empty");
      return;
    }
    setLabelSaving((s) => new Set([...s, cluster.cluster_id]));
    setOpError(null);
    try {
      await labelCluster(cluster.cluster_id, name, dataDir, cluster.category);
      updateClusterLabel(cluster.cluster_id, name);
    } catch (e) {
      setOpError(`Label failed: ${e}`);
    } finally {
      setLabelSaving((s) => {
        const next = new Set(s);
        next.delete(cluster.cluster_id);
        return next;
      });
    }
  };

  // Count of clusters that have a draft label different from what's saved.
  // Used to decide whether Save All is enabled and how many it will commit.
  const dirtyDraftCount = useMemo(() => {
    let n = 0;
    for (const c of clusters) {
      const draft = (labelDrafts[c.cluster_id] ?? "").trim();
      if (draft && draft !== (c.label ?? "")) n++;
    }
    return n;
  }, [clusters, labelDrafts]);
  const [savingAll, setSavingAll] = useState(false);

  const handleSaveAll = async () => {
    setOpError(null);
    const targets = clusters.filter((c) => {
      const draft = (labelDrafts[c.cluster_id] ?? "").trim();
      return draft && draft !== (c.label ?? "");
    });
    if (targets.length === 0) return;
    setSavingAll(true);
    setLabelSaving((s) => {
      const next = new Set(s);
      for (const c of targets) next.add(c.cluster_id);
      return next;
    });
    const failures: string[] = [];
    const results = await Promise.allSettled(
      targets.map((c) => {
        const name = labelDrafts[c.cluster_id]!.trim();
        return labelCluster(c.cluster_id, name, dataDir, c.category).then(() => {
          updateClusterLabel(c.cluster_id, name);
        });
      }),
    );
    results.forEach((r, i) => {
      if (r.status === "rejected") {
        failures.push(targets[i].cluster_id.slice(0, 8));
        console.error(
          `[cluster] save-all failed for ${targets[i].cluster_id.slice(0, 8)}:`,
          r.reason,
        );
      }
    });
    setLabelSaving((s) => {
      const next = new Set(s);
      for (const c of targets) next.delete(c.cluster_id);
      return next;
    });
    setSavingAll(false);
    if (failures.length > 0) {
      setOpError(
        `Save All: ${targets.length - failures.length} saved, ${failures.length} failed (${failures.join(", ")})`,
      );
    }
  };

  const handleChangeCategory = async (
    clusterId: string,
    nextCategory: "male" | "female" | "pet",
  ) => {
    setOpError(null);
    try {
      await updateClusterCategory(clusterId, nextCategory, dataDir);
      updateClusterCategoryInStore(clusterId, nextCategory);
    } catch (e) {
      setOpError(`Change category failed: ${e}`);
    }
  };

  const handleRemoveCluster = async (clusterId: string) => {
    setOpError(null);
    console.log(`[cluster] removing group ${clusterId.slice(0, 8)}...`);
    try {
      await removeCluster(clusterId, dataDir);
      console.log(`[cluster] group ${clusterId.slice(0, 8)} removed`);
      const current = useClusterStore.getState().clusters;
      setClusters(current.filter((c) => c.cluster_id !== clusterId));
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      console.error(`[cluster] remove group failed:`, msg);
      setError(`Remove group failed: ${msg}`);
    }
  };

  const handleRemoveAllUnlabeled = async () => {
    setOpError(null);
    const unlabeled = useClusterStore
      .getState()
      .clusters.filter((c) => !c.label || c.label.trim() === "");
    console.log(`[cluster] removing ${unlabeled.length} unlabeled group(s)`);
    const failed: string[] = [];
    for (const c of unlabeled) {
      try {
        await removeCluster(c.cluster_id, dataDir);
      } catch (e: unknown) {
        const msg = e instanceof Error ? e.message : String(e);
        console.error(`[cluster] remove ${c.cluster_id.slice(0, 8)} failed:`, msg);
        failed.push(c.cluster_id);
      }
    }
    const removed = new Set(
      unlabeled.map((c) => c.cluster_id).filter((id) => !failed.includes(id)),
    );
    setClusters(
      useClusterStore.getState().clusters.filter((c) => !removed.has(c.cluster_id)),
    );
    setShowRemoveUnlabeledConfirm(false);
    if (failed.length > 0) {
      setError(`Removed ${removed.size} group(s); ${failed.length} failed.`);
    }
  };

  const handleRemoveDetection = async (detectionId: string) => {
    setOpError(null);
    try {
      await removeDetection(detectionId, dataDir);
      removeDetectionFromClusters(detectionId);
    } catch (e) {
      setOpError(`Remove failed: ${e}`);
    }
  };

  const handleMoveDetection = async (
    detectionId: string,
    targetClusterId: string | null,
  ) => {
    setOpError(null);
    try {
      await moveFaceToCluster(detectionId, targetClusterId, dataDir);
      moveDetectionBetweenClusters(detectionId, targetClusterId);
    } catch (e) {
      setOpError(`Move failed: ${e}`);
    }
  };

  // Split a single face into a brand-new (unlabeled) cluster. Useful when
  // the face shouldn't belong to any existing group and the user wants to
  // start a new person from this single sample.
  const handleSplitToNewCluster = async (detectionId: string) => {
    setOpError(null);
    try {
      const newClusterId = await splitCluster([detectionId], dataDir);
      splitDetectionToNewCluster(detectionId, newClusterId);
    } catch (e) {
      setOpError(`Couldn't create new cluster: ${e}`);
    }
  };

  const unlabeledCount = clusters.filter(
    (c) => !c.label || c.label.trim() === "",
  ).length;

  const sortedClusters = useMemo(() => {
    if (sortMode === "default") return clusters;
    // Always sink unlabeled groups to the bottom so the named ones stay
    // together for fast scanning. Compare labels case-insensitively.
    return [...clusters].sort((a, b) => {
      const al = (a.label ?? "").trim();
      const bl = (b.label ?? "").trim();
      if (!al && !bl) return 0;
      if (!al) return 1;
      if (!bl) return -1;
      const cmp = al.toLowerCase().localeCompare(bl.toLowerCase());
      return sortMode === "name-asc" ? cmp : -cmp;
    });
  }, [clusters, sortMode]);

  return (
    <div className="flex-1 overflow-auto p-6 max-w-7xl mx-auto w-full">
      {showRemoveUnlabeledConfirm && (
        <div className="fixed inset-0 bg-black/40 flex items-center justify-center z-50">
          <div className="bg-white dark:bg-gray-800 rounded-lg shadow-xl p-6 max-w-md w-full mx-4">
            <h3 className="text-lg font-semibold text-gray-900 dark:text-white mb-2">
              Remove all unlabeled groups?
            </h3>
            <p className="text-sm text-gray-600 dark:text-gray-300 mb-1">
              This will permanently remove <b>{unlabeledCount}</b> group
              {unlabeledCount === 1 ? "" : "s"} that you haven&apos;t named yet.
            </p>
            <p className="text-xs text-gray-500 dark:text-gray-400 mb-4">
              The detections inside these groups will be marked dismissed
              (they won&apos;t be re-clustered on the next scan). This can&apos;t be
              undone.
            </p>
            <div className="flex justify-end gap-2">
              <button
                onClick={() => setShowRemoveUnlabeledConfirm(false)}
                className="px-4 py-2 text-sm font-medium text-gray-700 dark:text-gray-200 bg-gray-100 dark:bg-gray-700 hover:bg-gray-200 dark:hover:bg-gray-600 rounded-md"
              >
                Cancel
              </button>
              <button
                onClick={handleRemoveAllUnlabeled}
                className="px-4 py-2 text-sm font-medium text-white bg-red-600 hover:bg-red-700 rounded-md"
              >
                Remove {unlabeledCount} group{unlabeledCount === 1 ? "" : "s"}
              </button>
            </div>
          </div>
        </div>
      )}
      <header className="mb-6">
        <div className="flex items-center justify-between mb-2">
          <h2 className="text-2xl font-bold text-gray-900 dark:text-white">
            Organize Faces
          </h2>
          <div className="flex gap-2">
            {stage === "reviewing" && (
              <button
                onClick={handleContinueToRenamePreview}
                className="px-4 py-2 bg-green-600 hover:bg-green-700 text-white rounded-md text-sm font-medium"
                title="Go to Rename Preview to generate names from the labeled face groups"
              >
                Continue to Rename Preview →
              </button>
            )}
            <button
              onClick={() => handleScan(stage === "reviewing")}
              disabled={stage === "scanning" || stage === "clustering" || targetPhotos.length === 0}
              className="px-4 py-2 bg-blue-600 hover:bg-blue-700 disabled:bg-gray-300 dark:disabled:bg-gray-700 disabled:cursor-not-allowed text-white rounded-md text-sm font-medium"
              title={
                stage === "reviewing"
                  ? "Re-detect every face from scratch (bypasses the local scan cache and re-calls the AI)"
                  : "Scan selected photos for faces. Already-scanned photos use the local cache and finish instantly."
              }
            >
              {stage === "scanning"
                ? `Scanning ${scanProgress?.current ?? 0}/${scanProgress?.total ?? 0}...`
                : stage === "clustering"
                  ? "Clustering..."
                  : stage === "reviewing"
                    ? `Rescan ${targetPhotos.length} photo${targetPhotos.length === 1 ? "" : "s"}`
                    : scanButtonLabel(targetPhotos.length, savedAvgMs)}
            </button>
          </div>
        </div>
        <p className="text-sm text-gray-500 dark:text-gray-400">
          {selectedPhotos.size > 0
            ? `${selectedPhotos.size} photo${selectedPhotos.size === 1 ? "" : "s"} selected`
            : `${photos.length} photo${photos.length === 1 ? "" : "s"} loaded (all will be scanned)`}
          {". "}
          Scan detects every face, groups same-person faces across photos, and lets
          you label each group. Labels flow into the rename template's{" "}
          <code className="font-mono text-xs bg-gray-100 dark:bg-gray-800 px-1 rounded">
            {"{people}"}
          </code>{" "}
          token.
        </p>
      </header>

      {error && (
        <div className="mb-4 p-3 bg-red-100 dark:bg-red-900/40 border border-red-300 dark:border-red-700 rounded text-sm text-red-800 dark:text-red-200">
          {error}
        </div>
      )}
      {opError && (
        <div className="mb-4 p-3 bg-red-100 dark:bg-red-900/40 border border-red-300 dark:border-red-700 rounded text-sm text-red-800 dark:text-red-200">
          {opError}
        </div>
      )}

      {stage === "scanning" && scanProgress && (
        <ProgressBar
          current={scanProgress.current}
          total={scanProgress.total}
          etaMs={etaMs}
        />
      )}

      {stage === "reviewing" && clusters.length === 0 && (
        <div className="text-center text-gray-500 dark:text-gray-400 py-12">
          No clusters to review. Either the scan found no faces, or all faces
          were orphans (missing embeddings).
        </div>
      )}

      {stage === "reviewing" && unlabeledCount > 0 && (
        <div className="mb-4 px-4 py-3 bg-amber-50 dark:bg-amber-900/20 border border-amber-200 dark:border-amber-800 rounded-lg flex items-center justify-between">
          <div>
            <p className="text-sm font-medium text-amber-900 dark:text-amber-100">
              {unlabeledCount} unlabeled group{unlabeledCount === 1 ? "" : "s"}
            </p>
            <p className="text-xs text-amber-700 dark:text-amber-300">
              Label each group you want included in rename output. Unlabeled
              groups are ignored by the <code className="font-mono">{"{people}"}</code> token.
            </p>
          </div>
          <button
            onClick={() => setShowRemoveUnlabeledConfirm(true)}
            className="shrink-0 px-3 py-1.5 text-sm font-medium text-amber-900 dark:text-amber-100 bg-white dark:bg-gray-800 border border-amber-400 dark:border-amber-600 hover:bg-amber-100 dark:hover:bg-amber-900/40 rounded-md"
            title="Permanently delete every group you haven't labeled"
          >
            Remove all unlabeled
          </button>
        </div>
      )}

      {clusters.length > 0 && (
        <>
          <div className="mb-3 flex items-center justify-between gap-2 text-sm">
            <button
              onClick={handleSaveAll}
              disabled={savingAll || dirtyDraftCount === 0}
              title={
                dirtyDraftCount === 0
                  ? "No unsaved label changes to commit"
                  : `Save the ${dirtyDraftCount} label${dirtyDraftCount === 1 ? "" : "s"} you've typed but not yet pressed Save on`
              }
              className="px-3 py-1.5 text-sm font-medium text-white bg-blue-600 hover:bg-blue-700 disabled:bg-gray-300 dark:disabled:bg-gray-700 disabled:cursor-not-allowed rounded-md"
            >
              {savingAll
                ? "Saving..."
                : dirtyDraftCount > 0
                  ? `Save All (${dirtyDraftCount})`
                  : "Save All"}
            </button>
            <div className="flex items-center gap-2">
              <label
                htmlFor="cluster-sort"
                className="text-gray-600 dark:text-gray-400"
              >
                Sort:
              </label>
              <select
                id="cluster-sort"
                value={sortMode}
                onChange={(e) =>
                  setSortMode(e.target.value as typeof sortMode)
                }
                className="px-2 py-1 text-sm bg-white dark:bg-gray-800 border border-gray-300 dark:border-gray-600 rounded-md text-gray-700 dark:text-gray-200"
              >
                <option value="default">Default (scan order)</option>
                <option value="name-asc">Name A → Z</option>
                <option value="name-desc">Name Z → A</option>
              </select>
            </div>
          </div>
          <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
            {sortedClusters.map((cluster) => (
              <ClusterCard
                key={cluster.cluster_id}
                cluster={cluster}
                allClusters={clusters}
                labelDraft={labelDrafts[cluster.cluster_id] ?? cluster.label ?? ""}
                onLabelChange={(v) =>
                  setLabelDrafts((d) => ({ ...d, [cluster.cluster_id]: v }))
                }
                onSaveLabel={() => handleSaveLabel(cluster)}
                labelSaving={labelSaving.has(cluster.cluster_id)}
                onRemoveDetection={handleRemoveDetection}
                onRemoveCluster={handleRemoveCluster}
                onMoveDetection={handleMoveDetection}
                onSplitToNewCluster={handleSplitToNewCluster}
                onChangeCategory={handleChangeCategory}
              />
            ))}
          </div>
        </>
      )}

      {clusters.length > 0 && (
        <p className="mt-4 text-xs text-gray-500 dark:text-gray-400 text-center">
          Drag a face onto a different cluster to move it. Hover a face for more
          options.
        </p>
      )}

      {orphans.length > 0 && (
        <div className="mt-8 p-4 bg-yellow-50 dark:bg-yellow-900/20 border border-yellow-200 dark:border-yellow-800 rounded">
          <h3 className="text-sm font-medium text-yellow-900 dark:text-yellow-100 mb-1">
            {orphans.length} orphan{orphans.length === 1 ? "" : "s"}
          </h3>
          <p className="text-xs text-yellow-800 dark:text-yellow-200">
            These detections don't have embeddings and couldn't be clustered.
            The InsightFace server may have been unavailable when they were
            scanned. You can rescan to retry.
          </p>
        </div>
      )}

      {allDetections.length > 0 && (
        <footer className="mt-8 text-xs text-gray-500 dark:text-gray-400 text-center">
          {allDetections.length} detection{allDetections.length === 1 ? "" : "s"}{" "}
          across {clusters.length} cluster{clusters.length === 1 ? "" : "s"}
          {orphans.length > 0 && ` (${orphans.length} orphan${orphans.length === 1 ? "" : "s"})`}
        </footer>
      )}
    </div>
  );
}

// ---- Subcomponents ---------------------------------------------------------

function ProgressBar({
  current,
  total,
  etaMs,
}: {
  current: number;
  total: number;
  etaMs: number | null;
}) {
  const pct = total > 0 ? Math.round((current / total) * 100) : 0;
  return (
    <div className="mb-4">
      <div className="w-full bg-gray-200 dark:bg-gray-700 rounded-full h-2">
        <div
          className="bg-blue-600 h-2 rounded-full transition-all"
          style={{ width: `${pct}%` }}
        />
      </div>
      <div className="mt-1 text-xs text-gray-500 dark:text-gray-400 text-center">
        Scanning {current} of {total}
        {etaMs != null && etaMs > 500 && ` \u00b7 ~${formatDuration(etaMs)} remaining`}
      </div>
    </div>
  );
}

function scanButtonLabel(count: number, avgMs: number | null): string {
  const noun = `${count} photo${count === 1 ? "" : "s"}`;
  if (count === 0 || avgMs == null) return `Scan ${noun}`;
  return `Scan ${noun} (${formatEstimateRange(avgMs, count, SCAN_CONCURRENCY)})`;
}

const DRAG_MIME = "application/x-scenestamp-detection-id";

function ClusterCard({
  cluster,
  allClusters,
  labelDraft,
  onLabelChange,
  onSaveLabel,
  labelSaving,
  onRemoveDetection,
  onRemoveCluster,
  onMoveDetection,
  onSplitToNewCluster,
  onChangeCategory,
}: {
  cluster: ClusterSnapshot;
  allClusters: ClusterSnapshot[];
  labelDraft: string;
  onLabelChange: (v: string) => void;
  onSaveLabel: () => void;
  labelSaving: boolean;
  onRemoveDetection: (id: string) => void;
  onRemoveCluster: (clusterId: string) => void;
  onMoveDetection: (id: string, target: string | null) => void;
  onSplitToNewCluster: (id: string) => void;
  onChangeCategory: (
    clusterId: string,
    next: "male" | "female" | "pet",
  ) => void;
}) {
  // Show every other cluster as a possible move target. The backend
  // realigns the detection's category to match the destination, so a
  // mis-gendered face can be dragged into the right person's cluster
  // without restriction.
  const moveTargets = allClusters.filter(
    (c) => c.cluster_id !== cluster.cluster_id,
  );

  const [isDragOver, setIsDragOver] = useState(false);

  // NOTE: during dragenter/dragover, HTML5 DnD security rules return "" from
  // dataTransfer.getData() — the actual payload is only readable on drop. We
  // encode the category into the MIME *type* itself (via a second setData in
  // handleDragStart) so we can still do same-category guarding without
  // reading the value. The types array IS readable during dragover.
  const acceptDrag = (e: React.DragEvent) => {
    const types = Array.from(e.dataTransfer.types ?? []).map((t) =>
      t.toLowerCase(),
    );
    return types.includes(DRAG_MIME);
  };

  // Must preventDefault on BOTH dragenter AND dragover for the element to be
  // recognized as a drop target in Chromium-based WebViews (which includes
  // Tauri's WebView2 on Windows).
  const handleDragEnter = (e: React.DragEvent) => {
    const types = Array.from(e.dataTransfer.types ?? []);
    const accepted = acceptDrag(e);
    console.log(
      `[dragenter] cluster=${cluster.cluster_id.slice(0, 8)} types=[${types.join(",")}] accepted=${accepted}`,
    );
    if (accepted) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (!isDragOver) setIsDragOver(true);
    }
  };

  const handleDragOver = (e: React.DragEvent) => {
    if (acceptDrag(e)) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (!isDragOver) setIsDragOver(true);
    }
  };

  const handleDragLeave = () => {
    if (isDragOver) setIsDragOver(false);
  };

  const handleDrop = (e: React.DragEvent) => {
    const id = e.dataTransfer.getData(DRAG_MIME);
    const payloadCategory = e.dataTransfer.getData(
      "application/x-scenestamp-category",
    );
    setIsDragOver(false);
    if (!id) {
      console.warn("[drop] no detection id in payload");
      return;
    }
    e.preventDefault();

    // Cross-category moves are now allowed — the backend realigns the
    // detection's category to match the destination. Log it so it's
    // visible in dev tools but don't block the drop.
    if (payloadCategory && payloadCategory !== cluster.category) {
      console.log(
        `[drop] cross-category: ${payloadCategory} -> ${cluster.category} for ${id.slice(0, 8)}`,
      );
    }

    // No-op if face is already in this cluster
    const alreadyHere = cluster.detections.some((d) => d.id === id);
    if (alreadyHere) return;

    console.log(
      `[drop] moving ${id.slice(0, 8)} -> cluster ${cluster.cluster_id.slice(0, 8)}`,
    );
    void onMoveDetection(id, cluster.cluster_id);
  };

  return (
    <div
      className={`bg-white dark:bg-gray-800 rounded-lg border p-4 shadow-sm transition-colors ${
        isDragOver
          ? "border-blue-500 ring-2 ring-blue-400/50 bg-blue-50 dark:bg-blue-900/20"
          : "border-gray-200 dark:border-gray-700"
      }`}
      onDragEnter={handleDragEnter}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
    >
      <div className="flex items-center justify-between mb-3 gap-2">
        <div className="flex items-center gap-2 flex-wrap">
          <select
            value={cluster.category}
            onChange={(e) =>
              onChangeCategory(
                cluster.cluster_id,
                e.target.value as "male" | "female" | "pet",
              )
            }
            title="Change category — useful when Gemini mis-gendered a face"
            className="text-xs font-medium uppercase tracking-wide px-2 py-0.5 rounded border border-gray-300 dark:border-gray-600 bg-gray-50 dark:bg-gray-700 text-gray-700 dark:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-600 cursor-pointer"
          >
            <option value="male">Male</option>
            <option value="female">Female</option>
            <option value="pet">Pet</option>
          </select>
          <span className="text-xs text-gray-500 dark:text-gray-400">
            {cluster.detections.length} face{cluster.detections.length === 1 ? "" : "s"}
          </span>
        </div>
        <div className="flex items-center gap-2">
          {cluster.label && (
            <span className="text-xs text-green-700 dark:text-green-400">
              {"\u2713"} labeled
            </span>
          )}
          <button
            onClick={() => onRemoveCluster(cluster.cluster_id)}
            title="Remove this entire group"
            className="text-xs text-gray-400 hover:text-red-600 dark:hover:text-red-400 transition-colors"
          >
            Remove group
          </button>
        </div>
      </div>

      <div className="flex gap-2 mb-3">
        <input
          type="text"
          value={labelDraft}
          placeholder="Label this person..."
          onChange={(e) => onLabelChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && labelDraft.trim()) onSaveLabel();
          }}
          className="flex-1 px-2 py-1 text-sm border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-700 text-gray-900 dark:text-gray-100 focus:outline-none focus:border-blue-500"
        />
        <button
          onClick={onSaveLabel}
          disabled={labelSaving || !labelDraft.trim() || labelDraft === cluster.label}
          className="px-3 py-1 text-sm bg-blue-600 hover:bg-blue-700 disabled:bg-gray-300 dark:disabled:bg-gray-700 disabled:cursor-not-allowed text-white rounded"
        >
          {labelSaving ? "..." : "Save"}
        </button>
      </div>

      <div className="grid grid-cols-3 gap-2">
        {cluster.detections.map((det) => (
          <FaceThumb
            key={det.id}
            detection={det}
            moveTargets={moveTargets}
            onRemove={() => onRemoveDetection(det.id)}
            onMove={(target) => onMoveDetection(det.id, target)}
            onSplitToNew={() => onSplitToNewCluster(det.id)}
          />
        ))}
      </div>
    </div>
  );
}

function FaceThumb({
  detection,
  moveTargets,
  onRemove,
  onMove,
  onSplitToNew,
}: {
  detection: FaceDetectionDTO;
  moveTargets: ClusterSnapshot[];
  onRemove: () => void;
  onMove: (target: string | null) => void;
  onSplitToNew: () => void;
}) {
  const photoName = detection.photo_path.split(/[/\\]/).pop() ?? "";

  const handleDragStart = (e: React.DragEvent) => {
    e.dataTransfer.setData(DRAG_MIME, detection.id);
    e.dataTransfer.setData(
      "application/x-scenestamp-category",
      detection.category,
    );
    e.dataTransfer.effectAllowed = "move";
    console.log(
      `[drag] started: ${detection.id.slice(0, 8)} (${detection.category})`,
    );
  };

  return (
    <div className="relative group" draggable onDragStart={handleDragStart}>
      {detection.data_url ? (
        // NOTE: we intentionally leave `draggable` at its HTML default (true)
        // on img elements. Setting draggable={false} here previously blocked
        // the parent wrapper's drag from initiating when the user mouse-downs
        // on the image. Drag events bubble up and the parent's onDragStart
        // handler fires.
        <img
          src={detection.data_url}
          alt={photoName}
          title={photoName}
          className="w-full aspect-square object-cover rounded border border-gray-200 dark:border-gray-700 cursor-grab active:cursor-grabbing select-none"
          loading="lazy"
        />
      ) : (
        <div
          title={photoName}
          className="w-full aspect-square rounded border border-gray-200 dark:border-gray-700 bg-gray-100 dark:bg-gray-700 flex items-center justify-center text-xs text-gray-400"
        >
          no image
        </div>
      )}
      {/* Always-visible remove button. Positioned in the top-right corner so
          it doesn't interfere with the drag handle or the hover actions. */}
      <button
        onClick={(e) => {
          e.stopPropagation();
          onRemove();
        }}
        onMouseDown={(e) => e.stopPropagation()}
        draggable={false}
        title="Remove this face (mark as not relevant)"
        aria-label="Remove face"
        className="absolute top-1 right-1 w-5 h-5 flex items-center justify-center rounded-full bg-black/60 hover:bg-red-600 text-white text-xs leading-none opacity-80 group-hover:opacity-100 transition-opacity"
      >
        {"\u00d7"}
      </button>
      {/* Hover overlay must stay `pointer-events-none` at ALL times on the
          container so drags from the image are never intercepted. We opt
          individual interactive children (select, button) back in with
          `pointer-events-auto`. */}
      <div className="absolute inset-0 bg-black/0 group-hover:bg-black/60 transition-colors rounded flex flex-col items-stretch justify-end gap-1 p-1 opacity-0 group-hover:opacity-100 pointer-events-none">
        <select
          value=""
          onChange={(e) => {
            const v = e.target.value;
            if (v === "__orphan") onMove(null);
            else if (v === "__new__") onSplitToNew();
            else if (v) onMove(v);
            e.currentTarget.value = "";
          }}
          onClick={(e) => e.stopPropagation()}
          onMouseDown={(e) => e.stopPropagation()}
          draggable={false}
          className="text-xs px-1 py-0.5 bg-white dark:bg-gray-800 text-gray-900 dark:text-gray-100 rounded border border-gray-300 dark:border-gray-600 pointer-events-auto"
        >
          <option value="" disabled>
            Move to...
          </option>
          <option value="__new__">{"+ New cluster"}</option>
          {moveTargets.map((c) => (
            <option key={c.cluster_id} value={c.cluster_id}>
              {c.label ?? `Cluster ${c.cluster_id.slice(0, 6)}`} ({c.detections.length})
            </option>
          ))}
          <option value="__orphan">{"\u2014 No cluster \u2014"}</option>
        </select>
        <button
          onClick={onRemove}
          onMouseDown={(e) => e.stopPropagation()}
          draggable={false}
          className="text-xs px-1 py-0.5 bg-red-600 hover:bg-red-700 text-white rounded pointer-events-auto"
        >
          Not a face
        </button>
      </div>
    </div>
  );
}

