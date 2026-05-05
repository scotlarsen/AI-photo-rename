import { create } from "zustand";
import type { PhotoMetadata } from "../types/photo";
import type { RenamePlan } from "../types/rename";
import { estimateCost } from "../lib/gemini-cost";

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
  currentView: "grid" | "preview" | "clusters" | "settings";
  enrichmentStatus: string | null;
  aiReady: boolean;

  // AI generation
  aiGenerating: boolean;

  // AI cost tracking (dev)
  aiCostEstimate: number;
  aiPhotosProcessed: number;

  // Photos whose AI-caption call failed after all retries due to a transient
  // upstream condition (Gemini 503/429/timeout). Surfaced in the UI so the
  // user can choose to retry just these files when the API recovers.
  transientlyFailedPaths: string[];

  // When true, navigating to "clusters" view should auto-start a scan, and
  // on completion auto-advance to "preview". Set when the user picks
  // "Detect & organize faces" in the photo grid before clicking
  // Preview & Rename.
  pendingOrganizeThenRename: boolean;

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
  setCurrentView: (view: "grid" | "preview" | "clusters" | "settings") => void;
  setEnrichmentStatus: (status: string | null) => void;
  setAiReady: (ready: boolean) => void;
  setAiGenerating: (generating: boolean) => void;
  addAiCost: (photoCount: number) => void;
  resetAiCost: () => void;
  setTransientlyFailedPaths: (paths: string[]) => void;
  setPendingOrganizeThenRename: (pending: boolean) => void;
}

export const usePhotoStore = create<PhotoState>((set) => ({
  photos: [],
  selectedPhotos: new Set(),
  isLoading: false,
  loadingProgress: null,
  renamePlan: null,
  isRenaming: false,
  templatePattern: localStorage.getItem("scenestamp_template") || "{date}_{location}_{description}.{ext}",
  currentView: "grid",
  enrichmentStatus: null,
  aiReady: false,
  aiGenerating: false,
  aiCostEstimate: 0,
  aiPhotosProcessed: 0,
  transientlyFailedPaths: [],
  pendingOrganizeThenRename: false,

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
  setTemplatePattern: (templatePattern) => {
    localStorage.setItem("scenestamp_template", templatePattern);
    set({ templatePattern });
  },
  setCurrentView: (currentView) => set({ currentView }),
  setEnrichmentStatus: (enrichmentStatus) => set({ enrichmentStatus }),
  setAiReady: (aiReady) => set({ aiReady }),
  setAiGenerating: (aiGenerating) => set({ aiGenerating }),
  addAiCost: (photoCount) =>
    set((state) => ({
      aiPhotosProcessed: state.aiPhotosProcessed + photoCount,
      aiCostEstimate: state.aiCostEstimate + estimateCost(photoCount),
    })),
  resetAiCost: () => set({ aiCostEstimate: 0, aiPhotosProcessed: 0 }),
  setTransientlyFailedPaths: (transientlyFailedPaths) =>
    set({ transientlyFailedPaths }),
  setPendingOrganizeThenRename: (pendingOrganizeThenRename) =>
    set({ pendingOrganizeThenRename }),
}));
