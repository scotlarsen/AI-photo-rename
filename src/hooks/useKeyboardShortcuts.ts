import { useEffect } from "react";
import { usePhotoStore } from "../stores/photoStore";
import { undoLastRename } from "../lib/tauri-commands";

export function useKeyboardShortcuts() {
  const {
    setCurrentView,
    selectAllPhotos,
    deselectAllPhotos,
    photos,
  } = usePhotoStore();

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      const isCtrl = e.ctrlKey || e.metaKey;

      // Ctrl+Z: Undo last rename
      if (isCtrl && e.key === "z" && !e.shiftKey) {
        e.preventDefault();
        undoLastRename().catch(console.error);
      }

      // Ctrl+A: Select all photos
      if (isCtrl && e.key === "a" && photos.length > 0) {
        e.preventDefault();
        selectAllPhotos();
      }

      // Ctrl+D: Deselect all
      if (isCtrl && e.key === "d") {
        e.preventDefault();
        deselectAllPhotos();
      }

      // Ctrl+1: Photos view
      if (isCtrl && e.key === "1") {
        e.preventDefault();
        setCurrentView("grid");
      }

      // Ctrl+2: Preview view
      if (isCtrl && e.key === "2") {
        e.preventDefault();
        setCurrentView("preview");
      }

      // Ctrl+3: Settings view
      if (isCtrl && e.key === "3") {
        e.preventDefault();
        setCurrentView("settings");
      }

      // Escape: Deselect all
      if (e.key === "Escape") {
        deselectAllPhotos();
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [photos, setCurrentView, selectAllPhotos, deselectAllPhotos]);
}
