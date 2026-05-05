import { useState, useEffect, useRef } from "react";
import { useFaceStore } from "../../stores/faceStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { usePhotoStore } from "../../stores/photoStore";
import {
  listFaces,
  removeFace,
  renameFace,
  detectFaces,
  addFace,
  updateFaceCategory,
  scoreFaceSample,
  generateThumbnail,
  scanFolder,
  pickFolder,
} from "../../lib/tauri-commands";
import type { FaceCategoryType, FaceSampleScore, DetectedFace, FaceEntry, PersonCoverageScore } from "../../lib/tauri-commands";
import { appDataDir } from "@tauri-apps/api/path";

const CATEGORY_LABELS: Record<FaceCategoryType, string> = {
  male: "M",
  female: "F",
  pet: "Pet",
};

const CATEGORY_COLORS: Record<FaceCategoryType, string> = {
  male: "bg-blue-100 text-blue-700 dark:bg-blue-900/40 dark:text-blue-300",
  female: "bg-pink-100 text-pink-700 dark:bg-pink-900/40 dark:text-pink-300",
  pet: "bg-amber-100 text-amber-700 dark:bg-amber-900/40 dark:text-amber-300",
};

export function FaceLibraryPanel() {
  const {
    detectedFaces,
    setDetectedFaces,
    clearDetectedFaces,
    isDetecting,
    setIsDetecting,
  } = useFaceStore();
  const { geminiEndpoint } = useSettingsStore();
  const { photos: mainPhotos } = usePhotoStore();

  const [dataDir, setDataDir] = useState("");
  const [libraryFaces, setLibraryFaces] = useState<FaceEntry[]>([]);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editGroupId, setEditGroupId] = useState<string>(""); // person_id to merge into
  const [newFaceName, setNewFaceName] = useState<Record<string, string>>({});
  const [newFaceCategory, setNewFaceCategory] = useState<Record<string, FaceCategoryType>>({});
  const [newFaceGroupId, setNewFaceGroupId] = useState<Record<string, string>>({});
  const [faceScores, setFaceScores] = useState<Record<string, FaceSampleScore>>({});
  const [scoringFaceIds, setScoringFaceIds] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<string | null>(null);

  // Photo source for face scanning
  const [scanFolderPath, setScanFolderPath] = useState<string | null>(null);
  const [scanPhotoPaths, setScanPhotoPaths] = useState<string[]>([]);
  const [scanThumbnails, setScanThumbnails] = useState<Record<string, string>>({});
  const [scanSelection, setScanSelection] = useState<Set<string>>(new Set());
  const [scanLoadingFolder, setScanLoadingFolder] = useState(false);
  const [scanProgress, setScanProgress] = useState<{ current: number; total: number } | null>(null);
  const scanCancelledRef = useRef(false);

  // Load face library on mount
  useEffect(() => {
    (async () => {
      const dir = await appDataDir();
      setDataDir(dir);
      try {
        const faceList = await listFaces(dir);
        setLibraryFaces(faceList);
      } catch (err) {
        console.error("Failed to load face library:", err);
        setError(String(err));
      }
    })();
  }, []);

  const refreshLibraryFaces = async () => {
    if (!dataDir) return;
    const faceList = await listFaces(dataDir);
    setLibraryFaces(faceList);
  };

  const scoreBadgeClass = (rating?: string) => {
    switch (rating) {
      case "good":
        return "bg-green-100 text-green-700 dark:bg-green-900/40 dark:text-green-300 border-green-200 dark:border-green-800";
      case "usable":
        return "bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300 border-amber-200 dark:border-amber-800";
      case "poor":
        return "bg-red-100 text-red-700 dark:bg-red-900/40 dark:text-red-300 border-red-200 dark:border-red-800";
      default:
        return "bg-gray-100 text-gray-600 dark:bg-gray-800 dark:text-gray-300 border-gray-200 dark:border-gray-700";
    }
  };

  const scoreLabel = (score?: FaceSampleScore) => {
    if (!score) return "Checking...";
    if (score.rating === "good") return `Good ${score.score}`;
    if (score.rating === "usable") return `Usable ${score.score}`;
    return `Poor ${score.score}`;
  };

  const coverageBadgeClass = (rating?: string) => {
    switch (rating) {
      case "strong":
        return "bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300 border-emerald-200 dark:border-emerald-800";
      case "medium":
        return "bg-sky-100 text-sky-700 dark:bg-sky-900/40 dark:text-sky-300 border-sky-200 dark:border-sky-800";
      case "weak":
        return "bg-rose-100 text-rose-700 dark:bg-rose-900/40 dark:text-rose-300 border-rose-200 dark:border-rose-800";
      default:
        return "bg-gray-100 text-gray-600 dark:bg-gray-800 dark:text-gray-300 border-gray-200 dark:border-gray-700";
    }
  };

  const coverageLabel = (coverage?: PersonCoverageScore | null) => {
    if (!coverage) return "Coverage ...";
    if (coverage.rating === "strong") return `Strong ${coverage.score}`;
    if (coverage.rating === "medium") return `Medium ${coverage.score}`;
    return `Weak ${coverage.score}`;
  };

  const runFaceScore = async (
    detected: DetectedFace,
    personId?: string,
    category?: FaceCategoryType,
  ) => {
    if (!dataDir) return;
    setScoringFaceIds((prev) => ({ ...prev, [detected.id]: true }));
    try {
      const score = await scoreFaceSample(
        dataDir,
        detected.crop_path,
        personId,
        category ?? newFaceCategory[detected.id] ?? detected.category,
      );
      setFaceScores((prev) => ({ ...prev, [detected.id]: score }));
    } catch (err) {
      console.error("Failed to score face sample:", err);
    } finally {
      setScoringFaceIds((prev) => ({ ...prev, [detected.id]: false }));
    }
  };

  const scoreDetectedBatch = async (detected: DetectedFace[]) => {
    for (const face of detected) {
      await runFaceScore(face);
    }
  };

  // Derive available photos: custom folder photos, or fall back to main loaded photos
  const availablePhotos = scanPhotoPaths.length > 0
    ? scanPhotoPaths
    : mainPhotos.map((p) => p.file_path);
  const photosToScan = scanSelection.size > 0
    ? availablePhotos.filter((p) => scanSelection.has(p))
    : availablePhotos;

  // Thumbnails: for custom folder use scanThumbnails, for main photos use their existing thumbnails
  const getThumbnailForPath = (filePath: string): string | undefined => {
    if (scanThumbnails[filePath]) return scanThumbnails[filePath];
    const mainPhoto = mainPhotos.find((p) => p.file_path === filePath);
    return mainPhoto?.thumbnail_path ?? undefined;
  };

  const handleBrowseFolder = async () => {
    const folder = await pickFolder("Select folder to scan for faces", scanFolderPath ?? undefined);
    if (!folder) return;

    setScanFolderPath(folder);
    setScanSelection(new Set());
    setScanThumbnails({});
    setError(null);
    setScanLoadingFolder(true);

    try {
      const result = await scanFolder(folder, true);
      setScanPhotoPaths(result.files);

      // Generate thumbnails progressively
      const cacheDir = dataDir + "/thumbnails";
      const THUMB_BATCH = 8;
      for (let i = 0; i < result.files.length; i += THUMB_BATCH) {
        const batch = result.files.slice(i, i + THUMB_BATCH);
        const results = await Promise.allSettled(
          batch.map((fp) => generateThumbnail(fp, cacheDir))
        );
        const updates: Record<string, string> = {};
        for (let j = 0; j < batch.length; j++) {
          const r = results[j];
          if (r.status === "fulfilled") updates[batch[j]] = r.value;
        }
        setScanThumbnails((prev) => ({ ...prev, ...updates }));
      }
    } catch (err) {
      setError(`Failed to load folder: ${err}`);
      setScanPhotoPaths([]);
    } finally {
      setScanLoadingFolder(false);
    }
  };

  const handleClearScanFolder = () => {
    setScanFolderPath(null);
    setScanPhotoPaths([]);
    setScanThumbnails({});
    setScanSelection(new Set());
  };

  const toggleScanPhoto = (filePath: string) => {
    setScanSelection((prev) => {
      const next = new Set(prev);
      if (next.has(filePath)) next.delete(filePath);
      else next.add(filePath);
      return next;
    });
  };

  const handleScanForFaces = async () => {
    if (!geminiEndpoint) {
      setError("AI endpoint not configured. Enable AI in settings.");
      return;
    }
    if (photosToScan.length === 0) {
      setError("No photos available to scan. Load a folder or select photos.");
      return;
    }

    setError(null);
    setIsDetecting(true);
    clearDetectedFaces();
    setScanProgress(null);
    scanCancelledRef.current = false;

    try {
      const outputDir = dataDir + "/face_crops";
      const allDetected: DetectedFace[] = [];
      const CONCURRENCY = 4;

      for (let i = 0; i < photosToScan.length; i += CONCURRENCY) {
        if (scanCancelledRef.current) break;

        const batch = photosToScan.slice(i, i + CONCURRENCY);
        setScanProgress({
          current: Math.min(i + CONCURRENCY, photosToScan.length),
          total: photosToScan.length,
        });

        const results = await Promise.allSettled(
          batch.map((fp) => detectFaces(fp, geminiEndpoint, outputDir))
        );
        for (const r of results) {
          if (r.status === "fulfilled") allDetected.push(...r.value);
        }
      }

      setDetectedFaces(allDetected);
      setFaceScores({});
      setScoringFaceIds({});
      void scoreDetectedBatch(allDetected);

      if (allDetected.length === 0 && !scanCancelledRef.current) {
        setError("No faces detected in the scanned photos.");
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setIsDetecting(false);
      setScanProgress(null);
    }
  };

  const handleAddDetectedFace = async (faceId: string) => {
    const name = newFaceName[faceId]?.trim();
    if (!name) return;

    const detected = detectedFaces.find((f) => f.id === faceId);
    if (!detected) return;

    const category = newFaceCategory[faceId] || detected.category || "male";
    const personId = newFaceGroupId[faceId] || undefined;

    try {
      await addFace(dataDir, name, detected.crop_path, personId, category);
      // Non-blocking refresh — UI updates via detected list cleanup below
      refreshLibraryFaces().catch(() => {});
      // Remove from detected list
      setDetectedFaces(detectedFaces.filter((f) => f.id !== faceId));
      setFaceScores((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
      setScoringFaceIds((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
      setNewFaceName((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
      setNewFaceCategory((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
      setNewFaceGroupId((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
    } catch (err) {
      setError(String(err));
    }
  };

  const handleDismissDetected = (faceId: string) => {
    setDetectedFaces(detectedFaces.filter((f) => f.id !== faceId));
    setFaceScores((prev) => {
      const next = { ...prev };
      delete next[faceId];
      return next;
    });
    setScoringFaceIds((prev) => {
      const next = { ...prev };
      delete next[faceId];
      return next;
    });
  };

  const handleRemoveFace = async (faceId: string) => {
    // Optimistic UI update — remove immediately, then sync with backend
    setLibraryFaces((prev) => prev.filter((f) => f.id !== faceId));
    setError(null);
    try {
      await removeFace(dataDir, faceId);
      // Background refresh to get updated coverage scores
      refreshLibraryFaces().catch(() => {});
    } catch (err) {
      setError(String(err));
      // Revert on failure
      await refreshLibraryFaces();
    }
  };

  const handleStartRename = (faceId: string, currentName: string) => {
    setEditingId(faceId);
    setEditName(currentName);
    setEditGroupId("");
  };

  const handleSaveRename = async (faceId: string) => {
    const trimmed = editName.trim();
    if (!trimmed) return;
    const personId = editGroupId || undefined;
    // Optimistic: update name in UI immediately
    setLibraryFaces((prev) =>
      prev.map((f) => {
        if (f.person_id === libraryFaces.find((lf) => lf.id === faceId)?.person_id) {
          return { ...f, name: trimmed, ...(personId ? { person_id: personId } : {}) };
        }
        return f;
      })
    );
    setEditingId(null);
    setEditGroupId("");
    try {
      await renameFace(dataDir, faceId, trimmed, personId);
      refreshLibraryFaces().catch(() => {});
    } catch (err) {
      setError(String(err));
      await refreshLibraryFaces();
    }
  };

  // Get unique person groups for the "group with" dropdown
  const personGroups = libraryFaces.reduce<{ person_id: string; name: string }[]>(
    (acc, f) => {
      if (!acc.some((g) => g.person_id === f.person_id)) {
        acc.push({ person_id: f.person_id, name: f.name });
      }
      return acc;
    },
    []
  );

  return (
    <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg p-4">
      <div className="flex items-center justify-between mb-3">
        <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300">
          Face Library
          {libraryFaces.length > 0 && (
            <span className="font-normal text-gray-500 ml-1">
              ({libraryFaces.length}/50)
            </span>
          )}
        </h3>
        <div className="flex items-center gap-2">
          {!geminiEndpoint && (
            <span className="text-[10px] text-amber-600 dark:text-amber-400">
              Enable AI in Settings first
            </span>
          )}
          <button
            onClick={handleScanForFaces}
            disabled={isDetecting || !geminiEndpoint || photosToScan.length === 0}
            className="px-3 py-1.5 text-xs font-medium text-white bg-purple-600 rounded-md hover:bg-purple-700 disabled:opacity-30 disabled:cursor-not-allowed transition-colors"
            title={
              !geminiEndpoint ? "Enable AI in Settings first"
              : photosToScan.length === 0 ? "Load a folder or select photos to scan"
              : `Scan ${scanSelection.size > 0 ? scanSelection.size : availablePhotos.length} photo${(scanSelection.size > 0 ? scanSelection.size : availablePhotos.length) !== 1 ? "s" : ""} for faces`
            }
          >
            {isDetecting ? "Scanning..." : scanSelection.size > 0 ? `Scan ${scanSelection.size} Photos` : "Scan for Faces"}
          </button>
        </div>
      </div>

      {/* Photo source selector */}
      <div className="mb-3 border border-gray-200 dark:border-gray-700 rounded-lg p-3">
        <div className="flex items-center justify-between mb-2">
          <span className="text-xs font-medium text-gray-600 dark:text-gray-400">
            {scanFolderPath
              ? <>Scan folder: <span className="text-gray-800 dark:text-gray-200">{scanFolderPath.split(/[/\\]/).pop()}</span> ({scanPhotoPaths.length} photos)</>
              : mainPhotos.length > 0
                ? <>Using loaded photos ({mainPhotos.length})</>
                : "No photos available"
            }
          </span>
          <div className="flex items-center gap-2">
            {scanFolderPath && (
              <button
                onClick={handleClearScanFolder}
                className="text-[10px] text-gray-500 hover:text-gray-700 dark:hover:text-gray-300"
              >
                Use loaded photos
              </button>
            )}
            <button
              onClick={handleBrowseFolder}
              disabled={scanLoadingFolder || isDetecting}
              className="px-2 py-1 text-[11px] font-medium border border-gray-300 dark:border-gray-600 rounded hover:bg-gray-50 dark:hover:bg-gray-700 disabled:opacity-50 text-gray-700 dark:text-gray-300"
            >
              {scanLoadingFolder ? "Loading..." : "Browse Folder..."}
            </button>
          </div>
        </div>

        {/* Photo preview strip */}
        {availablePhotos.length > 0 && (
          <>
            <div className="flex items-center gap-2 mb-2">
              <button
                onClick={() => setScanSelection(new Set(availablePhotos))}
                className="text-[10px] text-indigo-600 dark:text-indigo-400 hover:underline"
              >
                Select All
              </button>
              <button
                onClick={() => setScanSelection(new Set())}
                className="text-[10px] text-gray-500 hover:underline"
              >
                Clear
              </button>
              {scanSelection.size > 0 && (
                <span className="text-[10px] text-gray-500">
                  {scanSelection.size} of {availablePhotos.length} selected
                </span>
              )}
            </div>
            <div className="flex gap-1.5 overflow-x-auto pb-1" style={{ maxHeight: "80px" }}>
              {availablePhotos.map((filePath) => {
                const thumb = getThumbnailForPath(filePath);
                const isSelected = scanSelection.has(filePath);
                const fileName = filePath.split(/[/\\]/).pop() || filePath;
                return (
                  <button
                    key={filePath}
                    onClick={() => toggleScanPhoto(filePath)}
                    className={`flex-shrink-0 w-14 h-14 rounded border-2 overflow-hidden transition-all ${
                      isSelected
                        ? "border-indigo-500 ring-1 ring-indigo-300"
                        : "border-transparent opacity-60 hover:opacity-100"
                    }`}
                    title={fileName}
                  >
                    {thumb ? (
                      <img src={thumb} alt={fileName} className="w-full h-full object-cover" />
                    ) : (
                      <div className="w-full h-full bg-gray-200 dark:bg-gray-700 flex items-center justify-center text-[8px] text-gray-400">
                        {fileName.slice(0, 6)}
                      </div>
                    )}
                  </button>
                );
              })}
            </div>
          </>
        )}
      </div>

      {error && (
        <div className="mb-3 p-2 bg-red-50 dark:bg-red-900/30 border border-red-200 dark:border-red-800 rounded text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}

      {/* Scanning progress with cancel */}
      {isDetecting && (
        <div className="mb-3">
          <div className="flex items-center justify-between mb-1">
            <div className="flex items-center gap-2">
              <div className="w-4 h-4 border-2 border-purple-500 border-t-transparent rounded-full animate-spin" />
              <span className="text-xs text-purple-700 dark:text-purple-300">
                {scanProgress
                  ? `Scanning photo ${scanProgress.current} of ${scanProgress.total}...`
                  : "Starting scan..."}
              </span>
            </div>
            <button
              onClick={() => { scanCancelledRef.current = true; }}
              className="px-2 py-0.5 text-[10px] text-red-600 border border-red-300 rounded hover:bg-red-50 dark:hover:bg-red-900/30"
            >
              Cancel
            </button>
          </div>
          {scanProgress && (
            <div className="w-full h-1.5 bg-gray-200 dark:bg-gray-700 rounded-full overflow-hidden">
              <div
                className="h-full bg-purple-500 transition-all duration-300"
                style={{ width: `${(scanProgress.current / scanProgress.total) * 100}%` }}
              />
            </div>
          )}
        </div>
      )}

      {/* Detected faces (wizard) */}
      {detectedFaces.length > 0 && (
        <div className="mb-4">
          <h4 className="text-xs font-semibold text-purple-700 dark:text-purple-300 mb-2">
            Detected Faces ({detectedFaces.length}) — Name the ones you want to keep
          </h4>
          <div className="grid grid-cols-4 gap-3">
            {detectedFaces.map((face) => (
              <div
                key={face.id}
                className="border border-purple-200 dark:border-purple-700 rounded-lg p-2 flex flex-col items-center gap-1.5"
              >
                <img
                  src={face.data_url}
                  alt="Detected face"
                  className="w-20 h-20 rounded-full object-cover border-2 border-purple-100 dark:border-purple-800"
                />
                <input
                  type="text"
                  placeholder="Name..."
                  value={newFaceName[face.id] || ""}
                  onChange={(e) =>
                    setNewFaceName((prev) => ({
                      ...prev,
                      [face.id]: e.target.value,
                    }))
                  }
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleAddDetectedFace(face.id);
                  }}
                  className="w-full px-2 py-1 text-xs border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-900 text-gray-800 dark:text-gray-200"
                />
                <select
                  value={newFaceCategory[face.id] || face.category || "male"}
                  onChange={(e) => {
                    const category = e.target.value as FaceCategoryType;
                    setNewFaceCategory((prev) => ({
                      ...prev,
                      [face.id]: category,
                    }));
                    void runFaceScore(face, newFaceGroupId[face.id] || undefined, category);
                  }}
                  className="w-full px-2 py-1 text-xs border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-900 text-gray-800 dark:text-gray-200"
                >
                  <option value="male">Male</option>
                  <option value="female">Female</option>
                  <option value="pet">Pet</option>
                </select>
                {libraryFaces.length > 0 && (
                  <select
                    value={newFaceGroupId[face.id] || ""}
                    onChange={(e) => {
                      const personId = e.target.value;
                      setNewFaceGroupId((prev) => ({
                        ...prev,
                        [face.id]: personId,
                      }));
                      // Auto-fill name from selected group
                      if (personId) {
                        const group = libraryFaces.find(
                          (f) => f.person_id === personId
                        );
                        if (group) {
                          setNewFaceName((prev) => ({
                            ...prev,
                            [face.id]: group.name,
                          }));
                        }
                      }
                      void runFaceScore(
                        face,
                        personId || undefined,
                        newFaceCategory[face.id] || face.category,
                      );
                    }}
                    className="w-full px-2 py-1 text-[10px] border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-900 text-gray-600 dark:text-gray-400"
                  >
                    <option value="">New person</option>
                    {personGroups.map((g) => (
                      <option key={g.person_id} value={g.person_id}>
                        Group with: {g.name}
                      </option>
                    ))}
                  </select>
                )}
                <div className={`w-full rounded border px-2 py-1 text-[10px] leading-tight ${scoreBadgeClass(faceScores[face.id]?.rating)}`}>
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold">{scoreLabel(faceScores[face.id])}</span>
                    {scoringFaceIds[face.id] && <span className="text-[9px] opacity-70">Scoring...</span>}
                  </div>
                  <div className="mt-0.5">
                    {faceScores[face.id]?.summary || "Evaluating this sample for matching quality..."}
                  </div>
                  {faceScores[face.id]?.warnings?.[0] && (
                    <div className="mt-0.5 opacity-90">
                      Warning: {faceScores[face.id].warnings[0]}
                    </div>
                  )}
                </div>
                <div className="flex gap-1">
                  <button
                    onClick={() => handleAddDetectedFace(face.id)}
                    disabled={!newFaceName[face.id]?.trim()}
                    className="px-2 py-0.5 text-xs text-green-700 border border-green-300 rounded hover:bg-green-50 disabled:opacity-40"
                  >
                    Save
                  </button>
                  <button
                    onClick={() => handleDismissDetected(face.id)}
                    className="px-2 py-0.5 text-xs text-gray-500 border border-gray-300 rounded hover:bg-gray-50"
                  >
                    Skip
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Saved faces — grouped by person */}
      {libraryFaces.length > 0 ? (
        <div
          className="grid gap-3"
          style={{ gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))" }}
        >
          {personGroups.map((group) => {
            const groupFaces = libraryFaces.filter(
              (f) => f.person_id === group.person_id
            );
            const firstFace = groupFaces[0];
            if (!firstFace) return null;
            return (
              <div
                key={group.person_id}
                className="border border-gray-200 dark:border-gray-700 rounded-lg p-3 min-w-0"
              >
                {/* Header */}
                <div className="mb-3">
                  {editingId === firstFace.id ? (
                    <div className="flex-1 flex flex-col gap-1">
                      <div className="flex gap-1">
                        <input
                          type="text"
                          value={editName}
                          onChange={(e) => setEditName(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter")
                              handleSaveRename(firstFace.id);
                            if (e.key === "Escape") {
                              setEditingId(null);
                              setEditGroupId("");
                            }
                          }}
                          className="flex-1 px-2 py-1 text-xs border border-blue-400 rounded bg-white dark:bg-gray-900 text-gray-800 dark:text-gray-200"
                          autoFocus
                        />
                        <button
                          onClick={() => handleSaveRename(firstFace.id)}
                          className="px-2 py-1 text-xs text-blue-600"
                        >
                          OK
                        </button>
                      </div>
                      {personGroups.length > 1 && (
                        <select
                          value={editGroupId}
                          onChange={(e) => {
                            setEditGroupId(e.target.value);
                            if (e.target.value) {
                              const g = personGroups.find(
                                (pg) => pg.person_id === e.target.value
                              );
                              if (g) setEditName(g.name);
                            }
                          }}
                          className="w-full px-1 py-0.5 text-[10px] border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-900 text-gray-600 dark:text-gray-400"
                        >
                          <option value="">New person</option>
                          {personGroups
                            .filter(
                              (g) => g.person_id !== firstFace.person_id
                            )
                            .map((g) => (
                              <option
                                key={g.person_id}
                                value={g.person_id}
                              >
                                Merge with: {g.name}
                              </option>
                            ))}
                        </select>
                      )}
                    </div>
                  ) : (
                    <div className="flex flex-col gap-2">
                      <div className="flex items-start justify-between gap-2">
                        <span className="min-w-0 truncate text-sm font-medium text-gray-700 dark:text-gray-300">
                          {group.name}
                        </span>
                        <div className="flex items-center gap-2 flex-shrink-0">
                          <button
                            onClick={async () => {
                              const categories: FaceCategoryType[] = [
                                "male",
                                "female",
                                "pet",
                              ];
                              const current = firstFace.category || "male";
                              const idx = categories.indexOf(current);
                              const next =
                                categories[(idx + 1) % categories.length];
                              // Optimistic UI update
                              setLibraryFaces((prev) =>
                                prev.map((f) =>
                                  f.person_id === group.person_id
                                    ? { ...f, category: next }
                                    : f
                                )
                              );
                              try {
                                for (const f of groupFaces) {
                                  await updateFaceCategory(dataDir, f.id, next);
                                }
                                refreshLibraryFaces().catch(() => {});
                              } catch (err) {
                                setError(String(err));
                                await refreshLibraryFaces();
                              }
                            }}
                            className={`px-1.5 py-0.5 text-[10px] font-semibold rounded ${
                              firstFace.category
                                ? CATEGORY_COLORS[firstFace.category]
                                : "bg-gray-100 text-gray-500 dark:bg-gray-700 dark:text-gray-400"
                            }`}
                            title={`Category: ${firstFace.category || "unset"} — click to change`}
                          >
                            {firstFace.category
                              ? CATEGORY_LABELS[firstFace.category]
                              : "?"}
                          </button>
                          <button
                            onClick={() =>
                              handleStartRename(firstFace.id, firstFace.name)
                            }
                            className="text-xs text-blue-500 hover:text-blue-700"
                          >
                            Rename
                          </button>
                        </div>
                      </div>
                      <div
                        className={`inline-flex w-fit items-center gap-1 rounded-full border px-2 py-1 text-[10px] font-medium ${coverageBadgeClass(firstFace.coverage_score?.rating)}`}
                        title={[
                          firstFace.coverage_score
                            ? `Coverage score ${firstFace.coverage_score.score} from ${firstFace.coverage_score.sample_count} saved sample${firstFace.coverage_score.sample_count === 1 ? "" : "s"}.`
                            : null,
                          ...(firstFace.coverage_score?.reasons ?? []),
                          ...(firstFace.coverage_score?.warnings ?? []),
                        ]
                          .filter(Boolean)
                          .join("\n")}
                      >
                        <span className="opacity-80">Coverage</span>
                        <span className="font-semibold">{coverageLabel(firstFace.coverage_score)}</span>
                      </div>
                    </div>
                  )}
                </div>

                {/* Face thumbnails grid with X buttons */}
                <div className="flex flex-wrap gap-2">
                  {groupFaces.map((face) => (
                    <div key={face.id} className="w-[4.5rem] flex flex-col items-center gap-1">
                      <div className="relative group">
                        <img
                          src={face.data_url}
                          alt={face.name}
                          className="w-14 h-14 rounded-full object-cover border-2 border-gray-100 dark:border-gray-700"
                        />
                        <button
                          onClick={() => handleRemoveFace(face.id)}
                          className="absolute -top-1 -right-1 w-5 h-5 bg-red-500 hover:bg-red-600 text-white rounded-full text-xs flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity shadow-sm"
                          title="Remove this photo"
                        >
                          ×
                        </button>
                      </div>
                      <div
                        className={`w-full rounded border px-1.5 py-1 text-[9px] leading-tight text-center ${scoreBadgeClass(face.sample_score?.rating)}`}
                        title={[
                          face.sample_score?.summary,
                          face.sample_score?.warnings?.[0]
                            ? `Warning: ${face.sample_score.warnings[0]}`
                            : null,
                        ]
                          .filter(Boolean)
                          .join("\n")}
                      >
                        <div className="font-semibold">{scoreLabel(face.sample_score ?? undefined)}</div>
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        !isDetecting &&
        detectedFaces.length === 0 && (
          <p className="text-xs text-gray-500 dark:text-gray-400">
            No faces saved yet. Load photos and click "Scan for Faces" to detect faces in your photos.
          </p>
        )
      )}

    </div>
  );
}
