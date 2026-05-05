// Stripe payment integration
// For desktop apps, we create a Checkout Session via Supabase edge function
// and open it in the user's default browser.

import { open as shellOpen } from "@tauri-apps/plugin-shell";
import { supabase } from "./supabase";

export async function openCheckout(
  userId: string,
  userEmail: string,
  onComplete?: () => void
) {
  // Get auth token
  const { data: { session } } = await supabase.auth.getSession();
  if (!session?.access_token) {
    throw new Error("Not authenticated");
  }

  // Create a Stripe Checkout Session via edge function
  const supabaseUrl = import.meta.env.VITE_SUPABASE_URL;
  const supabaseKey = import.meta.env.VITE_SUPABASE_ANON_KEY;
  const res = await fetch(`${supabaseUrl}/functions/v1/create-checkout`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "apikey": supabaseKey,
      "Authorization": `Bearer ${session.access_token}`,
    },
    body: JSON.stringify({ user_id: userId, email: userEmail }),
  });

  if (!res.ok) {
    const errText = await res.text();
    throw new Error(`Checkout failed (${res.status}): ${errText}`);
  }

  const data = await res.json();
  const url = data.url;
  if (!url) {
    throw new Error("No checkout URL returned");
  }

  // Open in the user's default browser
  await shellOpen(url);

  // Balance will refresh when user returns to the app.
  // Close the overlay after a short delay.
  if (onComplete) {
    setTimeout(onComplete, 2000);
  }
}
