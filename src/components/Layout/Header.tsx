import { useState } from "react";
import { usePhotoStore } from "../../stores/photoStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { usePhotos } from "../../hooks/usePhotos";
import { FolderPickerModal } from "./FolderPickerModal";

export function Header() {
  const { photos, currentView, setCurrentView } = usePhotoStore();
  const { darkMode, setDarkMode, lastFolder, setLastFolder } = useSettingsStore();
  const { loadPhotosFromFolder } = usePhotos();
  const [pickerOpen, setPickerOpen] = useState(false);

  const handleChangeFolder = () => setPickerOpen(true);

  const handlePickerSelect = async (selected: string) => {
    setPickerOpen(false);
    if (selected) {
      setLastFolder(selected);
      await loadPhotosFromFolder(selected);
    }
  };

  return (
    <header className="flex items-center justify-between px-6 py-3 bg-white dark:bg-gray-800 border-b border-gray-200 dark:border-gray-700">
      <div className="flex items-center gap-3">
        <h1 className="text-xl font-bold text-gray-900 dark:text-white">SceneStamp.AI</h1>
        <span className="text-sm text-gray-500 dark:text-gray-400">AI-Powered Photo Renaming</span>
      </div>

      <nav className="flex items-center gap-1 bg-gray-100 dark:bg-gray-700 rounded-lg p-1">
        <button
          onClick={() => setCurrentView("grid")}
          className={`px-4 py-1.5 rounded-md text-sm font-medium transition-colors ${
            currentView === "grid"
              ? "bg-white dark:bg-gray-600 text-gray-900 dark:text-white shadow-sm"
              : "text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-white"
          }`}
        >
          Photos
        </button>
        <button
          onClick={() => setCurrentView("preview")}
          className={`px-4 py-1.5 rounded-md text-sm font-medium transition-colors ${
            currentView === "preview"
              ? "bg-white dark:bg-gray-600 text-gray-900 dark:text-white shadow-sm"
              : "text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-white"
          }`}
          disabled={photos.length === 0}
        >
          Rename Preview
        </button>
        <button
          onClick={() => setCurrentView("clusters")}
          className={`px-4 py-1.5 rounded-md text-sm font-medium transition-colors ${
            currentView === "clusters"
              ? "bg-white dark:bg-gray-600 text-gray-900 dark:text-white shadow-sm"
              : "text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-white"
          }`}
        >
          Organize Faces
        </button>
        <button
          onClick={() => setCurrentView("settings")}
          className={`px-4 py-1.5 rounded-md text-sm font-medium transition-colors ${
            currentView === "settings"
              ? "bg-white dark:bg-gray-600 text-gray-900 dark:text-white shadow-sm"
              : "text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-white"
          }`}
        >
          Settings
        </button>
      </nav>

      <div className="flex items-center gap-3">
        <button
          onClick={() => setDarkMode(!darkMode)}
          className="p-2 rounded-md text-gray-500 dark:text-gray-400 hover:bg-gray-100 dark:hover:bg-gray-700 transition-colors"
          title={darkMode ? "Switch to light mode" : "Switch to dark mode"}
        >
          {darkMode ? "\u2600\uFE0F" : "\uD83C\uDF19"}
        </button>
        {photos.length > 0 && (
          <>
            <span className="text-sm text-gray-500 dark:text-gray-400">
              {photos.length} photo{photos.length !== 1 ? "s" : ""} loaded
            </span>
            <button
              onClick={handleChangeFolder}
              className="px-3 py-1.5 text-sm font-medium text-gray-600 dark:text-gray-300 hover:text-gray-900 dark:hover:text-white bg-gray-100 dark:bg-gray-700 hover:bg-gray-200 dark:hover:bg-gray-600 rounded-md transition-colors"
            >
              Change Folder
            </button>
          </>
        )}
      </div>
      {pickerOpen && (
        <FolderPickerModal
          initialPath={lastFolder || ""}
          onCancel={() => setPickerOpen(false)}
          onSelect={handlePickerSelect}
        />
      )}
    </header>
  );
}
