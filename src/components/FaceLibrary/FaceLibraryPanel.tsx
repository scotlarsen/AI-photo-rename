import { useState, useEffect } from "react";
import { useFaceStore } from "../../stores/faceStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { usePhotoStore } from "../../stores/photoStore";
import {
  listFaces,
  removeFace,
  renameFace,
  detectFacesBatch,
  addFace,
} from "../../lib/tauri-commands";
import { appDataDir } from "@tauri-apps/api/path";

export function FaceLibraryPanel() {
  const {
    faces,
    setFaces,
    removeFaceEntry,
    updateFaceName,
    detectedFaces,
    setDetectedFaces,
    clearDetectedFaces,
    isDetecting,
    setIsDetecting,
    addFaceEntry,
  } = useFaceStore();
  const { geminiEndpoint } = useSettingsStore();
  const { photos } = usePhotoStore();

  const [dataDir, setDataDir] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [newFaceName, setNewFaceName] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);

  // Load face library on mount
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

  const handleScanForFaces = async () => {
    if (!geminiEndpoint) {
      setError("AI endpoint not configured. Enable AI in settings.");
      return;
    }
    if (photos.length === 0) {
      setError("Load photos first before scanning for faces.");
      return;
    }

    setError(null);
    setIsDetecting(true);
    clearDetectedFaces();

    try {
      // Scan a sample of photos (up to 20) for faces
      const samplePaths = photos.slice(0, 20).map((p) => p.file_path);
      const outputDir = dataDir + "/face_crops";
      const detected = await detectFacesBatch(
        samplePaths,
        geminiEndpoint,
        outputDir
      );
      setDetectedFaces(detected);

      if (detected.length === 0) {
        setError("No faces detected in the scanned photos.");
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setIsDetecting(false);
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
      // Remove from detected list
      setDetectedFaces(detectedFaces.filter((f) => f.id !== faceId));
      setNewFaceName((prev) => {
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
  };

  const handleRemoveFace = async (faceId: string) => {
    try {
      await removeFace(dataDir, faceId);
      removeFaceEntry(faceId);
    } catch (err) {
      setError(String(err));
    }
  };

  const handleStartRename = (faceId: string, currentName: string) => {
    setEditingId(faceId);
    setEditName(currentName);
  };

  const handleSaveRename = async (faceId: string) => {
    const trimmed = editName.trim();
    if (!trimmed) return;
    try {
      await renameFace(dataDir, faceId, trimmed);
      updateFaceName(faceId, trimmed);
      setEditingId(null);
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <div className="bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 rounded-lg p-4">
      <div className="flex items-center justify-between mb-3">
        <h3 className="text-sm font-semibold text-gray-700 dark:text-gray-300">
          Face Library
          {faces.length > 0 && (
            <span className="font-normal text-gray-500 ml-1">
              ({faces.length}/25)
            </span>
          )}
        </h3>
        <button
          onClick={handleScanForFaces}
          disabled={isDetecting || !geminiEndpoint || photos.length === 0}
          className="px-3 py-1.5 text-xs font-medium text-white bg-purple-600 rounded-md hover:bg-purple-700 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
        >
          {isDetecting ? "Scanning..." : "Scan for Faces"}
        </button>
      </div>

      {error && (
        <div className="mb-3 p-2 bg-red-50 dark:bg-red-900/30 border border-red-200 dark:border-red-800 rounded text-xs text-red-700 dark:text-red-300">
          {error}
        </div>
      )}

      {/* Scanning progress */}
      {isDetecting && (
        <div className="mb-3 flex items-center gap-2">
          <div className="w-4 h-4 border-2 border-purple-500 border-t-transparent rounded-full animate-spin" />
          <span className="text-xs text-purple-700 dark:text-purple-300">
            Scanning photos for faces...
          </span>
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

      {/* Saved faces */}
      {faces.length > 0 ? (
        <div className="grid grid-cols-4 gap-3">
          {faces.map((face) => (
            <div
              key={face.id}
              className="border border-gray-200 dark:border-gray-700 rounded-lg p-2 flex flex-col items-center gap-1.5"
            >
              <img
                src={face.data_url}
                alt={face.name}
                className="w-20 h-20 rounded-full object-cover border-2 border-gray-100 dark:border-gray-700"
              />
              {editingId === face.id ? (
                <div className="flex gap-1 w-full">
                  <input
                    type="text"
                    value={editName}
                    onChange={(e) => setEditName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleSaveRename(face.id);
                      if (e.key === "Escape") setEditingId(null);
                    }}
                    className="flex-1 px-1 py-0.5 text-xs border border-blue-400 rounded bg-white dark:bg-gray-900 text-gray-800 dark:text-gray-200"
                    autoFocus
                  />
                  <button
                    onClick={() => handleSaveRename(face.id)}
                    className="px-1 text-xs text-blue-600"
                  >
                    OK
                  </button>
                </div>
              ) : (
                <span
                  className="text-xs font-medium text-gray-700 dark:text-gray-300 cursor-pointer hover:text-blue-600"
                  onClick={() => handleStartRename(face.id, face.name)}
                  title="Click to rename"
                >
                  {face.name}
                </span>
              )}
              <button
                onClick={() => handleRemoveFace(face.id)}
                className="text-xs text-red-500 hover:text-red-700"
                title="Remove face"
              >
                Remove
              </button>
            </div>
          ))}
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
