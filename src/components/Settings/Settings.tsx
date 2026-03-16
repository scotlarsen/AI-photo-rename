import { useSettingsStore } from "../../stores/settingsStore";
import { AccountPanel } from "./AccountPanel";
import { UsagePanel } from "./UsagePanel";
import { FaceLibraryPanel } from "../FaceLibrary/FaceLibraryPanel";

export function Settings() {
  const {
    previewBeforeRename,
    setPreviewBeforeRename,
    recursiveScan,
    setRecursiveScan,
    aiEnabled,
    setAiEnabled,
    thumbnailSize,
    setThumbnailSize,
  } = useSettingsStore();

  return (
    <div className="max-w-2xl mx-auto p-6 space-y-6 overflow-y-auto h-full">
      <h2 className="text-xl font-bold text-gray-900">Settings</h2>

      {/* Account */}
      <AccountPanel />

      {/* Usage */}
      <UsagePanel />

      {/* Face Recognition */}
      <FaceLibraryPanel />

      {/* Rename Behavior */}
      <section className="bg-white rounded-lg border border-gray-200 p-5">
        <h3 className="text-sm font-semibold text-gray-700 mb-4">
          Rename Behavior
        </h3>

        <div className="space-y-4">
          <label className="flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-gray-700">
                Preview before renaming
              </p>
              <p className="text-xs text-gray-500">
                Show proposed names for approval before applying changes
              </p>
            </div>
            <input
              type="checkbox"
              checked={previewBeforeRename}
              onChange={(e) => setPreviewBeforeRename(e.target.checked)}
              className="w-5 h-5 rounded border-gray-300 text-blue-600"
            />
          </label>

          <label className="flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-gray-700">
                Scan subfolders
              </p>
              <p className="text-xs text-gray-500">
                Include photos in subdirectories when loading a folder
              </p>
            </div>
            <input
              type="checkbox"
              checked={recursiveScan}
              onChange={(e) => setRecursiveScan(e.target.checked)}
              className="w-5 h-5 rounded border-gray-300 text-blue-600"
            />
          </label>

          <label className="flex items-center justify-between">
            <div>
              <p className="text-sm font-medium text-gray-700">
                AI descriptions
              </p>
              <p className="text-xs text-gray-500">
                Generate AI-powered descriptions for the {"{description}"} token
              </p>
            </div>
            <input
              type="checkbox"
              checked={aiEnabled}
              onChange={(e) => setAiEnabled(e.target.checked)}
              className="w-5 h-5 rounded border-gray-300 text-blue-600"
            />
          </label>
        </div>
      </section>

      {/* Display */}
      <section className="bg-white rounded-lg border border-gray-200 p-5">
        <h3 className="text-sm font-semibold text-gray-700 mb-4">Display</h3>

        <div>
          <p className="text-sm font-medium text-gray-700 mb-2">
            Thumbnail size
          </p>
          <div className="flex gap-2">
            {(["small", "medium", "large"] as const).map((size) => (
              <button
                key={size}
                onClick={() => setThumbnailSize(size)}
                className={`px-4 py-1.5 text-sm rounded-md border transition-colors ${
                  thumbnailSize === size
                    ? "bg-blue-50 border-blue-300 text-blue-700"
                    : "border-gray-300 text-gray-600 hover:bg-gray-50"
                }`}
              >
                {size.charAt(0).toUpperCase() + size.slice(1)}
              </button>
            ))}
          </div>
        </div>
      </section>
    </div>
  );
}
