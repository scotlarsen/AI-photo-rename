import { useState } from "react";
import { useAuthStore } from "../../stores/authStore";
import { signIn, getProfile, getRenameBalance } from "../../lib/supabase";
import { friendlyAuthError } from "../../lib/authErrors";

interface LoginFormProps {
  onSwitchToSignup: () => void;
  onForgotPassword?: () => void;
  onSuccess?: () => void;
}

export function LoginForm({ onSwitchToSignup, onForgotPassword, onSuccess }: LoginFormProps) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const { setUser, setAiConsentGiven, setRenameBalance } = useAuthStore();

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);

    try {
      const data = await signIn(email, password);
      if (data.user) {
        setUser(data.user);
        onSuccess?.();

        // Load profile data in background — don't block modal close
        const userId = data.user.id;
        getProfile(userId)
          .then((profile) => setAiConsentGiven(profile.ai_consent_given))
          .catch((err) => console.warn("Failed to load profile:", err));
        getRenameBalance(userId)
          .then((balance) => setRenameBalance(balance))
          .catch((err) => console.warn("Failed to load balance:", err));
      }
    } catch (err) {
      setError(friendlyAuthError(err));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="max-w-md w-full mx-auto">
      <h2 className="text-2xl font-bold text-gray-900 mb-1">Welcome Back</h2>
      <p className="text-sm text-gray-500 mb-6">
        Log in to your SceneStamp.AI account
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
            className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500"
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
          {loading ? "Logging in..." : "Log In"}
        </button>
      </form>

      {onForgotPassword && (
        <p className="mt-3 text-center text-sm">
          <button
            onClick={onForgotPassword}
            className="text-gray-500 hover:text-gray-700 hover:underline"
          >
            Forgot password?
          </button>
        </p>
      )}

      <p className="mt-4 text-center text-sm text-gray-500">
        Don't have an account?{" "}
        <button
          onClick={onSwitchToSignup}
          className="text-blue-600 hover:underline font-medium"
        >
          Sign up
        </button>
      </p>
    </div>
  );
}
