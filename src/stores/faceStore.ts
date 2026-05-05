import { create } from "zustand";
import type { FaceEntry, DetectedFace, FaceCategoryType } from "../lib/tauri-commands";

interface FaceState {
  // Face library
  faces: FaceEntry[];
  setFaces: (faces: FaceEntry[]) => void;
  addFaceEntry: (face: FaceEntry) => void;
  removeFaceEntry: (faceId: string) => void;
  updateFaceName: (faceId: string, newName: string, personId?: string) => void;
  updateFaceCategory: (faceId: string, category: FaceCategoryType) => void;

  // Face detection wizard
  detectedFaces: DetectedFace[];
  setDetectedFaces: (faces: DetectedFace[]) => void;
  clearDetectedFaces: () => void;
  isDetecting: boolean;
  setIsDetecting: (v: boolean) => void;

  // Face recognition
  isRecognizing: boolean;
  setIsRecognizing: (v: boolean) => void;
}

export const useFaceStore = create<FaceState>((set) => ({
  faces: [],
  setFaces: (faces) => set({ faces }),
  addFaceEntry: (face) => set((s) => ({ faces: [...s.faces, face] })),
  removeFaceEntry: (faceId) =>
    set((s) => ({ faces: s.faces.filter((f) => f.id !== faceId) })),
  updateFaceName: (faceId, newName, personId?) =>
    set((s) => ({
      faces: s.faces.map((f) =>
        f.id === faceId
          ? { ...f, name: newName, ...(personId ? { person_id: personId } : {}) }
          : f
      ),
    })),
  updateFaceCategory: (faceId, category) =>
    set((s) => ({
      faces: s.faces.map((f) =>
        f.id === faceId ? { ...f, category } : f
      ),
    })),

  detectedFaces: [],
  setDetectedFaces: (faces) => set({ detectedFaces: faces }),
  clearDetectedFaces: () => set({ detectedFaces: [] }),
  isDetecting: false,
  setIsDetecting: (v) => set({ isDetecting: v }),

  isRecognizing: false,
  setIsRecognizing: (v) => set({ isRecognizing: v }),
}));
