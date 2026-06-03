import { useState } from "react";
import { Virtuoso } from "react-virtuoso";
import { usePhotoStore } from "../../stores/photoStore";
import { usePhotos } from "../../hooks/usePhotos";
import { PhotoCard } from "./PhotoCard";

export function PhotoGrid() {
  const { photos, selectedPhotos, isLoading, loadingProgress, enrichmentStatus } =
    usePhotoStore();
  const { cancelLoadingPhotos } = usePhotos();
  const [detectAndOrganize, setDetectAndOrganize] = useState(false);

  const handlePreviewAndRename = () => {
    const { setPendingOrganizeThenRename, setCurrentView } = usePhotoStore.getState();
    if (detectAndOrganize) {
      setPendingOrganizeThenRename(true);
      setCurrentView("clusters");
    } else {
      setPendingOrganizeThenRename(false);
      setCurrentView("preview");
    }
  };

  if (isLoading) {
    return (
      <div className="flex flex-col items-center justify-center h-64">
        <div className="w-64 h-2 bg-gray-200 rounded-full overflow-hidden mb-3">
          <div
            className="h-full bg-blue-600 rounded-full transition-all duration-300"
            style={{
              width: loadingProgress
                ? `${(loadingProgress.current / loadingProgress.total) * 100}%`
                : "0%",
            }}
          />
        </div>
        <p className="text-sm text-gray-500 mb-3">
          {loadingProgress
            ? `Loading photos... ${loadingProgress.current} / ${loadingProgress.total}`
            : "Scanning folder..."}
        </p>
        <button
          onClick={cancelLoadingPhotos}
          className="px-4 py-1.5 text-sm font-medium text-gray-700 dark:text-gray-200 bg-white dark:bg-gray-800 border border-gray-300 dark:border-gray-600 rounded-md hover:bg-gray-50 dark:hover:bg-gray-700"
          title="Stop loading. Photos already processed will remain available."
        >
          Cancel
        </button>
      </div>
    );
  }

  if (photos.length === 0) {
    return null;
  }

  // Chunk photos into rows of 4 for grid layout
  const rows: typeof photos[] = [];
  const itemsPerRow = 4;
  for (let i = 0; i < photos.length; i += itemsPerRow) {
    rows.push(photos.slice(i, i + itemsPerRow));
  }

  return (
    <div className="flex-1 px-6 py-4">
      {/* Background enrichment status (thumbnails, geocoding) */}
      {enrichmentStatus && (
        <div className="mb-3 px-4 py-2 bg-blue-50 dark:bg-blue-900/30 border border-blue-200 dark:border-blue-800 rounded-lg flex items-center gap-2">
          <div className="w-4 h-4 border-2 border-blue-500 border-t-transparent rounded-full animate-spin" />
          <span className="text-sm text-blue-700 dark:text-blue-300">
            {enrichmentStatus}
          </span>
        </div>
      )}

      <div className="flex items-center justify-between mb-4">
        <h2 className="text-lg font-semibold text-gray-800 dark:text-gray-100">
          {photos.length} Photos
          {selectedPhotos.size > 0 && (
            <span className="text-sm font-normal text-gray-500 dark:text-gray-400 ml-2">
              ({selectedPhotos.size} selected)
            </span>
          )}
        </h2>
        <div className="flex gap-2">
          <button
            onClick={() => usePhotoStore.getState().selectAllPhotos()}
            className="px-3 py-1.5 text-sm text-gray-600 hover:text-gray-900 dark:text-gray-400 dark:hover:text-gray-100 border border-gray-300 dark:border-gray-600 rounded-md hover:bg-gray-50 dark:hover:bg-gray-700"
          >
            Select All
          </button>
          {selectedPhotos.size > 0 && (
            <button
              onClick={() => usePhotoStore.getState().deselectAllPhotos()}
              className="px-3 py-1.5 text-sm text-gray-600 hover:text-gray-900 dark:text-gray-400 dark:hover:text-gray-100 border border-gray-300 dark:border-gray-600 rounded-md hover:bg-gray-50 dark:hover:bg-gray-700"
            >
              Deselect
            </button>
          )}
          <label
            className={`flex items-center gap-2 text-sm select-none ${
              selectedPhotos.size === 0
                ? "text-gray-400 dark:text-gray-500 cursor-not-allowed"
                : "text-gray-700 dark:text-gray-200 cursor-pointer"
            }`}
            title="Run face detection + clustering before preview. Photos that already have scans use the cache."
          >
            <input
              type="checkbox"
              checked={detectAndOrganize}
              disabled={selectedPhotos.size === 0}
              onChange={(e) => setDetectAndOrganize(e.target.checked)}
              className="w-4 h-4 rounded border-gray-300 text-blue-600"
            />
            Detect &amp; organize faces first
          </label>
          <button
            onClick={handlePreviewAndRename}
            disabled={selectedPhotos.size === 0}
            className="px-4 py-1.5 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
          >
            {detectAndOrganize ? "Organize Faces" : "Preview & Rename"}
            {selectedPhotos.size > 0 ? ` (${selectedPhotos.size})` : ""}
          </button>
          <button
            onClick={() => usePhotoStore.getState().clearPhotos()}
            className="px-3 py-1.5 text-sm text-red-600 hover:text-red-700 border border-red-200 rounded-md hover:bg-red-50 dark:hover:bg-red-900/30"
          >
            Clear
          </button>
        </div>
      </div>

      <Virtuoso
        style={{ height: "calc(100vh - 240px)" }}
        totalCount={rows.length}
        itemContent={(index) => (
          <div className="grid grid-cols-4 gap-4 mb-4">
            {rows[index].map((photo) => (
              <PhotoCard key={photo.file_path} photo={photo} />
            ))}
          </div>
        )}
      />
    </div>
  );
}
