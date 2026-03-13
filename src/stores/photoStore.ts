import { create } from "zustand";
import type { PhotoMetadata } from "../types/photo";
import type { RenamePlan } from "../types/rename";

interface PhotoState {
  // Photo data
  photos: PhotoMetadata[];
  selectedPhotos: Set<string>;
  isLoading: boolean;
  loadingProgress: { current: number; total: number } | null;

  // Rename
  renamePlan: RenamePlan | null;
  isRenaming: boolean;

  // Template
  templatePattern: string;

  // UI state
  currentView: "grid" | "preview" | "settings";

  // Actions
  setPhotos: (photos: PhotoMetadata[]) => void;
  addPhotos: (photos: PhotoMetadata[]) => void;
  updatePhoto: (filePath: string, updates: Partial<PhotoMetadata>) => void;
  clearPhotos: () => void;
  togglePhotoSelection: (filePath: string) => void;
  selectAllPhotos: () => void;
  deselectAllPhotos: () => void;
  setLoading: (loading: boolean) => void;
  setLoadingProgress: (progress: { current: number; total: number } | null) => void;
  setRenamePlan: (plan: RenamePlan | null) => void;
  setIsRenaming: (renaming: boolean) => void;
  setTemplatePattern: (pattern: string) => void;
  setCurrentView: (view: "grid" | "preview" | "settings") => void;
}

export const usePhotoStore = create<PhotoState>((set) => ({
  photos: [],
  selectedPhotos: new Set(),
  isLoading: false,
  loadingProgress: null,
  renamePlan: null,
  isRenaming: false,
  templatePattern: "{date}_{location}_{description}.{ext}",
  currentView: "grid",

  setPhotos: (photos) => set({ photos }),
  addPhotos: (newPhotos) =>
    set((state) => ({ photos: [...state.photos, ...newPhotos] })),
  updatePhoto: (filePath, updates) =>
    set((state) => ({
      photos: state.photos.map((p) =>
        p.file_path === filePath ? { ...p, ...updates } : p
      ),
    })),
  clearPhotos: () =>
    set({ photos: [], selectedPhotos: new Set(), renamePlan: null }),
  togglePhotoSelection: (filePath) =>
    set((state) => {
      const newSelection = new Set(state.selectedPhotos);
      if (newSelection.has(filePath)) {
        newSelection.delete(filePath);
      } else {
        newSelection.add(filePath);
      }
      return { selectedPhotos: newSelection };
    }),
  selectAllPhotos: () =>
    set((state) => ({
      selectedPhotos: new Set(state.photos.map((p) => p.file_path)),
    })),
  deselectAllPhotos: () => set({ selectedPhotos: new Set() }),
  setLoading: (isLoading) => set({ isLoading }),
  setLoadingProgress: (loadingProgress) => set({ loadingProgress }),
  setRenamePlan: (renamePlan) => set({ renamePlan }),
  setIsRenaming: (isRenaming) => set({ isRenaming }),
  setTemplatePattern: (templatePattern) => set({ templatePattern }),
  setCurrentView: (currentView) => set({ currentView }),
}));
