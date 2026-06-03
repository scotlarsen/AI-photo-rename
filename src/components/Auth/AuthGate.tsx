import { useState } from "react";
import { LoginForm } from "./LoginForm";
import { SignupForm } from "./SignupForm";
import { ForgotPasswordForm } from "./ForgotPasswordForm";

type Mode = "login" | "signup" | "forgot";

export function AuthGate() {
  const [mode, setMode] = useState<Mode>("login");

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-gray-50 dark:bg-gray-900 px-4">
      <div className="w-full max-w-md">
        <div className="text-center mb-6">
          <h1 className="text-3xl font-bold text-gray-900 dark:text-gray-100">
            SceneStamp.AI
          </h1>
          <p className="mt-1 text-sm text-gray-500 dark:text-gray-400">
            AI-powered photo renaming
          </p>
        </div>

        <div className="bg-white dark:bg-gray-800 rounded-xl shadow-2xl p-8">
          {mode === "login" && (
            <LoginForm
              onSwitchToSignup={() => setMode("signup")}
              onForgotPassword={() => setMode("forgot")}
            />
          )}
          {mode === "signup" && (
            <SignupForm onSwitchToLogin={() => setMode("login")} />
          )}
          {mode === "forgot" && (
            <ForgotPasswordForm onBackToLogin={() => setMode("login")} />
          )}
        </div>
      </div>
    </div>
  );
}
