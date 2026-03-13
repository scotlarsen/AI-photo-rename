import { useState } from "react";
import { Virtuoso } from "react-virtuoso";
import { usePhotoStore } from "../../stores/photoStore";
import { renderTemplate } from "../../lib/template-engine";
import {
  generateRenamePlan,
  executeRenamePlan,
  undoLastRename,
  canUndo,
} from "../../lib/tauri-commands";

export function RenamePreview() {
  const {
    photos,
    templatePattern,
    renamePlan,
    setRenamePlan,
    isRenaming,
    setIsRenaming,
  } = usePhotoStore();
  const [undoAvailable, setUndoAvailable] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [successCount, setSuccessCount] = useState<number | null>(null);

  // Generate preview entries using the client-side template engine
  const previewEntries = photos.map((photo, index) => ({
    originalName: photo.file_name,
    newName: renderTemplate(templatePattern, photo, index + 1),
    filePath: photo.file_path,
  }));

  const handleGeneratePlan = async () => {
    try {
      setError(null);
      const plan = await generateRenamePlan(photos, templatePattern);
      setRenamePlan(plan);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleExecuteRename = async () => {
    if (!renamePlan) {
      await handleGeneratePlan();
    }

    const planToExecute = renamePlan || (await generateRenamePlan(photos, templatePattern));

    try {
      setIsRenaming(true);
      setError(null);
      const result = await executeRenamePlan(planToExecute);
      const completed = result.entries.filter((e) => e.status === "Completed").length;
      setSuccessCount(completed);
      setRenamePlan(result);
      setUndoAvailable(await canUndo());
    } catch (err) {
      setError(String(err));
    } finally {
      setIsRenaming(false);
    }
  };

  const handleUndo = async () => {
    try {
      setError(null);
      await undoLastRename();
      setSuccessCount(null);
      setRenamePlan(null);
      setUndoAvailable(false);
    } catch (err) {
      setError(String(err));
    }
  };

  if (photos.length === 0) {
    return (
      <div className="flex items-center justify-center h-64 text-gray-500">
        Load photos first to preview renames
      </div>
    );
  }

  return (
    <div className="flex-1 px-6 py-4">
      <div className="flex items-center justify-between mb-4">
        <h2 className="text-lg font-semibold text-gray-800">
          Rename Preview
        </h2>
        <div className="flex gap-2">
          {undoAvailable && (
            <button
              onClick={handleUndo}
              className="px-4 py-2 text-sm font-medium text-orange-600 border border-orange-300 rounded-md hover:bg-orange-50"
            >
              Undo Rename
            </button>
          )}
          <button
            onClick={handleExecuteRename}
            disabled={isRenaming || photos.length === 0}
            className="px-4 py-2 text-sm font-medium text-white bg-green-600 rounded-md hover:bg-green-700 disabled:opacity-50 disabled:cursor-not-allowed"
          >
            {isRenaming ? "Renaming..." : `Rename ${photos.length} Photos`}
          </button>
        </div>
      </div>

      {error && (
        <div className="mb-4 p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700">
          {error}
        </div>
      )}

      {successCount !== null && (
        <div className="mb-4 p-3 bg-green-50 border border-green-200 rounded-md text-sm text-green-700">
          Successfully renamed {successCount} photo{successCount !== 1 ? "s" : ""}
        </div>
      )}

      {/* Preview table */}
      <div className="border border-gray-200 rounded-lg overflow-hidden">
        <div className="grid grid-cols-[1fr_auto_1fr] gap-0 bg-gray-50 px-4 py-2 border-b border-gray-200 text-xs font-semibold text-gray-500 uppercase tracking-wide">
          <span>Original Name</span>
          <span className="px-4">→</span>
          <span>New Name</span>
        </div>

        <Virtuoso
          style={{ height: "calc(100vh - 340px)" }}
          totalCount={previewEntries.length}
          itemContent={(index) => {
            const entry = previewEntries[index];
            const hasChanged = entry.originalName !== entry.newName;

            return (
              <div
                className={`grid grid-cols-[1fr_auto_1fr] gap-0 px-4 py-2 border-b border-gray-100 text-sm ${
                  index % 2 === 0 ? "bg-white" : "bg-gray-50/50"
                }`}
              >
                <span className="font-mono text-gray-600 truncate" title={entry.originalName}>
                  {entry.originalName}
                </span>
                <span className="px-4 text-gray-400">→</span>
                <span
                  className={`font-mono truncate ${
                    hasChanged ? "text-blue-700 font-medium" : "text-gray-400"
                  }`}
                  title={entry.newName}
                >
                  {entry.newName}
                </span>
              </div>
            );
          }}
        />
      </div>
    </div>
  );
}
