import { useState } from "react";
import { AIConsentDialog, AI_CONSENT_VERSION } from "./AIConsentDialog";
import { useAuthStore } from "../../stores/authStore";
import { signUp, updateAiConsent, verifyOtp, resendVerification } from "../../lib/supabase";
import { friendlyAuthError } from "../../lib/authErrors";

interface SignupFormProps {
  onSwitchToLogin: () => void;
  onSuccess?: () => void;
}

export function SignupForm({ onSwitchToLogin, onSuccess }: SignupFormProps) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [showConsent, setShowConsent] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [pendingVerification, setPendingVerification] = useState(false);
  const [otpCode, setOtpCode] = useState("");
  const [resendCooldown, setResendCooldown] = useState(false);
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
      if (data.user && !data.session) {
        // Email confirmation is enabled — show OTP input
        setPendingVerification(true);
      } else if (data.user && data.session) {
        // Email confirmation is disabled — sign in directly
        await updateAiConsent(data.user.id, AI_CONSENT_VERSION);
        setUser(data.user);
        setAiConsentGiven(true);
        onSuccess?.();
      }
    } catch (err) {
      setError(friendlyAuthError(err));
    } finally {
      setLoading(false);
    }
  };

  const handleVerifyOtp = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);

    try {
      const data = await verifyOtp(email, otpCode.trim());
      if (data.user) {
        await updateAiConsent(data.user.id, AI_CONSENT_VERSION);
        setUser(data.user);
        setAiConsentGiven(true);
        onSuccess?.();
      }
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
      await resendVerification(email);
    } catch (err) {
      setError(friendlyAuthError(err));
    }

    // 60-second cooldown
    setTimeout(() => setResendCooldown(false), 60000);
  };

  const handleDecline = () => {
    setShowConsent(false);
    setError(
      "AI processing consent is required to use SceneStamp.AI. " +
        "The app analyzes your photos using AI to generate descriptive filenames. " +
        "Without consent, we cannot provide this service."
    );
  };

  // Verification code screen
  if (pendingVerification) {
    return (
      <div className="max-w-md w-full mx-auto">
        <h2 className="text-2xl font-bold text-gray-900 mb-1">
          Verify Your Email
        </h2>
        <p className="text-sm text-gray-500 mb-6">
          We sent a verification code to <strong>{email}</strong>. Enter it
          below to complete signup.
        </p>

        <form onSubmit={handleVerifyOtp} className="space-y-4">
          <div>
            <label className="block text-sm font-medium text-gray-700 mb-1">
              Verification Code
            </label>
            <input
              type="text"
              value={otpCode}
              onChange={(e) => setOtpCode(e.target.value.replace(/\D/g, "").slice(0, 8))}
              required
              maxLength={8}
              className="w-full px-3 py-2 border border-gray-300 rounded-md focus:outline-none focus:ring-2 focus:ring-blue-500 text-center text-2xl tracking-widest font-mono"
              placeholder="Enter code"
              autoFocus
            />
          </div>

          {error && (
            <div className="p-3 bg-red-50 border border-red-200 rounded-md text-sm text-red-700">
              {error}
            </div>
          )}

          <button
            type="submit"
            disabled={loading || otpCode.length < 6 || otpCode.length > 8}
            className="w-full py-2.5 text-sm font-medium text-white bg-blue-600 rounded-md hover:bg-blue-700 disabled:opacity-50 transition-colors"
          >
            {loading ? "Verifying..." : "Verify & Continue"}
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
            onClick={() => {
              setPendingVerification(false);
              setOtpCode("");
              setError(null);
            }}
            className="text-gray-500 hover:text-gray-700"
          >
            Back
          </button>
        </div>
      </div>
    );
  }

  // Signup form screen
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
