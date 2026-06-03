import { useState } from "react";
import {
  requestPasswordReset,
  verifyPasswordResetOtp,
  updatePassword,
} from "../../lib/supabase";
import { useAuthStore } from "../../stores/authStore";
import { friendlyAuthError } from "../../lib/authErrors";

interface ForgotPasswordFormProps {
  onBackToLogin: () => void;
}

type Step = "request" | "reset";

export function ForgotPasswordForm({ onBackToLogin }: ForgotPasswordFormProps) {
  const [step, setStep] = useState<Step>("request");
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [resendCooldown, setResendCooldown] = useState(false);
  const { setUser, setRecovering } = useAuthStore();

  const handleRequest = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);
    try {
      await requestPasswordReset(email);
      setStep("reset");
    } catch (err) {
      setError(friendlyAuthError(err));
    } finally {
      setLoading(false);
    }
  };

  const handleResend = async () => {
    setResendCooldown(true);
    setError(null);
    try {
      await requestPasswordReset(email);
    } catch (err) {
      setError(friendlyAuthError(err));
    }
    setTimeout(() => setResendCooldown(false), 60000);
  };

  const handleReset = async (e: React.FormEvent) => {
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

    setLoading(true);
    // Hold the auth gate open: verifyPasswordResetOtp creates a session, which
    // would otherwise close the gate before we've set the new password.
    setRecovering(true);
    try {
      await verifyPasswordResetOtp(email, code.trim());
      const { user } = await updatePassword(password);
      // The recovery session is now the user's live session — sign them in.
      if (user) setUser(user);
      setRecovering(false);
    } catch (err) {
      setRecovering(false);
      setError(friendlyAuthError(err));
    } finally {
      setLoading(false);
    }
  };

  // Step 2: enter the emailed code and choose a new password.
  if (step === "reset") {
    return (
      <div className="max-w-md w-full mx-auto">
        <h2 className="text-2xl font-bold text-gray-900 mb-1">
          Set a New Password
        </h2>
        <p className="text-sm text-gray-500 mb-6">
          We sent a reset code to <strong>{email}</strong>. Enter it below
          along with your new password.
        </p>

        <form onSubmit={handleReset} className="space-y-4">
          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              Reset Code
            </label>
            <input
              type="text"
              value={code}
              onChange={(e) =>
                setCode(e.target.value.replace(/\D/g, "").slice(0, 8))
              }
              required
              maxLength={8}
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500 text-center text-2xl tracking-widest font-mono"
              placeholder="Enter code"
              autoFocus
            />
          </div>

          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              New Password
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
              Confirm New Password
            </label>
            <input
              type="password"
              value={confirmPassword}
              onChange={(e) => setConfirmPassword(e.target.value)}
              required
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500"
              placeholder="Confirm your new password"
            />
          </div>

          {error && (
            <div className="p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={loading || code.length < 6 || !password}
            className="w-full py-2.5 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 transition-colors"
          >
            {loading ? "Updating..." : "Reset password & sign in"}
          </button>
        </form>

        <div className="mt-4 flex items-center justify-between text-sm">
          <button
            onClick={handleResend}
            disabled={resendCooldown}
            className="text-blue-600 hover:underline font-medium disabled:text-gray-400 disabled:no-underline"
          >
            {resendCooldown ? "Code sent — check your email" : "Resend code"}
          </button>
          <button
            onClick={onBackToLogin}
            className="text-gray-500 hover:text-gray-700"
          >
            Back to Log In
          </button>
        </div>
      </div>
    );
  }

  // Step 1: request a reset code.
  return (
    <div className="max-w-md w-full mx-auto">
      <h2 className="text-2xl font-bold text-gray-900 mb-1">Reset Password</h2>
      <p className="text-sm text-gray-500 mb-6">
        Enter the email associated with your account. We'll send you a code to
        reset your password.
      </p>

      <form onSubmit={handleRequest} className="space-y-4">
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

        {error && (
          <div className="p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700">
            {error}
          </div>
        )}

        <button
          type="submit"
          disabled={loading || !email}
          className="w-full py-2.5 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 transition-colors"
        >
          {loading ? "Sending..." : "Send reset code"}
        </button>
      </form>

      <p className="mt-4 text-center text-sm text-gray-500">
        <button
          onClick={onBackToLogin}
          className="text-blue-600 hover:underline font-medium"
        >
          Back to Log In
        </button>
      </p>
    </div>
  );
}
