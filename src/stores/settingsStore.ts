import { create } from "zustand";

interface SettingsState {
  // Rename behavior
  previewBeforeRename: boolean;
  recursiveScan: boolean;
  renameMode: "rename" | "copy";
  copyDestination: string;
  autoRotate: boolean;

  // AI
  aiEnabled: boolean;
  geminiEndpoint: string;

  // Display
  thumbnailSize: "small" | "medium" | "large" | "xlarge";
  darkMode: boolean;

  // Folder memory
  lastFolder: string;

  // Actions
  setPreviewBeforeRename: (value: boolean) => void;
  setRecursiveScan: (value: boolean) => void;
  setRenameMode: (mode: "rename" | "copy") => void;
  setCopyDestination: (path: string) => void;
  setAutoRotate: (value: boolean) => void;
  setAiEnabled: (value: boolean) => void;
  setGeminiEndpoint: (value: string) => void;
  setThumbnailSize: (size: "small" | "medium" | "large" | "xlarge") => void;
  setDarkMode: (value: boolean) => void;
  setLastFolder: (path: string) => void;
}

export const useSettingsStore = create<SettingsState>((set) => ({
  previewBeforeRename: true,
  recursiveScan: true,
  renameMode: "rename",
  copyDestination: "",
  autoRotate: false,
  aiEnabled: true,
  geminiEndpoint: import.meta.env.VITE_GEMINI_API_KEY
    ? `https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key=${import.meta.env.VITE_GEMINI_API_KEY}`
    : "",
  thumbnailSize: "medium",
  darkMode: false,
  lastFolder: localStorage.getItem("scenestamp_last_folder") || "",

  setPreviewBeforeRename: (previewBeforeRename) => set({ previewBeforeRename }),
  setRecursiveScan: (recursiveScan) => set({ recursiveScan }),
  setRenameMode: (renameMode) => set({ renameMode }),
  setCopyDestination: (copyDestination) => set({ copyDestination }),
  setAutoRotate: (autoRotate) => set({ autoRotate }),
  setAiEnabled: (aiEnabled) => set({ aiEnabled }),
  setGeminiEndpoint: (geminiEndpoint) => set({ geminiEndpoint }),
  setThumbnailSize: (thumbnailSize) => set({ thumbnailSize }),
  setDarkMode: (darkMode) => set({ darkMode }),
  setLastFolder: (lastFolder) => {
    localStorage.setItem("scenestamp_last_folder", lastFolder);
    set({ lastFolder });
  },
}));
