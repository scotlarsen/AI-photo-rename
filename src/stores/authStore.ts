import { create } from "zustand";
import type { User } from "@supabase/supabase-js";

const BALANCE_CACHE_KEY = "scenestamp_rename_balance";
const OFFLINE_USAGE_KEY = "scenestamp_offline_usage";
const MAX_OFFLINE_RENAMES = 50;

function getCachedBalance(): number {
  try {
    const cached = localStorage.getItem(BALANCE_CACHE_KEY);
    return cached ? parseInt(cached, 10) : 100;
  } catch {
    return 100;
  }
}

function cacheBalance(balance: number) {
  try {
    localStorage.setItem(BALANCE_CACHE_KEY, String(balance));
  } catch {}
}

/** Track renames done while offline so they can be synced later */
export function getOfflineUsage(): number {
  try {
    return parseInt(localStorage.getItem(OFFLINE_USAGE_KEY) || "0", 10);
  } catch {
    return 0;
  }
}

export function addOfflineUsage(count: number) {
  try {
    const current = getOfflineUsage();
    localStorage.setItem(OFFLINE_USAGE_KEY, String(current + count));
  } catch {}
}

export function clearOfflineUsage() {
  try {
    localStorage.removeItem(OFFLINE_USAGE_KEY);
  } catch {}
}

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
  renameBalance: getCachedBalance(),
  error: null,

  setUser: (user) =>
    set({ user, isAuthenticated: !!user }),
  setLoading: (isLoading) => set({ isLoading }),
  setAiConsentGiven: (aiConsentGiven) => set({ aiConsentGiven }),
  setRenameBalance: (renameBalance) => {
    cacheBalance(renameBalance);
    set({ renameBalance });
  },
  setError: (error) => set({ error }),
  logout: () => {
    cacheBalance(100);
    set({
      user: null,
      isAuthenticated: false,
      aiConsentGiven: false,
      renameBalance: 100,
      error: null,
    });
  },
}));
