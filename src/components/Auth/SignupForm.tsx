import { useState } from "react";
import { AIConsentDialog, AI_CONSENT_VERSION } from "./AIConsentDialog";
import { useAuthStore } from "../../stores/authStore";
import { signUp, updateAiConsent } from "../../lib/supabase";

interface SignupFormProps {
  onSwitchToLogin: () => void;
}

export function SignupForm({ onSwitchToLogin }: SignupFormProps) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [showConsent, setShowConsent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const { setUser, setAiConsentGiven } = useAuthStore();

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);

    if (password !== confirmPassword) {
      setError("Passwords do not match");
      return;
    }

    if (password.length < 8) {
      setError("Password must be at least 8 characters");
      return;
    }

    // Show AI consent dialog before creating account
    setShowConsent(true);
  };

  const handleConsent = async () => {
    setShowConsent(false);
    setLoading(true);
    setError(null);

    try {
      const data = await signUp(email, password);
      if (data.user) {
        // Record AI consent
        await updateAiConsent(data.user.id, AI_CONSENT_VERSION);
        setUser(data.user);
        setAiConsentGiven(true);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Signup failed");
    } finally {
      setLoading(false);
    }
  };

  const handleDecline = () => {
    setShowConsent(false);
    setError(
      "AI processing consent is required to use SceneStamp.AI. " +
        "The app analyzes your photos using AI to generate descriptive filenames. " +
        "Without consent, we cannot provide this service."
    );
  };

  return (
    <>
      <div className="max-w-md w-full mx-auto">
        <h2 className="text-2xl font-bold text-gray-900 mb-1">
          Create Account
        </h2>
        <p className="text-sm text-gray-500 mb-6">
          Sign up to start renaming your photos with AI
        </p>

        <form onSubmit={handleSubmit} className="space-y-4">
          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              Email
            </label>
            <input
              type="email"
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              required
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500"
              placeholder="you@example.com"
            />
          </div>

          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              Password
            </label>
            <input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
              minLength={8}
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500"
              placeholder="At least 8 characters"
            />
          </div>

          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              Confirm Password
            </label>
            <input
              type="password"
              value={confirmPassword}
              onChange={(e) => setConfirmPassword(e.target.value)}
              required
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500"
              placeholder="Confirm your password"
            />
          </div>

          {error && (
            <div className="p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={loading}
            className="w-full py-2.5 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 transition-colors"
          >
            {loading ? "Creating account..." : "Sign Up"}
          </button>
        </form>

        <p className="mt-4 text-center text-sm text-gray-500">
          Already have an account?{" "}
          <button
            onClick={onSwitchToLogin}
            className="text-blue-600 hover:underline font-medium"
          >
            Log in
          </button>
        </p>
      </div>

      {showConsent && (
        <AIConsentDialog
          onConsent={handleConsent}
          onDecline={handleDecline}
        />
      )}
    </>
  );
}
