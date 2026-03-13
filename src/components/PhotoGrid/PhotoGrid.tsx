import { Virtuoso } from "react-virtuoso";
import { usePhotoStore } from "../../stores/photoStore";
import { PhotoCard } from "./PhotoCard";

export function PhotoGrid() {
  const { photos, isLoading, loadingProgress } = usePhotoStore();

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
        <p className="text-sm text-gray-500">
          {loadingProgress
            ? `Loading photos... ${loadingProgress.current} / ${loadingProgress.total}`
            : "Scanning folder..."}
        </p>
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
      <div className="flex items-center justify-between mb-4">
        <h2 className="text-lg font-semibold text-gray-800">
          {photos.length} Photos
        </h2>
        <div className="flex gap-2">
          <button
            onClick={() => usePhotoStore.getState().selectAllPhotos()}
            className="px-3 py-1.5 text-sm text-gray-600 hover:text-gray-900 border border-gray-300 rounded-md hover:bg-gray-50"
          >
            Select All
          </button>
          <button
            onClick={() => usePhotoStore.getState().clearPhotos()}
            className="px-3 py-1.5 text-sm text-red-600 hover:text-red-700 border border-red-200 rounded-md hover:bg-red-50"
          >
            Clear All
          </button>
        </div>
      </div>

      <Virtuoso
        style={{ height: "calc(100vh - 220px)" }}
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
