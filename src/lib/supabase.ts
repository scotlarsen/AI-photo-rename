import { createClient } from "@supabase/supabase-js";

// These will be configured via environment variables or settings
const SUPABASE_URL = import.meta.env.VITE_SUPABASE_URL || "";
const SUPABASE_ANON_KEY = import.meta.env.VITE_SUPABASE_ANON_KEY || "";

export const supabase = createClient(SUPABASE_URL, SUPABASE_ANON_KEY);

// Auth helpers
export async function signUp(email: string, password: string) {
  const { data, error } = await supabase.auth.signUp({
    email,
    password,
    options: {
      // Use OTP code instead of magic link — works in desktop apps
      // where email links would open a browser instead of the app
      emailRedirectTo: undefined,
    },
  });
  if (error) throw error;
  return data;
}

export async function verifyOtp(email: string, token: string) {
  const { data, error } = await supabase.auth.verifyOtp({
    email,
    token,
    type: "signup",
  });
  if (error) throw error;
  return data;
}

export async function resendVerification(email: string) {
  const { error } = await supabase.auth.resend({
    type: "signup",
    email,
  });
  if (error) throw error;
}

export async function signIn(email: string, password: string) {
  const { data, error } = await supabase.auth.signInWithPassword({
    email,
    password,
  });
  if (error) throw error;
  return data;
}

export async function signOut() {
  const { error } = await supabase.auth.signOut();
  if (error) throw error;
}

/**
 * Trigger a password-reset email. We use the OTP-code flow (not the magic
 * link) for the same reason signup does: a desktop app can't receive a
 * browser redirect, so the user enters the emailed 6-digit code in-app.
 *
 * Requires the Supabase "Reset Password" email template to render the code
 * via `{{ .Token }}` — the default template only renders the magic link.
 */
export async function requestPasswordReset(email: string) {
  const { error } = await supabase.auth.resetPasswordForEmail(email);
  if (error) throw error;
}

/**
 * Verify the recovery OTP code emailed by requestPasswordReset. On success
 * Supabase establishes a recovery session, which authorizes updatePassword.
 */
export async function verifyPasswordResetOtp(email: string, token: string) {
  const { data, error } = await supabase.auth.verifyOtp({
    email,
    token,
    type: "recovery",
  });
  if (error) throw error;
  return data;
}

/**
 * Set a new password for the currently-authenticated (recovery) session.
 * Must be called after verifyPasswordResetOtp succeeds.
 */
export async function updatePassword(newPassword: string) {
  const { data, error } = await supabase.auth.updateUser({
    password: newPassword,
  });
  if (error) throw error;
  return data;
}

export async function getCurrentUser() {
  const {
    data: { user },
  } = await supabase.auth.getUser();
  return user;
}

// Profile helpers
export async function getProfile(userId: string) {
  const { data, error } = await supabase
    .from("profiles")
    .select("*")
    .eq("id", userId)
    .single();
  if (error) throw error;
  return data;
}

export async function updateAiConsent(
  userId: string,
  consentVersion: string
) {
  const { error } = await supabase
    .from("profiles")
    .update({
      ai_consent_given: true,
      ai_consent_timestamp: new Date().toISOString(),
      ai_consent_version: consentVersion,
    })
    .eq("id", userId);
  if (error) throw error;
}

// Usage helpers
export async function getRenameBalance(userId: string): Promise<number> {
  const { data, error } = await supabase
    .from("user_rename_balance")
    .select("available_renames")
    .eq("user_id", userId)
    .single();
  if (error) throw error;
  return data?.available_renames ?? 0;
}

export async function recordUsage(
  userId: string,
  renameCount: number,
  sessionId: string
) {
  const { error: usageError } = await supabase
    .from("usage_records")
    .insert({ user_id: userId, rename_count: renameCount, session_id: sessionId });
  if (usageError) throw usageError;

  // Update total in profile
  const { error: profileError } = await supabase.rpc("increment_usage", {
    p_user_id: userId,
    p_count: renameCount,
  });
  if (profileError) {
    // Fallback: direct update
    const profile = await getProfile(userId);
    await supabase
      .from("profiles")
      .update({
        total_renames_used: (profile.total_renames_used || 0) + renameCount,
        free_renames_remaining: Math.max(
          0,
          (profile.free_renames_remaining || 0) - renameCount
        ),
      })
      .eq("id", userId);
  }
}

// Payment helpers
export async function getPaymentHistory(userId: string) {
  const { data, error } = await supabase
    .from("payments")
    .select("*")
    .eq("user_id", userId)
    .order("created_at", { ascending: false });
  if (error) throw error;
  return data;
}

export async function requestRefund(paymentId: string): Promise<{
  success: boolean;
  refunds_remaining: number;
  amount_refunded_cents: number;
  error?: string;
}> {
  const { data: { session } } = await supabase.auth.getSession();
  if (!session?.access_token) throw new Error("Not authenticated");

  const response = await supabase.functions.invoke("process-refund", {
    body: { payment_id: paymentId },
    headers: { Authorization: `Bearer ${session.access_token}` },
  });

  if (response.error) throw response.error;
  return response.data;
}
