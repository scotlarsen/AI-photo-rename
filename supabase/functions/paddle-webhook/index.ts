// Supabase Edge Function: Paddle Webhook Handler
// Handles transaction.completed and transaction.refunded events
import { serve } from "https://deno.land/std@0.177.0/http/server.ts";
import { createClient } from "https://esm.sh/@supabase/supabase-js@2";

const PADDLE_WEBHOOK_SECRET = Deno.env.get("PADDLE_WEBHOOK_SECRET") || "";
const SUPABASE_URL = Deno.env.get("SUPABASE_URL") || "";
const SUPABASE_SERVICE_KEY = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") || "";

const supabase = createClient(SUPABASE_URL, SUPABASE_SERVICE_KEY);

/** Verify Paddle webhook signature (Paddle v2 notification verification) */
async function verifyPaddleSignature(
  rawBody: string,
  signature: string | null
): Promise<boolean> {
  if (!PADDLE_WEBHOOK_SECRET || !signature) return false;

  // Paddle v2 sends: ts=TIMESTAMP;h1=HASH
  const parts = Object.fromEntries(
    signature.split(";").map((p) => {
      const [k, ...v] = p.split("=");
      return [k, v.join("=")];
    })
  );

  const ts = parts["ts"];
  const h1 = parts["h1"];
  if (!ts || !h1) return false;

  // Reconstruct signed payload: ts:rawBody
  const signedPayload = `${ts}:${rawBody}`;
  const encoder = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    encoder.encode(PADDLE_WEBHOOK_SECRET),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const sig = await crypto.subtle.sign("HMAC", key, encoder.encode(signedPayload));
  const expectedHash = Array.from(new Uint8Array(sig))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");

  return expectedHash === h1;
}

serve(async (req) => {
  if (req.method !== "POST") {
    return new Response("Method not allowed", { status: 405 });
  }

  try {
    const rawBody = await req.text();
    const paddleSignature = req.headers.get("Paddle-Signature");

    // Verify webhook signature
    if (PADDLE_WEBHOOK_SECRET) {
      const valid = await verifyPaddleSignature(rawBody, paddleSignature);
      if (!valid) {
        console.error("Invalid Paddle webhook signature");
        return new Response("Invalid signature", { status: 401 });
      }
    }

    const body = JSON.parse(rawBody);
    const eventType = body.event_type;

    if (eventType === "transaction.completed") {
      await handleTransactionCompleted(body.data);
    } else if (eventType === "transaction.refunded") {
      await handleTransactionRefunded(body.data);
    }

    return new Response(JSON.stringify({ received: true }), {
      headers: { "Content-Type": "application/json" },
    });
  } catch (error) {
    console.error("Webhook error:", error);
    return new Response(
      JSON.stringify({ error: (error as Error).message }),
      { status: 500, headers: { "Content-Type": "application/json" } }
    );
  }
});

async function handleTransactionCompleted(data: Record<string, unknown>) {
  const transactionId = data.id as string;
  const customData = data.custom_data as Record<string, string>;
  const userId = customData?.user_id;

  if (!userId) {
    console.error("No user_id in transaction custom_data");
    return;
  }

  const totalAmount = (data.details as Record<string, unknown>)?.totals as Record<string, unknown>;
  const amountCents = parseInt(totalAmount?.total as string || "250", 10);

  // 1000 renames per $2.50
  const renamesPurchased = Math.floor((amountCents / 250) * 1000);

  const { error } = await supabase.from("payments").insert({
    user_id: userId,
    paddle_transaction_id: transactionId,
    amount_cents: amountCents,
    currency: (data.currency_code as string) || "USD",
    renames_purchased: renamesPurchased,
    status: "completed",
  });

  if (error) {
    console.error("Failed to insert payment:", error);
    return;
  }

  // Credit the user's rename balance
  const { data: profile } = await supabase
    .from("profiles")
    .select("free_renames_remaining")
    .eq("id", userId)
    .single();

  await supabase
    .from("profiles")
    .update({
      free_renames_remaining: (profile?.free_renames_remaining || 0) + renamesPurchased,
    })
    .eq("id", userId);
}

async function handleTransactionRefunded(data: Record<string, unknown>) {
  const transactionId = data.id as string;

  // Find the payment
  const { data: payment, error: findError } = await supabase
    .from("payments")
    .select("*, profiles(*)")
    .eq("paddle_transaction_id", transactionId)
    .single();

  if (findError || !payment) {
    console.error("Payment not found for refund:", transactionId);
    return;
  }

  // Check refund limit (max 2 per user)
  const { data: profile } = await supabase
    .from("profiles")
    .select("refund_count")
    .eq("id", payment.user_id)
    .single();

  if (profile && profile.refund_count >= 2) {
    console.error("User exceeded maximum refund limit:", payment.user_id);
    return;
  }

  // Mark payment as refunded
  await supabase
    .from("payments")
    .update({
      status: "refunded",
      refunded_at: new Date().toISOString(),
    })
    .eq("id", payment.id);

  // Increment refund count and deduct refunded renames
  const { data: currentProfile } = await supabase
    .from("profiles")
    .select("free_renames_remaining")
    .eq("id", payment.user_id)
    .single();

  await supabase
    .from("profiles")
    .update({
      refund_count: (profile?.refund_count || 0) + 1,
      free_renames_remaining: Math.max(
        0,
        (currentProfile?.free_renames_remaining || 0) - (payment.renames_purchased || 0)
      ),
    })
    .eq("id", payment.user_id);
}
