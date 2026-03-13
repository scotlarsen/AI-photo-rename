import { create } from "zustand";
import type { User } from "@supabase/supabase-js";

interface AuthState {
  user: User | null;
  isAuthenticated: boolean;
  isLoading: boolean;
  aiConsentGiven: boolean;
  renameBalance: number;
  error: string | null;

  setUser: (user: User | null) => void;
  setLoading: (loading: boolean) => void;
  setAiConsentGiven: (given: boolean) => void;
  setRenameBalance: (balance: number) => void;
  setError: (error: string | null) => void;
  logout: () => void;
}

export const useAuthStore = create<AuthState>((set) => ({
  user: null,
  isAuthenticated: false,
  isLoading: false,
  aiConsentGiven: false,
  renameBalance: 100, // Default free tier
  error: null,

  setUser: (user) =>
    set({ user, isAuthenticated: !!user }),
  setLoading: (isLoading) => set({ isLoading }),
  setAiConsentGiven: (aiConsentGiven) => set({ aiConsentGiven }),
  setRenameBalance: (renameBalance) => set({ renameBalance }),
  setError: (error) => set({ error }),
  logout: () =>
    set({
      user: null,
      isAuthenticated: false,
      aiConsentGiven: false,
      renameBalance: 100,
      error: null,
    }),
}));
