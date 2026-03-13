import { create } from "zustand";

interface SettingsState {
  // Rename behavior
  previewBeforeRename: boolean;
  recursiveScan: boolean;

  // AI
  aiEnabled: boolean;
  geminiEndpoint: string;

  // Display
  thumbnailSize: "small" | "medium" | "large";
  darkMode: boolean;

  // Actions
  setPreviewBeforeRename: (value: boolean) => void;
  setRecursiveScan: (value: boolean) => void;
  setAiEnabled: (value: boolean) => void;
  setGeminiEndpoint: (value: string) => void;
  setThumbnailSize: (size: "small" | "medium" | "large") => void;
  setDarkMode: (value: boolean) => void;
}

export const useSettingsStore = create<SettingsState>((set) => ({
  previewBeforeRename: true,
  recursiveScan: true,
  aiEnabled: true,
  geminiEndpoint: "",
  thumbnailSize: "medium",
  darkMode: false,

  setPreviewBeforeRename: (previewBeforeRename) => set({ previewBeforeRename }),
  setRecursiveScan: (recursiveScan) => set({ recursiveScan }),
  setAiEnabled: (aiEnabled) => set({ aiEnabled }),
  setGeminiEndpoint: (geminiEndpoint) => set({ geminiEndpoint }),
  setThumbnailSize: (thumbnailSize) => set({ thumbnailSize }),
  setDarkMode: (darkMode) => set({ darkMode }),
}));
