import { useState, useRef, useCallback, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { usePhotoStore } from "../../stores/photoStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { usePhotos } from "../../hooks/usePhotos";
import { renderTemplate } from "../../lib/template-engine";
import { TokenPicker } from "../TemplateEditor/TokenPicker";
import {
  generateRenamePlan,
  generateCopyPlan,
  executeRenamePlan,
  undoLastRename,
  canUndo,
  fixOrientation,
  rotateImagesBatch,
  listFaces,
  detectFaces,
  addFace,
} from "../../lib/tauri-commands";
import { formatCost, costSummary } from "../../lib/gemini-cost";
import { useAuthStore, addOfflineUsage, getOfflineUsage, clearOfflineUsage } from "../../stores/authStore";
import { useFaceStore } from "../../stores/faceStore";
import { getRenameBalance, recordUsage } from "../../lib/supabase";
import { appDataDir } from "@tauri-apps/api/path";
import { PaymentOverlay } from "../Payment/PaymentOverlay";
import type { RenamePlan } from "../../types/rename";


export function RenamePreview() {
  const {
    photos,
    selectedPhotos,
    templatePattern,
    setTemplatePattern,
    setRenamePlan,
    isRenaming,
    setIsRenaming,
    setCurrentView,
  } = usePhotoStore();

  const { renameMode, setRenameMode, copyDestination, setCopyDestination, autoRotate, setAutoRotate, geminiEndpoint } =
    useSettingsStore();
  const { user, isAuthenticated, renameBalance, setRenameBalance } = useAuthStore();
  const { aiReady, enrichmentStatus, aiGenerating, aiCostEstimate, aiPhotosProcessed } = usePhotoStore();
  const { generateAiDescriptions, cancelAiDescriptions } = usePhotos();

  const {
    faces,
    setFaces,
    detectedFaces,
    setDetectedFaces,
    isDetecting,
    setIsDetecting,
    addFaceEntry,
  } = useFaceStore();

  const [undoAvailable, setUndoAvailable] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [completedPlan, setCompletedPlan] = useState<RenamePlan | null>(null);
  const [dataDir, setDataDir] = useState("");
  const [newFaceName, setNewFaceName] = useState<Record<string, string>>({});
  const [faceError, setFaceError] = useState<string | null>(null);
  const [faceScanProgress, setFaceScanProgress] = useState<{ current: number; total: number } | null>(null);
  const [faceScanSelection, setFaceScanSelection] = useState<Set<string>>(new Set());
  const [showFacePhotoSelector, setShowFacePhotoSelector] = useState(false);
  const [showPayment, setShowPayment] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  // Load face library and data dir on mount
  useEffect(() => {
    (async () => {
      const dir = await appDataDir();
      setDataDir(dir);
      try {
        const faceList = await listFaces(dir);
        setFaces(faceList);
      } catch (err) {
        console.error("Failed to load face library:", err);
      }
    })();
  }, [setFaces]);

  const faceScanPhotos = faceScanSelection.size > 0
    ? photos.filter((p) => faceScanSelection.has(p.file_path))
    : photos;

  const toggleFaceScanPhoto = (filePath: string) => {
    setFaceScanSelection((prev) => {
      const next = new Set(prev);
      if (next.has(filePath)) {
        next.delete(filePath);
      } else {
        next.add(filePath);
      }
      return next;
    });
  };

  const handleScanForFaces = async () => {
    if (!geminiEndpoint) {
      setFaceError("AI endpoint not configured. Enable AI in settings.");
      return;
    }
    setFaceError(null);
    setIsDetecting(true);
    setFaceScanProgress(null);

    try {
      const photosToScan = faceScanPhotos;
      const outputDir = dataDir + "/face_crops";
      const allDetected: Awaited<ReturnType<typeof detectFaces>>  = [];

      for (let i = 0; i < photosToScan.length; i++) {
        setFaceScanProgress({ current: i + 1, total: photosToScan.length });
        try {
          const faces = await detectFaces(photosToScan[i].file_path, geminiEndpoint, outputDir);
          allDetected.push(...faces);
        } catch (err) {
          console.warn(`Face detection failed for photo ${i + 1}:`, err);
        }
      }

      setDetectedFaces(allDetected);
      setFaceScanProgress(null);
      if (allDetected.length === 0) {
        setFaceError("No faces detected in the scanned photos.");
      }
    } catch (err) {
      setFaceError(String(err));
    } finally {
      setIsDetecting(false);
      setFaceScanProgress(null);
    }
  };

  const handleAddDetectedFace = async (faceId: string) => {
    const name = newFaceName[faceId]?.trim();
    if (!name) return;
    const detected = detectedFaces.find((f) => f.id === faceId);
    if (!detected) return;
    try {
      const entry = await addFace(dataDir, name, detected.crop_path);
      addFaceEntry(entry);
      setDetectedFaces(detectedFaces.filter((f) => f.id !== faceId));
      setNewFaceName((prev) => {
        const next = { ...prev };
        delete next[faceId];
        return next;
      });
    } catch (err) {
      setFaceError(String(err));
    }
  };

  const handleDismissDetected = (faceId: string) => {
    setDetectedFaces(detectedFaces.filter((f) => f.id !== faceId));
  };

  // Determine which photos will be renamed (selected or all)
  const targetPhotos =
    selectedPhotos.size > 0
      ? photos.filter((p) => selectedPhotos.has(p.file_path))
      : photos;

  // Generate preview entries using client-side template engine
  const previewEntries = targetPhotos.map((photo, index) => ({
    originalName: photo.file_name,
    newName: renderTemplate(templatePattern, photo, index + 1),
    filePath: photo.file_path,
  }));

  const insertTokenAtCursor = useCallback(
    (token: string) => {
      const input = inputRef.current;
      const tokenText = `{${token}}`;
      if (input) {
        const start = input.selectionStart ?? templatePattern.length;
        const end = input.selectionEnd ?? templatePattern.length;
        const newValue =
          templatePattern.slice(0, start) +
          tokenText +
          templatePattern.slice(end);
        setTemplatePattern(newValue);
        requestAnimationFrame(() => {
          const newPos = start + tokenText.length;
          input.setSelectionRange(newPos, newPos);
          input.focus();
        });
      } else {
        setTemplatePattern(templatePattern + tokenText);
      }
    },
    [templatePattern, setTemplatePattern]
  );

  const handleSelectCopyDest = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Select Destination Folder for Copies",
    });
    if (selected) {
      setCopyDestination(selected);
    }
  };

  const handleExecute = async () => {
    // Validate copy destination before starting
    if (renameMode === "copy" && !copyDestination) {
      setError("Please select a destination folder for copies.");
      return;
    }

    try {
      setIsRenaming(true);
      setError(null);
      setStatusMessage(null);
      setCompletedPlan(null);

      // Step 0: Check rename balance
      if (isAuthenticated && user) {
        try {
          // Sync any offline usage first
          const pendingOffline = getOfflineUsage();
          if (pendingOffline > 0) {
            await recordUsage(user.id, pendingOffline, `offline_sync_${Date.now()}`);
            clearOfflineUsage();
          }
          const balance = await getRenameBalance(user.id);
          setRenameBalance(balance);
          if (balance < targetPhotos.length) {
            setShowPayment(true);
            setIsRenaming(false);
            return;
          }
        } catch {
          // Offline grace: allow up to 50 renames using cached balance
          const cachedBalance = renameBalance;
          if (cachedBalance < targetPhotos.length) {
            setError(
              `Offline mode: you have ~${cachedBalance} cached renames remaining but need ${targetPhotos.length}.`
            );
            setIsRenaming(false);
            return;
          }
        }
      }

      // Step 1: Auto-rotate if enabled (non-fatal — don't block rename)
      if (autoRotate) {
        try {
          setStatusMessage("Auto-rotating photos (EXIF)...");
          const filePaths = targetPhotos.map((p) => p.file_path);
          await fixOrientation(filePaths);
        } catch (rotateErr) {
          console.warn("[RenamePreview] EXIF auto-rotate failed (non-fatal):", rotateErr);
        }

        // AI-detected rotation for photos without EXIF orientation data
        const aiRotations: [string, number][] = targetPhotos
          .filter((p) => p.ai_rotation && p.ai_rotation > 0)
          .map((p) => [p.file_path, p.ai_rotation!]);
        if (aiRotations.length > 0) {
          try {
            setStatusMessage(`AI-rotating ${aiRotations.length} photos...`);
            await rotateImagesBatch(aiRotations);
          } catch (rotateErr) {
            console.warn("[RenamePreview] AI rotation failed (non-fatal):", rotateErr);
          }
        }
      }

      // Step 2: Generate and execute rename/copy plan
      // Re-read photos from store to get latest AI-enriched data
      const latestPhotos = usePhotoStore.getState().photos;
      const latestTargetPhotos =
        selectedPhotos.size > 0
          ? latestPhotos.filter((p) => selectedPhotos.has(p.file_path))
          : latestPhotos;

      setStatusMessage(renameMode === "copy" ? "Copying photos..." : "Renaming photos...");

      let plan;
      if (renameMode === "copy") {
        plan = await generateCopyPlan(
          latestTargetPhotos,
          templatePattern,
          copyDestination
        );
      } else {
        plan = await generateRenamePlan(latestTargetPhotos, templatePattern);
      }
      console.log("[RenamePreview] plan generated:", plan.entries.length, "entries. First entry:", JSON.stringify(plan.entries[0]));

      const result = await executeRenamePlan(plan);
      console.log("[RenamePreview] executeRenamePlan result:", result.entries.length, "entries. Statuses:", JSON.stringify(result.entries.slice(0, 3).map(e => ({ name: e.original_name, status: e.status }))));
      setCompletedPlan(result);
      setRenamePlan(result);
      setUndoAvailable(await canUndo());
      setStatusMessage(null);

      // Record usage
      const successCount = result.entries.filter(
        (e: { status: string | object }) => e.status === "Completed"
      ).length;
      if (successCount > 0) {
        if (isAuthenticated && user) {
          try {
            const sessionId = `rename_${Date.now()}`;
            await recordUsage(user.id, successCount, sessionId);
            const newBalance = await getRenameBalance(user.id);
            setRenameBalance(newBalance);
          } catch {
            // Offline: track locally, deduct from cached balance
            addOfflineUsage(successCount);
            setRenameBalance(Math.max(0, renameBalance - successCount));
          }
        } else {
          // Guest mode: deduct from local balance
          setRenameBalance(Math.max(0, renameBalance - successCount));
        }
      }
    } catch (err) {
      console.error("[RenamePreview] execute error:", err);
      const errorMsg = String(err);
      setError(errorMsg);
      setStatusMessage(null);
      // Scroll to top so error is visible
      window.scrollTo({ top: 0, behavior: "smooth" });
    } finally {
      setIsRenaming(false);
    }
  };

  const handleUndo = async () => {
    try {
      setError(null);
      await undoLastRename();
      setCompletedPlan(null);
      setRenamePlan(null);
      setUndoAvailable(false);
      // Re-show AI description banner so user can regenerate if needed
      if (geminiEndpoint) {
        usePhotoStore.getState().setAiReady(true);
      }
    } catch (err) {
      setError(String(err));
    }
  };

  const handleBack = () => {
    setRenamePlan(null);
    setCompletedPlan(null);
    setError(null);
    setStatusMessage(null);
    setCurrentView("grid");
  };

  const handleNewRename = () => {
    setCompletedPlan(null);
    setError(null);
    setStatusMessage(null);
    // Re-show AI description banner so user can regenerate if needed
    if (geminiEndpoint) {
      usePhotoStore.getState().setAiReady(true);
    }
  };

  if (photos.length === 0) {
    return (
      <div className="flex items-center justify-center h-64 text-gray-500 dark:text-gray-400">
        Load photos first to preview renames
      </div>
    );
  }

  // ===== RESULTS VIEW — shown after execution completes =====
  if (completedPlan) {
    const successEntries = completedPlan.entries.filter(e => e.status === "Completed");
    const failedEntries = completedPlan.entries.filter(e => typeof e.status === "object" && "Failed" in e.status);
    const isCopy = completedPlan.is_copy;
    const action = isCopy ? "copied" : "renamed";

    return (
      <div className="flex-1 px-6 py-4 overflow-y-auto">
        {/* Results header */}
        <div className="flex items-center gap-3 mb-4">
          <h2 className="text-lg font-semibold text-gray-800 dark:text-gray-100">
            Results
          </h2>
        </div>

        {/* Summary banner */}
        {successEntries.length > 0 && (
          <div className="mb-4 p-4 bg-green-50 dark:bg-green-900/30 border border-green-200 dark:border-green-800 rounded-lg">
            <p className="text-sm font-medium text-green-800 dark:text-green-200">
              Successfully {action} {successEntries.length} photo{successEntries.length !== 1 ? "s" : ""}
              {isCopy && copyDestination && (
                <span className="font-normal"> to {copyDestination}</span>
              )}
            </p>
          </div>
        )}

        {failedEntries.length > 0 && (
          <div className="mb-4 p-4 bg-red-50 dark:bg-red-900/30 border border-red-200 dark:border-red-800 rounded-lg">
            <p className="text-sm font-medium text-red-800 dark:text-red-200">
              {failedEntries.length} photo{failedEntries.length !== 1 ? "s" : ""} failed to {isCopy ? "copy" : "rename"}
            </p>
          </div>
        )}

        {successEntries.length === 0 && failedEntries.length === 0 && (
          <div className="mb-4 p-4 bg-amber-50 dark:bg-amber-900/30 border border-amber-200 dark:border-amber-800 rounded-lg">
            <p className="text-sm font-medium text-amber-800 dark:text-amber-200">
              No files were {action}. All entries may have been skipped.
            </p>
          </div>
        )}

        {/* Successful renames list */}
        {successEntries.length > 0 && (
          <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg overflow-hidden mb-4">
            <div className="px-4 py-3 border-b border-gray-200 dark:border-gray-700">
              <h3 className="text-sm font-semibold text-green-700 dark:text-green-300">
                Successful ({successEntries.length})
              </h3>
            </div>
            <div className="grid grid-cols-[1fr_auto_1fr] gap-0 bg-gray-50 dark:bg-gray-700 px-4 py-2 border-b border-gray-200 dark:border-gray-600 text-xs font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide">
              <span>Original</span>
              <span className="px-4">→</span>
              <span>New Name</span>
            </div>
            <div className="max-h-80 overflow-y-auto">
              {successEntries.map((entry, index) => (
                <div
                  key={entry.original_path}
                  className={`grid grid-cols-[1fr_auto_1fr] gap-0 px-4 py-2 border-b border-gray-100 dark:border-gray-700 text-sm ${
                    index % 2 === 0
                      ? "bg-white dark:bg-gray-800"
                      : "bg-gray-50/50 dark:bg-gray-800/50"
                  }`}
                >
                  <span className="font-mono text-gray-600 dark:text-gray-400 truncate" title={entry.original_name}>
                    {entry.original_name}
                  </span>
                  <span className="px-4 text-gray-400 dark:text-gray-500">→</span>
                  <span className="font-mono text-green-700 dark:text-green-400 font-medium truncate" title={entry.new_name}>
                    {entry.new_name}
                  </span>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Failed renames list */}
        {failedEntries.length > 0 && (
          <div className="bg-white dark:bg-gray-800 border border-red-200 dark:border-red-700 rounded-lg overflow-hidden mb-4">
            <div className="px-4 py-3 border-b border-red-200 dark:border-red-700">
              <h3 className="text-sm font-semibold text-red-700 dark:text-red-300">
                Failed ({failedEntries.length})
              </h3>
            </div>
            <div className="max-h-60 overflow-y-auto">
              {failedEntries.map((entry, index) => {
                const reason = typeof entry.status === "object" && "Failed" in entry.status
                  ? entry.status.Failed
                  : "Unknown error";
                return (
                  <div
                    key={entry.original_path}
                    className={`px-4 py-2 border-b border-red-100 dark:border-red-900 text-sm ${
                      index % 2 === 0
                        ? "bg-white dark:bg-gray-800"
                        : "bg-red-50/30 dark:bg-red-900/10"
                    }`}
                  >
                    <span className="font-mono text-gray-700 dark:text-gray-300">{entry.original_name}</span>
                    <span className="text-red-600 dark:text-red-400 text-xs ml-2">— {reason}</span>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Action buttons */}
        <div className="flex items-center justify-between">
          <button
            onClick={handleBack}
            className="px-4 py-2 text-sm font-medium text-gray-700 dark:text-gray-300 border border-gray-300 dark:border-gray-600 rounded-md hover:bg-gray-50 dark:hover:bg-gray-700 transition-colors"
          >
            Back to Photos
          </button>
          <div className="flex gap-2">
            {undoAvailable && (
              <button
                onClick={handleUndo}
                className="px-4 py-2 text-sm font-medium text-orange-600 border border-orange-300 rounded-md hover:bg-orange-50 dark:hover:bg-orange-900/30"
              >
                Undo
              </button>
            )}
            <button
              onClick={handleNewRename}
              className="px-4 py-2 text-sm font-medium text-blue-600 border border-blue-300 rounded-md hover:bg-blue-50 dark:hover:bg-blue-900/30"
            >
              Rename More
            </button>
          </div>
        </div>
      </div>
    );
  }

  // ===== EDITING VIEW — template, options, preview, execute button =====
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      {/* Scrollable content */}
      <div className="flex-1 overflow-y-auto px-6 py-4">
      {/* Header with back button */}
      <div className="flex items-center justify-between mb-4">
        <div className="flex items-center gap-3">
          <button
            onClick={handleBack}
            className="p-2 text-gray-500 hover:text-gray-700 dark:text-gray-400 dark:hover:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-700 rounded-md transition-colors"
            title="Back to photos"
          >
            <svg
              className="w-5 h-5"
              fill="none"
              stroke="currentColor"
              viewBox="0 0 24 24"
            >
              <path
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeWidth={2}
                d="M15 19l-7-7 7-7"
              />
            </svg>
          </button>
          <h2 className="text-lg font-semibold text-gray-800 dark:text-gray-100">
            Preview & Rename
          </h2>
          <span className="text-sm text-gray-500 dark:text-gray-400">
            ({targetPhotos.length} photo{targetPhotos.length !== 1 ? "s" : ""})
          </span>
        </div>
      </div>

      {/* Error display — at top so it's always visible */}
      {error && (
        <div className="mb-4 p-3 bg-red-50 dark:bg-red-900/30 border border-red-200 dark:border-red-800 rounded-md text-sm text-red-700 dark:text-red-300">
          {error}
        </div>
      )}

      {/* Status message during execution */}
      {statusMessage && (
        <div className="mb-4 px-4 py-2 bg-blue-50 dark:bg-blue-900/30 border border-blue-200 dark:border-blue-800 rounded-lg flex items-center gap-2">
          <div className="w-4 h-4 border-2 border-blue-500 border-t-transparent rounded-full animate-spin" />
          <span className="text-sm text-blue-700 dark:text-blue-300">
            {statusMessage}
          </span>
        </div>
      )}

      {/* Template editor section */}
      <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg p-4 mb-4">
        <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300 mb-3">
          Naming Template
        </h3>
        <input
          ref={inputRef}
          type="text"
          value={templatePattern}
          onChange={(e) => setTemplatePattern(e.target.value)}
          className="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-md text-sm font-mono bg-white dark:bg-gray-900 text-gray-900 dark:text-gray-100 focus:outline-none focus:ring-2 focus:ring-blue-500 focus:border-blue-500"
          placeholder="{date}_{location}_{description}.{ext}"
        />
        <TokenPicker onInsertToken={insertTokenAtCursor} />
      </div>

      {/* AI descriptions banner — only shown when ready and template uses {description} */}
      {aiReady && !enrichmentStatus && (
        <div className="mb-4 px-4 py-3 bg-purple-50 dark:bg-purple-900/30 border border-purple-200 dark:border-purple-800 rounded-lg flex items-center justify-between">
          <div>
            <p className="text-sm font-medium text-purple-800 dark:text-purple-200">
              Generate AI descriptions for better filenames?
            </p>
            <p className="text-xs text-purple-600 dark:text-purple-400 mt-0.5">
              Photos will be sent to Google Gemini for analysis. This enables the {"{description}"} token.
            </p>
            {import.meta.env.DEV && (
              <p className="text-xs text-purple-500 dark:text-purple-500 mt-0.5">
                Est. cost: {costSummary(targetPhotos.filter(p => !p.ai_description).length)}
              </p>
            )}
          </div>
          <div className="flex gap-2 ml-4 shrink-0">
            <button
              onClick={() => usePhotoStore.getState().setAiReady(false)}
              className="px-3 py-1.5 text-sm text-purple-700 dark:text-purple-300 border border-purple-300 dark:border-purple-600 rounded-md hover:bg-purple-100 dark:hover:bg-purple-800"
            >
              Skip
            </button>
            <button
              onClick={generateAiDescriptions}
              className="px-4 py-1.5 text-sm font-medium text-white bg-purple-600 rounded-md hover:bg-purple-700 transition-colors"
            >
              Generate ({targetPhotos.length} photos)
            </button>
          </div>
        </div>
      )}

      {/* Enrichment status */}
      {enrichmentStatus && (
        <div className="mb-4 px-4 py-2 bg-blue-50 dark:bg-blue-900/30 border border-blue-200 dark:border-blue-800 rounded-lg flex items-center justify-between">
          <div className="flex items-center gap-2">
            <div className="w-4 h-4 border-2 border-blue-500 border-t-transparent rounded-full animate-spin" />
            <span className="text-sm text-blue-700 dark:text-blue-300">
              {enrichmentStatus}
            </span>
          </div>
          {aiGenerating && (
            <button
              onClick={cancelAiDescriptions}
              className="px-3 py-1 text-xs font-medium text-red-600 border border-red-300 rounded-md hover:bg-red-50 dark:text-red-400 dark:border-red-600 dark:hover:bg-red-900/30 transition-colors"
            >
              Stop
            </button>
          )}
        </div>
      )}

      {/* Gemini cost tracker (dev only) */}
      {import.meta.env.DEV && aiPhotosProcessed > 0 && !enrichmentStatus && (
        <div className="mb-4 px-4 py-2 bg-amber-50 dark:bg-amber-900/20 border border-amber-200 dark:border-amber-800 rounded-lg flex items-center justify-between">
          <span className="text-xs text-amber-700 dark:text-amber-300">
            Gemini API cost this session: {formatCost(aiCostEstimate)} ({aiPhotosProcessed} photo{aiPhotosProcessed !== 1 ? "s" : ""} captioned)
          </span>
        </div>
      )}

      {/* Face scanning banner */}
      {!isDetecting && detectedFaces.length === 0 && (
        <div className="mb-4 bg-indigo-50 dark:bg-indigo-900/30 border border-indigo-200 dark:border-indigo-800 rounded-lg">
          <div className="px-4 py-3 flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-indigo-800 dark:text-indigo-200">
                {faces.length > 0
                  ? `Face Library: ${faces.length} face${faces.length !== 1 ? "s" : ""} saved`
                  : "Scan photos to detect and name faces"}
              </p>
              <p className="text-xs text-indigo-600 dark:text-indigo-400 mt-0.5">
                {faces.length > 0
                  ? "Scan again to find new faces, or use {people} in your template."
                  : "Enable the {people} token by building a face library from your photos."}
              </p>
            </div>
            <div className="flex items-center gap-2 ml-4 shrink-0">
              <button
                onClick={() => setShowFacePhotoSelector(!showFacePhotoSelector)}
                className="px-3 py-1.5 text-xs text-indigo-700 dark:text-indigo-300 border border-indigo-300 dark:border-indigo-600 rounded-md hover:bg-indigo-100 dark:hover:bg-indigo-800 transition-colors"
              >
                {faceScanSelection.size > 0
                  ? `${faceScanSelection.size} selected`
                  : "Select Photos"}
              </button>
              <button
                onClick={handleScanForFaces}
                disabled={!geminiEndpoint}
                className="px-4 py-1.5 text-sm font-medium text-white bg-indigo-600 rounded-md hover:bg-indigo-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
              >
                {faces.length > 0 ? "Scan for New Faces" : `Scan ${faceScanSelection.size > 0 ? faceScanSelection.size : "All " + photos.length} Photos`}
              </button>
            </div>
          </div>

          {/* Face library thumbnails */}
          {faces.length > 0 && (
            <div className="px-4 pb-2 border-t border-indigo-200 dark:border-indigo-700 pt-2">
              <div className="flex gap-3 overflow-x-auto pb-1">
                {faces.map((face) => (
                  <div key={face.id} className="flex flex-col items-center shrink-0">
                    <img
                      src={face.data_url}
                      alt={face.name}
                      className="w-10 h-10 rounded-full object-cover border-2 border-indigo-300 dark:border-indigo-600"
                    />
                    <span className="text-[10px] text-indigo-700 dark:text-indigo-300 mt-0.5 max-w-[48px] truncate">
                      {face.name}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Photo selector strip */}
          {showFacePhotoSelector && (
            <div className="px-4 pb-3 border-t border-indigo-200 dark:border-indigo-700 pt-2">
              <div className="flex items-center justify-between mb-2">
                <span className="text-xs text-indigo-600 dark:text-indigo-400">
                  Click photos to select which ones to scan for faces
                  {faceScanSelection.size > 0 && (
                    <> — {faceScanSelection.size} of {photos.length} selected</>
                  )}
                </span>
                <div className="flex gap-2">
                  <button
                    onClick={() => setFaceScanSelection(new Set(photos.map((p) => p.file_path)))}
                    className="text-xs text-indigo-600 hover:text-indigo-800 dark:text-indigo-400 dark:hover:text-indigo-200"
                  >
                    Select All
                  </button>
                  <button
                    onClick={() => setFaceScanSelection(new Set())}
                    className="text-xs text-indigo-600 hover:text-indigo-800 dark:text-indigo-400 dark:hover:text-indigo-200"
                  >
                    Clear
                  </button>
                </div>
              </div>
              <div className="flex gap-1.5 overflow-x-auto pb-1">
                {photos.map((photo) => {
                  const isSelected = faceScanSelection.has(photo.file_path);
                  return (
                    <button
                      key={photo.file_path}
                      onClick={() => toggleFaceScanPhoto(photo.file_path)}
                      className={`shrink-0 w-14 h-14 rounded-md overflow-hidden border-2 transition-all ${
                        isSelected
                          ? "border-indigo-500 ring-1 ring-indigo-400 opacity-100"
                          : "border-transparent opacity-60 hover:opacity-90"
                      }`}
                      title={photo.file_name}
                    >
                      {photo.thumbnail_path ? (
                        <img
                          src={photo.thumbnail_path}
                          alt={photo.file_name}
                          className="w-full h-full object-cover"
                        />
                      ) : (
                        <div className="w-full h-full bg-gray-200 dark:bg-gray-700 flex items-center justify-center text-xs text-gray-500">
                          ?
                        </div>
                      )}
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}

      {/* Face scanning progress */}
      {isDetecting && (
        <div className="mb-4 px-4 py-3 bg-indigo-50 dark:bg-indigo-900/30 border border-indigo-200 dark:border-indigo-800 rounded-lg">
          <div className="flex items-center gap-2 mb-2">
            <div className="w-4 h-4 border-2 border-indigo-500 border-t-transparent rounded-full animate-spin" />
            <span className="text-sm text-indigo-700 dark:text-indigo-300">
              {faceScanProgress
                ? `Scanning photo ${faceScanProgress.current} of ${faceScanProgress.total}...`
                : "Preparing face scan..."}
            </span>
          </div>
          {faceScanProgress && (
            <div className="w-full bg-indigo-200 dark:bg-indigo-800 rounded-full h-1.5">
              <div
                className="bg-indigo-600 h-1.5 rounded-full transition-all duration-300"
                style={{ width: `${(faceScanProgress.current / faceScanProgress.total) * 100}%` }}
              />
            </div>
          )}
        </div>
      )}

      {/* Face error */}
      {faceError && (
        <div className="mb-4 p-3 bg-red-50 dark:bg-red-900/30 border border-red-200 dark:border-red-800 rounded-md text-sm text-red-700 dark:text-red-300">
          {faceError}
        </div>
      )}

      {/* Detected faces wizard */}
      {detectedFaces.length > 0 && (
        <div className="mb-4 bg-white dark:bg-gray-800 border border-indigo-200 dark:border-indigo-700 rounded-lg p-4">
          <div className="flex items-center justify-between mb-3">
            <h3 className="text-sm font-semibold text-indigo-700 dark:text-indigo-300">
              Detected Faces ({detectedFaces.length}) — Name the ones you want to keep
            </h3>
            <button
              onClick={() => setDetectedFaces([])}
              className="text-xs text-gray-500 hover:text-gray-700 dark:text-gray-400 dark:hover:text-gray-200"
            >
              Dismiss All
            </button>
          </div>
          <div className="grid grid-cols-5 gap-3">
            {detectedFaces.map((face) => (
              <div
                key={face.id}
                className="border border-indigo-100 dark:border-indigo-800 rounded-lg p-2 flex flex-col items-center gap-1.5"
              >
                <img
                  src={face.data_url}
                  alt="Detected face"
                  className="w-20 h-20 rounded-full object-cover border-2 border-indigo-100 dark:border-indigo-800"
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

      {/* Options: Mode + Auto-rotate */}
      <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg p-4 mb-4">
        <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300 mb-3">
          Options
        </h3>

        {/* Rename mode */}
        <div className="flex gap-6 mb-3">
          <label className="flex items-start gap-2 cursor-pointer">
            <input
              type="radio"
              name="renameMode"
              value="rename"
              checked={renameMode === "rename"}
              onChange={() => setRenameMode("rename")}
              className="mt-1 text-blue-600"
            />
            <div>
              <span className="text-sm font-medium text-gray-700 dark:text-gray-300">
                Rename in place
              </span>
              <p className="text-xs text-gray-500 dark:text-gray-400">
                Modify original filenames (can undo)
              </p>
            </div>
          </label>
          <label className="flex items-start gap-2 cursor-pointer">
            <input
              type="radio"
              name="renameMode"
              value="copy"
              checked={renameMode === "copy"}
              onChange={() => setRenameMode("copy")}
              className="mt-1 text-blue-600"
            />
            <div>
              <span className="text-sm font-medium text-gray-700 dark:text-gray-300">
                Copy with new names
              </span>
              <p className="text-xs text-gray-500 dark:text-gray-400">
                Keep originals, save copies to a new folder
              </p>
            </div>
          </label>
        </div>

        {/* Copy destination picker */}
        {renameMode === "copy" && (
          <div className="mb-3 flex items-center gap-2">
            <input
              type="text"
              value={copyDestination}
              readOnly
              className={`flex-1 px-3 py-2 border rounded-md text-sm bg-gray-50 dark:bg-gray-900 text-gray-700 dark:text-gray-300 ${
                !copyDestination
                  ? "border-red-300 dark:border-red-600"
                  : "border-gray-300 dark:border-gray-600"
              }`}
              placeholder="Select destination folder..."
            />
            <button
              onClick={handleSelectCopyDest}
              className="px-3 py-2 text-sm font-medium text-blue-600 border border-blue-300 rounded-md hover:bg-blue-50 dark:hover:bg-blue-900/30"
            >
              Browse...
            </button>
          </div>
        )}

        {/* Auto-rotate checkbox */}
        <div className="border-t border-gray-200 dark:border-gray-700 pt-3">
          <label className="flex items-center gap-2 cursor-pointer">
            <input
              type="checkbox"
              checked={autoRotate}
              onChange={(e) => setAutoRotate(e.target.checked)}
              className="text-blue-600 rounded"
            />
            <div>
              <span className="text-sm font-medium text-gray-700 dark:text-gray-300">
                Auto-rotate photos
              </span>
              <span className="text-xs text-gray-500 dark:text-gray-400 ml-2">
                Fix orientation using EXIF data and AI detection
              </span>
            </div>
          </label>
        </div>
      </div>

      {/* Preview — all entries in scrollable list */}
      <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg overflow-hidden mb-4">
        <div className="px-4 py-3 border-b border-gray-200 dark:border-gray-700">
          <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300">
            Preview
            <span className="text-xs font-normal text-gray-500 dark:text-gray-400 ml-2">
              ({targetPhotos.length} photo{targetPhotos.length !== 1 ? "s" : ""})
            </span>
          </h3>
        </div>
        <div className="grid grid-cols-[1fr_auto_1fr] gap-0 bg-gray-50 dark:bg-gray-700 px-4 py-2 border-b border-gray-200 dark:border-gray-600 text-xs font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide">
          <span>Original</span>
          <span className="px-4">→</span>
          <span>New Name</span>
        </div>
        <div className="max-h-96 overflow-y-auto">
          {previewEntries.map((entry, index) => {
            const hasChanged = entry.originalName !== entry.newName;
            return (
              <div
                key={entry.filePath}
                className={`grid grid-cols-[1fr_auto_1fr] gap-0 px-4 py-2.5 border-b border-gray-100 dark:border-gray-700 text-sm ${
                  index % 2 === 0
                    ? "bg-white dark:bg-gray-800"
                    : "bg-gray-50/50 dark:bg-gray-800/50"
                }`}
              >
                <span
                  className="font-mono text-gray-600 dark:text-gray-400 truncate"
                  title={entry.originalName}
                >
                  {entry.originalName}
                </span>
                <span className="px-4 text-gray-400 dark:text-gray-500">→</span>
                <span
                  className={`font-mono truncate ${
                    hasChanged
                      ? "text-blue-700 dark:text-blue-400 font-medium"
                      : "text-gray-400 dark:text-gray-500"
                  }`}
                  title={entry.newName}
                >
                  {entry.newName}
                </span>
              </div>
            );
          })}
        </div>
      </div>

      </div>{/* end scrollable content */}

      {/* Action buttons — always visible at bottom */}
      <div className="shrink-0 bg-white dark:bg-gray-900 border-t border-gray-200 dark:border-gray-700 px-6 py-3 flex items-center justify-between">
        <button
          onClick={handleBack}
          className="px-4 py-2 text-sm font-medium text-gray-700 dark:text-gray-300 border border-gray-300 dark:border-gray-600 rounded-md hover:bg-gray-50 dark:hover:bg-gray-700 transition-colors"
        >
          Back to Photos
        </button>

        <button
          onClick={handleExecute}
          disabled={isRenaming || targetPhotos.length === 0 || (renameMode === "copy" && !copyDestination)}
          className="px-6 py-2 text-sm font-medium text-white bg-green-600 rounded-md hover:bg-green-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
        >
          {isRenaming
            ? renameMode === "copy"
              ? "Copying..."
              : "Renaming..."
            : renameMode === "copy"
              ? `Copy ${targetPhotos.length} Photos`
              : `Rename ${targetPhotos.length} Photos`}
        </button>
      </div>

      {/* Payment overlay */}
      {showPayment && (
        <PaymentOverlay
          onClose={async () => {
            setShowPayment(false);
            // Refresh balance after payment dialog closes
            if (isAuthenticated && user) {
              try {
                const newBalance = await getRenameBalance(user.id);
                setRenameBalance(newBalance);
              } catch {}
            }
          }}
          photosToRename={targetPhotos.length}
        />
      )}
    </div>
  );
}
