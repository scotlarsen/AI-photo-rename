import { useState } from "react";
import { usePhotoStore } from "../../stores/photoStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { usePhotos } from "../../hooks/usePhotos";
import { FolderPickerModal } from "./FolderPickerModal";

export function DropZone() {
  const [isDragOver, setIsDragOver] = useState(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const { photos, isLoading } = usePhotoStore();
  const { lastFolder, setLastFolder } = useSettingsStore();
  const { loadPhotosFromFolder } = usePhotos();

  const handleOpenFolder = () => setPickerOpen(true);

  const handlePickerSelect = async (selected: string) => {
    setPickerOpen(false);
    if (selected) {
      setLastFolder(selected);
      await loadPhotosFromFolder(selected);
    }
  };

  // Hide when photos are loaded or when loading is in progress (so progress bar shows)
  if (photos.length > 0 || isLoading) {
    return null;
  }

  return (
    <div
      className={`flex flex-col items-center justify-center h-full min-h-[400px] border-2 border-dashed rounded-xl mx-6 my-4 transition-colors ${
        isDragOver
          ? "border-blue-500 bg-blue-50"
          : "border-gray-300 bg-gray-50 hover:border-gray-400"
      }`}
      onDragOver={(e) => {
        e.preventDefault();
        setIsDragOver(true);
      }}
      onDragLeave={() => setIsDragOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setIsDragOver(false);
        const items = e.dataTransfer.items;
        if (items.length > 0) {
          const item = items[0];
          if (item.kind === "file") {
            const file = item.getAsFile();
            if (file) {
              handleOpenFolder();
            }
          }
        }
      }}
    >
      <div className="text-center">
        <div className="text-6xl mb-4">📸</div>
        <h2 className="text-xl font-semibold text-gray-700 mb-2">
          Load Photos to Get Started
        </h2>
        <p className="text-gray-500 mb-6 max-w-md">
          Select a folder containing your photos. Supports JPEG, PNG, HEIC, RAW,
          and many more formats.
        </p>
        <button
          onClick={handleOpenFolder}
          className="px-6 py-3 bg-blue-600 text-white rounded-lg font-medium hover:bg-blue-700 transition-colors shadow-sm"
        >
          Open Folder
        </button>
      </div>
      {pickerOpen && (
        <FolderPickerModal
          initialPath={lastFolder || ""}
          onCancel={() => setPickerOpen(false)}
          onSelect={handlePickerSelect}
        />
      )}
    </div>
  );
}
