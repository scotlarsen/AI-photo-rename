import { useState, useEffect } from "react";
import { usePhotoStore } from "./stores/photoStore";
import { useAuthStore } from "./stores/authStore";
import { useSettingsStore } from "./stores/settingsStore";
import { Header } from "./components/Layout/Header";
import { DropZone } from "./components/Layout/DropZone";
import { PhotoGrid } from "./components/PhotoGrid/PhotoGrid";
import { RenamePreview } from "./components/RenamePreview/RenamePreview";
import { ClusterReviewPanel } from "./components/ClusterReview/ClusterReviewPanel";
import { Settings } from "./components/Settings/Settings";
import { LoginForm } from "./components/Auth/LoginForm";
import { SignupForm } from "./components/Auth/SignupForm";
import { UsageMeter } from "./components/Payment/UsageMeter";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import type { AuthChangeEvent, Session } from "@supabase/supabase-js";
import { supabase, getProfile, getRenameBalance } from "./lib/supabase";
import "./App.css";

function App() {
  const { photos, currentView } = usePhotoStore();
  const { isAuthenticated, setUser, setAiConsentGiven, setRenameBalance, setLoading } = useAuthStore();
  const { darkMode } = useSettingsStore();
  useKeyboardShortcuts();
  const [authMode, setAuthMode] = useState<"login" | "signup" | null>(null);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", darkMode);
  }, [darkMode]);

  // Load profile data for a given user
  async function loadUserProfile(userId: string) {
    try {
      const profile = await getProfile(userId);
      setAiConsentGiven(profile.ai_consent_given);
      const balance = await getRenameBalance(userId);
      setRenameBalance(balance);
    } catch (err) {
      console.warn("[Auth] Failed to load profile/balance:", err);
    }
  }

  // Restore session on app startup
  useEffect(() => {
    // Check for existing session immediately
    supabase.auth.getSession().then(({ data: { session } }) => {
      if (session?.user) {
        setUser(session.user);
        loadUserProfile(session.user.id);
      }
      setLoading(false);
    });

    const { data: { subscription } } = supabase.auth.onAuthStateChange(
      async (event: AuthChangeEvent, session: Session | null) => {
        if (event === "SIGNED_OUT") {
          useAuthStore.getState().logout();
          return;
        }
        if (session?.user) {
          setUser(session.user);
          setAuthMode(null);
          loadUserProfile(session.user.id);
        }
      }
    );
    return () => subscription.unsubscribe();
  }, []);

  // Listen for auth modal open requests from other components
  useEffect(() => {
    const handler = (e: Event) => {
      const mode = (e as CustomEvent).detail as "login" | "signup";
      setAuthMode(mode);
    };
    window.addEventListener("open-auth", handler);
    return () => window.removeEventListener("open-auth", handler);
  }, []);

  return (
    <div className="flex flex-col h-screen bg-gray-50 dark:bg-gray-900 dark:text-gray-100">
      <Header />

      {/* Auth modal */}
      {authMode && (
        <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
          <div className="bg-white dark:bg-gray-800 rounded-xl shadow-2xl p-8 max-w-md w-full mx-4">
            {authMode === "login" ? (
              <LoginForm onSwitchToSignup={() => setAuthMode("signup")} onSuccess={() => setAuthMode(null)} />
            ) : (
              <SignupForm onSwitchToLogin={() => setAuthMode("login")} onSuccess={() => setAuthMode(null)} />
            )}
            <button
              onClick={() => setAuthMode(null)}
              className="mt-4 w-full text-center text-sm text-gray-400 hover:text-gray-600 dark:hover:text-gray-300"
            >
              Continue without account
            </button>
          </div>
        </div>
      )}

      {/* Main content area */}
      <div className="flex-1 flex flex-col overflow-hidden">
        {currentView === "grid" && (
          <>
            <DropZone />
            <PhotoGrid />
          </>
        )}

        {currentView === "preview" && <RenamePreview />}

        {currentView === "clusters" && <ClusterReviewPanel />}

        {currentView === "settings" && <Settings />}
      </div>

      {/* Bottom status bar */}
      <footer className="flex items-center justify-between px-6 py-2 border-t border-gray-200 dark:border-gray-700 bg-white dark:bg-gray-800 text-xs text-gray-500 dark:text-gray-400">
        <div className="flex items-center gap-4">
          <span>SceneStamp.AI v0.1.0</span>
          {photos.length > 0 && (
            <span>{photos.length} photos loaded</span>
          )}
        </div>
        <div className="flex items-center gap-3">
          <UsageMeter />
          {!isAuthenticated && (
            <button
              onClick={() => setAuthMode("signup")}
              className="text-blue-600 hover:underline"
            >
              Sign up
            </button>
          )}
        </div>
      </footer>
    </div>
  );
}

export default App;
