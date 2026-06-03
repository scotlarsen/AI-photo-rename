import { useState, useRef, useCallback } from "react";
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
} from "../../lib/tauri-commands";
import { formatCost, costSummary } from "../../lib/gemini-cost";
import { useAuthStore, addOfflineUsage, getOfflineUsage, clearOfflineUsage } from "../../stores/authStore";
import { getRenameBalance, recordUsage } from "../../lib/supabase";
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

  const { renameMode, setRenameMode, copyDestination, setCopyDestination, autoRotate, setAutoRotate, geminiEndpoint, thumbnailSize, setThumbnailSize } =
    useSettingsStore();

  // Map the user's thumbnail-size setting to concrete Tailwind sizes for
  // both the image and its column. Column is slightly wider than the image
  // to leave breathing room next to the original filename.
  const thumbSizes = {
    small: { img: "w-12 h-12", col: "w-16" },
    medium: { img: "w-20 h-20", col: "w-24" },
    large: { img: "w-32 h-32", col: "w-36" },
    xlarge: { img: "w-48 h-48", col: "w-52" },
  } as const;
  const thumbCls = thumbSizes[thumbnailSize];
  const { user, isAuthenticated, renameBalance, setRenameBalance } = useAuthStore();
  const { aiReady, enrichmentStatus, aiGenerating, aiCostEstimate, aiPhotosProcessed, transientlyFailedPaths } = usePhotoStore();
  const { generateAiDescriptions, cancelAiDescriptions } = usePhotos();

  const [undoAvailable, setUndoAvailable] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [completedPlan, setCompletedPlan] = useState<RenamePlan | null>(null);
  // User overrides for individual file new names (filePath -> custom name)
  const [nameOverrides, setNameOverrides] = useState<Record<string, string>>({});
  const [editingPath, setEditingPath] = useState<string | null>(null);
  const [showPayment, setShowPayment] = useState(false);
  // Banner shown above the preview after a successful rename. Cleared when
  // the user starts editing (template change, label change, etc.) so the
  // success state doesn't linger over a stale preview.
  const [recentRenameBanner, setRecentRenameBanner] = useState<{
    isCopy: boolean;
    successCount: number;
    failedCount: number;
    destination: string | null;
  } | null>(null);
  // Snapshot of the previewed new-names at the moment the last rename
  // executed. We use it to decide whether the Rename button stays disabled:
  // if every photo's current rendered target matches the name it was last
  // renamed to, there's nothing to do.
  const [lastRenamedNames, setLastRenamedNames] = useState<Record<string, string>>({});
  const inputRef = useRef<HTMLInputElement>(null);

  // Determine which photos will be renamed (selected or all)
  const targetPhotos =
    selectedPhotos.size > 0
      ? photos.filter((p) => selectedPhotos.has(p.file_path))
      : photos;

  // Generate preview entries using client-side template engine
  const previewEntries = targetPhotos.map((photo, index) => ({
    originalName: photo.file_name,
    newName: nameOverrides[photo.file_path] || renderTemplate(templatePattern, photo, index + 1),
    filePath: photo.file_path,
    thumbnailPath: photo.thumbnail_path,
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

  const handleRegenerate = async () => {
    // Each Gemini call costs real money, so re-Generate is paywalled the
    // same way an initial rename is. We deduct from the renames balance
    // before kicking off the captioning so a user can't bypass it by
    // closing the dialog mid-run.
    const count = targetPhotos.length;
    if (count === 0) return;

    const confirmed = window.confirm(
      `Re-generate AI descriptions for ${count} photo${count === 1 ? "" : "s"}? ` +
        `This will overwrite existing descriptions and decrement your remaining-renames counter by ${count}.`,
    );
    if (!confirmed) return;

    // Balance check (same flow as handleExecute)
    if (isAuthenticated && user) {
      try {
        const balance = await getRenameBalance(user.id);
        setRenameBalance(balance);
        if (balance < count) {
          setShowPayment(true);
          return;
        }
      } catch {
        if (renameBalance < count) {
          setError(
            `Offline mode: you have ~${renameBalance} cached renames remaining but need ${count}.`,
          );
          return;
        }
      }
    } else if (renameBalance < count) {
      setShowPayment(true);
      return;
    }

    // Clear existing descriptions so generateAiDescriptions doesn't filter
    // them out (it skips photos that already have ai_description).
    const updatePhoto = usePhotoStore.getState().updatePhoto;
    for (const photo of targetPhotos) {
      updatePhoto(photo.file_path, { ai_description: null });
    }

    // Deduct balance — record on the server when authed, else track
    // locally and decrement the cached value.
    if (isAuthenticated && user) {
      try {
        await recordUsage(user.id, count, `regenerate_${Date.now()}`);
        const newBalance = await getRenameBalance(user.id);
        setRenameBalance(newBalance);
      } catch {
        addOfflineUsage(count);
        setRenameBalance(Math.max(0, renameBalance - count));
      }
    } else {
      setRenameBalance(Math.max(0, renameBalance - count));
    }

    // Re-read photos so generateAiDescriptions sees the cleared descriptions
    const fresh = usePhotoStore.getState().photos.filter((p) =>
      targetPhotos.some((t) => t.file_path === p.file_path),
    );
    void generateAiDescriptions(fresh);
  };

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

    // Implicitly dismiss the AI-description banner — if the user is clicking
    // Rename, they've decided to proceed with whatever state they have.
    usePhotoStore.getState().setAiReady(false);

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
      // Apply user name overrides to the plan
      if (Object.keys(nameOverrides).length > 0) {
        for (const entry of plan.entries) {
          const overrideName = nameOverrides[entry.original_path];
          if (overrideName) {
            entry.new_name = overrideName;
            // Also update new_path — replace the filename portion while keeping the directory
            const pathParts = entry.new_path.replace(/\\/g, "/").split("/");
            pathParts[pathParts.length - 1] = overrideName;
            entry.new_path = pathParts.join("/");
          }
        }
      }
      console.log("[RenamePreview] plan generated:", plan.entries.length, "entries. First entry:", JSON.stringify(plan.entries[0]));

      const result = await executeRenamePlan(plan);
      console.log("[RenamePreview] executeRenamePlan result:", result.entries.length, "entries. Statuses:", JSON.stringify(result.entries.slice(0, 3).map(e => ({ name: e.original_name, status: e.status }))));
      setCompletedPlan(result);
      setRenamePlan(result);
      setUndoAvailable(await canUndo());
      setStatusMessage(null);

      // Reflect the on-disk rename in the in-memory photo store. Without
      // this, the preview keeps showing the *old* file_path and the user
      // can't run a second rename — the plan would target non-existent
      // files. We only update entries that actually succeeded.
      const successfulEntries = result.entries.filter(
        (e: { status: string | object }) => e.status === "Completed"
      );
      const renamedNamesByNewPath: Record<string, string> = {};
      if (!result.is_copy) {
        const updatePhoto = usePhotoStore.getState().updatePhoto;
        for (const entry of successfulEntries) {
          updatePhoto(entry.original_path, {
            file_path: entry.new_path,
            file_name: entry.new_name,
          });
          renamedNamesByNewPath[entry.new_path] = entry.new_name;
        }
        // Selection set keys file_path strings that just changed — rebuild it
        // so the same logical photos remain selected after the rename.
        const oldToNew = new Map(
          successfulEntries.map((e) => [e.original_path, e.new_path])
        );
        const oldSelection = usePhotoStore.getState().selectedPhotos;
        const newSelection = new Set<string>();
        for (const path of oldSelection) {
          newSelection.add(oldToNew.get(path) ?? path);
        }
        usePhotoStore.setState({ selectedPhotos: newSelection });
      } else {
        // Copy mode: source files untouched, no store update needed. But we
        // still want to disable the button until inputs change — track the
        // new names against the source paths.
        for (const entry of successfulEntries) {
          renamedNamesByNewPath[entry.original_path] = entry.new_name;
        }
      }
      // Snapshot what we just renamed to — used to decide whether the
      // Rename button is disabled (no changes since last rename) or
      // enabled (something the user changed warrants a re-rename).
      setLastRenamedNames(renamedNamesByNewPath);
      // Clear any pending name overrides — they were applied this round.
      setNameOverrides({});
      // Show inline success banner on the Preview view (instead of
      // switching to a separate Results view).
      setRecentRenameBanner({
        isCopy: result.is_copy,
        successCount: successfulEntries.length,
        failedCount: result.entries.length - successfulEntries.length,
        destination: result.is_copy ? copyDestination : null,
      });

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
      // Reverse the in-memory rename: each photo's file_path/file_name goes
      // back to what it was before we executed. Without this the preview
      // points at non-existent files.
      if (completedPlan && !completedPlan.is_copy) {
        const updatePhoto = usePhotoStore.getState().updatePhoto;
        const newToOld = new Map<string, string>();
        for (const entry of completedPlan.entries) {
          if (entry.status === "Completed") {
            updatePhoto(entry.new_path, {
              file_path: entry.original_path,
              file_name: entry.original_name,
            });
            newToOld.set(entry.new_path, entry.original_path);
          }
        }
        const oldSelection = usePhotoStore.getState().selectedPhotos;
        const reverted = new Set<string>();
        for (const path of oldSelection) {
          reverted.add(newToOld.get(path) ?? path);
        }
        usePhotoStore.setState({ selectedPhotos: reverted });
      }
      setCompletedPlan(null);
      setRenamePlan(null);
      setUndoAvailable(false);
      setLastRenamedNames({});
      setRecentRenameBanner(null);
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
    setRecentRenameBanner(null);
    setLastRenamedNames({});
    setCurrentView("grid");
  };

  if (photos.length === 0) {
    return (
      <div className="flex items-center justify-center h-64 text-gray-500 dark:text-gray-400">
        Load photos first to preview renames
      </div>
    );
  }

  // Decide whether the Rename button should be enabled. After a successful
  // rename, we stay on this view with the button visible but DISABLED — it
  // re-enables only when the user changes something that warrants a new
  // rename (template, face label propagating into detected_people,
  // rotation, manual name override, etc.). The signal we use is the
  // simplest possible: do the currently-previewed new names match what we
  // last renamed each file to? If yes, there's no work to do.
  const hasPendingChanges =
    Object.keys(lastRenamedNames).length === 0 ||
    previewEntries.some(
      (entry) => lastRenamedNames[entry.filePath] !== entry.newName,
    );

  // ===== EDITING VIEW — template, options, preview, execute button =====
  return (
    <div className="flex-1 flex flex-col overflow-hidden">
      {/* Vertical layout: top sections stay their natural size; the preview
          list grows to fill the remaining space. */}
      <div className="flex-1 flex flex-col overflow-hidden px-6 py-4">
      {/* Header with back button */}
      <div className="flex items-center justify-between mb-4">
        <div className="flex items-center gap-3">
          <button
            onClick={handleBack}
            className="p-2 text-gray-500 hover:text-gray-700 dark:text-gray-400 dark:hover:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-700 rounded-md transition-colors"
            title="Return to the photo grid view"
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

      {/* Success banner — appears after a successful rename. Stays until
          the user changes inputs enough to warrant another rename, at
          which point the bottom button re-enables. */}
      {recentRenameBanner && (
        <div className="mb-4 p-3 bg-green-50 dark:bg-green-900/30 border border-green-200 dark:border-green-800 rounded-md flex items-center justify-between gap-3">
          <div className="text-sm text-green-800 dark:text-green-200">
            <span className="font-medium">
              Successfully {recentRenameBanner.isCopy ? "copied" : "renamed"}{" "}
              {recentRenameBanner.successCount} photo
              {recentRenameBanner.successCount !== 1 ? "s" : ""}
            </span>
            {recentRenameBanner.isCopy && recentRenameBanner.destination && (
              <span className="text-green-700 dark:text-green-300">
                {" "}to {recentRenameBanner.destination}
              </span>
            )}
            {recentRenameBanner.failedCount > 0 && (
              <span className="text-amber-700 dark:text-amber-300">
                {" "}({recentRenameBanner.failedCount} failed)
              </span>
            )}
          </div>
          <button
            onClick={() => setRecentRenameBanner(null)}
            className="text-green-700 dark:text-green-300 hover:text-green-900 dark:hover:text-green-100 text-lg leading-none px-1"
            title="Dismiss"
          >
            ×
          </button>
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
          title="Enter your naming template using tokens like {date}, {description}, {people}"
        />
        <TokenPicker onInsertToken={insertTokenAtCursor} />
      </div>

      {/* AI tag banner — runs Gemini analysis that fills {description},
          reads back {people} from the face library, and detects rotation. */}
      {aiReady && !enrichmentStatus && (() => {
        const allCaptioned =
          targetPhotos.length > 0 &&
          targetPhotos.every((p) => !!p.ai_description);
        const isRegenerate = allCaptioned;
        return (
          <div className="mb-4 px-4 py-3 bg-purple-50 dark:bg-purple-900/30 border border-purple-200 dark:border-purple-800 rounded-lg flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-purple-800 dark:text-purple-200">
                {isRegenerate
                  ? "Re-analyze photos with AI?"
                  : "Analyze photos with AI to fill template tags?"}
              </p>
              <p className="text-xs text-purple-600 dark:text-purple-400 mt-0.5">
                {isRegenerate ? (
                  <>
                    Re-runs Google Gemini on every photo, overwriting existing{" "}
                    <code className="font-mono">{"{description}"}</code> and{" "}
                    <code className="font-mono">{"{people}"}</code> values and refreshing
                    AI-detected rotation. Decrements your remaining-renames counter by{" "}
                    {targetPhotos.length}.
                  </>
                ) : (
                  <>
                    Sends photos to Google Gemini to fill{" "}
                    <code className="font-mono">{"{description}"}</code>, look up{" "}
                    <code className="font-mono">{"{people}"}</code> from your labeled face
                    library, and detect rotation for Auto-rotate.
                  </>
                )}
              </p>
              {import.meta.env.DEV && (
                <p className="text-xs text-purple-500 dark:text-purple-500 mt-0.5">
                  Est. cost: {costSummary(isRegenerate ? targetPhotos.length : targetPhotos.filter(p => !p.ai_description).length)}
                </p>
              )}
            </div>
            <div className="flex gap-2 ml-4 shrink-0">
              <button
                onClick={() => usePhotoStore.getState().setAiReady(false)}
                className="px-3 py-1.5 text-sm text-purple-700 dark:text-purple-300 border border-purple-300 dark:border-purple-600 rounded-md hover:bg-purple-100 dark:hover:bg-purple-800"
                title="Skip AI analysis. {description}, {people}, and AI-detected rotation won't be available."
              >
                Skip
              </button>
              <button
                onClick={() => isRegenerate ? handleRegenerate() : generateAiDescriptions(targetPhotos)}
                className="px-4 py-1.5 text-sm font-medium text-white bg-purple-600 rounded-md hover:bg-purple-700 transition-colors"
                title={isRegenerate
                  ? "Re-run Gemini analysis — overwrites existing descriptions and people lookups, refreshes rotation detection, and uses additional renames from your balance"
                  : "Run Gemini on these photos to fill {description}, {people}, and AI-detected rotation"}
              >
                {isRegenerate
                  ? `re-Generate (${targetPhotos.length} photos)`
                  : `Generate (${targetPhotos.length} photos)`}
              </button>
            </div>
          </div>
        );
      })()}

      {/* Transient AI failures — upstream was overloaded, offer retry */}
      {transientlyFailedPaths.length > 0 && !enrichmentStatus && !aiGenerating && (
        <div className="mb-4 px-4 py-3 bg-amber-50 dark:bg-amber-900/30 border border-amber-300 dark:border-amber-700 rounded-lg flex items-center justify-between">
          <div>
            <p className="text-sm font-medium text-amber-900 dark:text-amber-100">
              {transientlyFailedPaths.length} photo{transientlyFailedPaths.length === 1 ? "" : "s"} couldn&apos;t be captioned — Google Gemini was overloaded.
            </p>
            <p className="text-xs text-amber-800 dark:text-amber-200 mt-0.5">
              The service usually recovers in a few minutes. Retry when ready, or skip and rename without AI descriptions for these files.
            </p>
          </div>
          <div className="flex gap-2 ml-4 shrink-0">
            <button
              onClick={() => usePhotoStore.getState().setTransientlyFailedPaths([])}
              className="px-3 py-1.5 text-sm text-amber-800 dark:text-amber-200 border border-amber-400 dark:border-amber-600 rounded-md hover:bg-amber-100 dark:hover:bg-amber-800"
              title="Skip these photos — rename will use filename fallback"
            >
              Skip
            </button>
            <button
              onClick={() => {
                const failed = new Set(usePhotoStore.getState().transientlyFailedPaths);
                const toRetry = photos.filter((p) => failed.has(p.file_path));
                // Clear BEFORE retrying so the list reflects only newly-failed files
                usePhotoStore.getState().setTransientlyFailedPaths([]);
                void generateAiDescriptions(toRetry);
              }}
              className="px-4 py-1.5 text-sm font-medium text-white bg-amber-600 rounded-md hover:bg-amber-700 transition-colors"
              title="Retry the failed photos"
            >
              Retry {transientlyFailedPaths.length}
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
              title="Stop generating AI descriptions for remaining photos"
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
              title="Choose a destination folder for renamed copies"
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
              title="Automatically fix photo orientation using EXIF data and AI detection"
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

      {/* Preview — fills the remaining vertical space; only the rows scroll */}
      <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg overflow-hidden mb-4 flex-1 min-h-0 flex flex-col">
        <div className="px-4 py-3 border-b border-gray-200 dark:border-gray-700 shrink-0 flex items-center justify-between gap-3">
          <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300">
            Preview
            <span className="text-xs font-normal text-gray-500 dark:text-gray-400 ml-2">
              ({targetPhotos.length} photo{targetPhotos.length !== 1 ? "s" : ""})
            </span>
          </h3>
          <div className="flex items-center gap-1 text-xs">
            <span className="text-gray-500 dark:text-gray-400 mr-1">Thumbnail:</span>
            {(
              [
                { id: "small", label: "S" },
                { id: "medium", label: "M" },
                { id: "large", label: "L" },
                { id: "xlarge", label: "XL" },
              ] as const
            ).map(({ id, label }) => (
              <button
                key={id}
                onClick={() => setThumbnailSize(id)}
                className={`px-2 py-0.5 rounded border text-xs font-medium transition-colors ${
                  thumbnailSize === id
                    ? "bg-blue-50 dark:bg-blue-900/40 border-blue-300 dark:border-blue-700 text-blue-700 dark:text-blue-300"
                    : "border-gray-300 dark:border-gray-600 text-gray-600 dark:text-gray-400 hover:bg-gray-50 dark:hover:bg-gray-700"
                }`}
                title={`Set thumbnail size to ${id}`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        <div className="grid grid-cols-[auto_1fr_auto_1fr] gap-0 bg-gray-50 dark:bg-gray-700 px-4 py-2 border-b border-gray-200 dark:border-gray-600 text-xs font-semibold text-gray-500 dark:text-gray-400 uppercase tracking-wide shrink-0">
          <span className={thumbCls.col}></span>
          <span>Original</span>
          <span className="px-4">→</span>
          <span>New Name</span>
        </div>
        <div className="flex-1 min-h-0 overflow-y-auto">
          {previewEntries.map((entry, index) => {
            const hasChanged = entry.originalName !== entry.newName;
            const isEditing = editingPath === entry.filePath;
            const isOverridden = !!nameOverrides[entry.filePath];
            return (
              <div
                key={entry.filePath}
                className={`grid grid-cols-[auto_1fr_auto_1fr] gap-0 px-4 py-1.5 border-b border-gray-100 dark:border-gray-700 text-sm items-center ${
                  index % 2 === 0
                    ? "bg-white dark:bg-gray-800"
                    : "bg-gray-50/50 dark:bg-gray-800/50"
                }`}
              >
                {/* Thumbnail — size from user's Display setting */}
                <div className={`${thumbCls.col} pr-3`}>
                  {entry.thumbnailPath ? (
                    <img
                      src={entry.thumbnailPath}
                      alt=""
                      className={`${thumbCls.img} rounded object-cover`}
                    />
                  ) : (
                    <div className={`${thumbCls.img} rounded bg-gray-200 dark:bg-gray-700`} />
                  )}
                </div>
                <span
                  className="font-mono text-gray-600 dark:text-gray-400 truncate"
                  title={entry.originalName}
                >
                  {entry.originalName}
                </span>
                <span className="px-4 text-gray-400 dark:text-gray-500">→</span>
                {/* Editable new name */}
                {isEditing ? (
                  <input
                    type="text"
                    defaultValue={entry.newName}
                    autoFocus
                    onBlur={(e) => {
                      const val = e.target.value.trim();
                      if (val && val !== renderTemplate(templatePattern, targetPhotos[index], index + 1)) {
                        setNameOverrides((prev) => ({ ...prev, [entry.filePath]: val }));
                      } else {
                        setNameOverrides((prev) => {
                          const next = { ...prev };
                          delete next[entry.filePath];
                          return next;
                        });
                      }
                      setEditingPath(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                      if (e.key === "Escape") setEditingPath(null);
                    }}
                    className="font-mono text-sm px-1 py-0.5 border border-blue-400 rounded bg-white dark:bg-gray-900 text-blue-700 dark:text-blue-400 w-full"
                  />
                ) : (
                  <span
                    className={`font-mono truncate cursor-pointer hover:underline ${
                      isOverridden
                        ? "text-orange-600 dark:text-orange-400 font-medium"
                        : hasChanged
                          ? "text-blue-700 dark:text-blue-400 font-medium"
                          : "text-gray-400 dark:text-gray-500"
                    }`}
                    title={`${entry.newName} (click to edit)`}
                    onClick={() => setEditingPath(entry.filePath)}
                  >
                    {entry.newName}
                    {isOverridden && (
                      <span className="ml-1 text-[10px] text-orange-400">(edited)</span>
                    )}
                  </span>
                )}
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
          title="Return to the photo grid view"
        >
          Back to Photos
        </button>

        <div className="flex items-center gap-2">
          {completedPlan && undoAvailable && (
            <button
              onClick={handleUndo}
              className="px-4 py-2 text-sm font-medium text-orange-600 border border-orange-300 rounded-md hover:bg-orange-50 dark:hover:bg-orange-900/30"
              title="Undo the last rename and restore original filenames"
            >
              Undo
            </button>
          )}

          <button
            onClick={handleExecute}
            disabled={
              isRenaming ||
              targetPhotos.length === 0 ||
              (renameMode === "copy" && !copyDestination) ||
              !!aiGenerating ||
              !hasPendingChanges
            }
            className="px-6 py-2 text-sm font-medium text-white bg-green-600 rounded-md hover:bg-green-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
            title={
              !hasPendingChanges
                ? "No changes since the last rename — edit the template, change a face label, rotate a photo, etc. to enable"
                : aiGenerating
                  ? "Wait for AI generation to complete"
                  : aiReady
                    ? "Rename now — will skip AI description generation"
                    : completedPlan
                      ? "Re-run the rename with your updated inputs"
                      : "Apply the new filenames to your photos"
            }
          >
            {isRenaming
              ? renameMode === "copy"
                ? "Copying..."
                : "Renaming..."
              : completedPlan && !hasPendingChanges
                ? renameMode === "copy"
                  ? "✓ Copied"
                  : "✓ Renamed"
                : completedPlan
                  ? renameMode === "copy"
                    ? `Re-copy ${targetPhotos.length} Photos`
                    : `Re-rename ${targetPhotos.length} Photos`
                  : renameMode === "copy"
                    ? `Copy ${targetPhotos.length} Photos`
                    : `Rename ${targetPhotos.length} Photos`}
          </button>
        </div>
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
