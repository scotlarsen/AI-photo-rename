/** Map cryptic Supabase/auth error messages to user-friendly text */
const ERROR_MAP: Array<[RegExp, string]> = [
  [/email rate limit exceeded/i, "Too many signup attempts. Please wait a minute and try again."],
  [/user already registered/i, "An account with this email already exists. Try logging in instead."],
  [/invalid login credentials/i, "Incorrect email or password. Please try again."],
  [/email not confirmed/i, "Please check your inbox and confirm your email before logging in."],
  [/otp.*expired|token.*expired/i, "That code has expired. Please request a new one."],
  [/otp.*invalid|invalid.*otp/i, "Invalid verification code. Please check and try again."],
  [/password.*too short/i, "Password must be at least 8 characters."],
  [/network/i, "Unable to connect. Please check your internet connection and try again."],
];

export function friendlyAuthError(err: unknown): string {
  const message = err instanceof Error ? err.message : String(err);

  for (const [pattern, friendly] of ERROR_MAP) {
    if (pattern.test(message)) return friendly;
  }

  return message;
}
