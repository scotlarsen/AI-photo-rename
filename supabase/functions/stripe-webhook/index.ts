// Supabase Edge Function: Stripe Webhook Handler
// Handles checkout.session.completed and charge.refunded events
import { serve } from "https://deno.land/std@0.177.0/http/server.ts";
import { createClient } from "https://esm.sh/@supabase/supabase-js@2";
import Stripe from "https://esm.sh/stripe@14?target=deno";

const STRIPE_SECRET_KEY = Deno.env.get("STRIPE_SECRET_KEY") || "";
const STRIPE_WEBHOOK_SECRET = Deno.env.get("STRIPE_WEBHOOK_SECRET") || "";
const SUPABASE_URL = Deno.env.get("SUPABASE_URL") || "";
const SUPABASE_SERVICE_KEY = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") || "";

const stripe = new Stripe(STRIPE_SECRET_KEY, { apiVersion: "2024-06-20" });
const supabase = createClient(SUPABASE_URL, SUPABASE_SERVICE_KEY);

serve(async (req) => {
  if (req.method !== "POST") {
    return new Response("Method not allowed", { status: 405 });
  }

  try {
    const body = await req.text();
    const signature = req.headers.get("stripe-signature");

    // Verify webhook signature
    let event: Stripe.Event;
    if (STRIPE_WEBHOOK_SECRET && signature) {
      event = await stripe.webhooks.constructEventAsync(body, signature, STRIPE_WEBHOOK_SECRET);
    } else {
      event = JSON.parse(body) as Stripe.Event;
    }

    if (event.type === "checkout.session.completed") {
      await handleCheckoutCompleted(event.data.object as Stripe.Checkout.Session);
    } else if (event.type === "charge.refunded") {
      await handleChargeRefunded(event.data.object as Stripe.Charge);
    }

    return new Response(JSON.stringify({ received: true }), {
      headers: { "Content-Type": "application/json" },
    });
  } catch (error) {
    console.error("Webhook error:", error);
    return new Response(
      JSON.stringify({ error: (error as Error).message }),
      { status: 400, headers: { "Content-Type": "application/json" } }
    );
  }
});

async function handleCheckoutCompleted(session: Stripe.Checkout.Session) {
  const userId = session.metadata?.user_id;
  if (!userId) {
    console.error("No user_id in session metadata");
    return;
  }

  const amountCents = session.amount_total || 250;
  // 1000 renames per $2.50 (250 cents)
  const renamesPurchased = Math.floor((amountCents / 250) * 1000);

  // Record payment
  const { error } = await supabase.from("payments").insert({
    user_id: userId,
    paddle_transaction_id: session.id, // reusing column for Stripe session ID
    amount_cents: amountCents,
    currency: session.currency?.toUpperCase() || "USD",
    renames_purchased: renamesPurchased,
    status: "completed",
  });

  if (error) {
    console.error("Failed to insert payment:", error);
    return;
  }

  // Note: The user_rename_balance view automatically includes payments,
  // so we do NOT update free_renames_remaining here to avoid double-counting.
}

async function handleChargeRefunded(charge: Stripe.Charge) {
  // Find payment by Stripe payment intent
  const paymentIntentId = charge.payment_intent as string;

  // Look up the checkout session that created this payment
  const sessions = await stripe.checkout.sessions.list({
    payment_intent: paymentIntentId,
    limit: 1,
  });

  const session = sessions.data[0];
  if (!session?.metadata?.user_id) {
    console.error("Could not find user for refunded charge");
    return;
  }

  const userId = session.metadata.user_id;

  // Find our payment record
  const { data: payment } = await supabase
    .from("payments")
    .select("*")
    .eq("paddle_transaction_id", session.id)
    .eq("status", "completed")
    .single();

  if (!payment) {
    console.error("Payment record not found for session:", session.id);
    return;
  }

  // Check refund limit
  const { data: profile } = await supabase
    .from("profiles")
    .select("refund_count, free_renames_remaining")
    .eq("id", userId)
    .single();

  if (profile && profile.refund_count >= 2) {
    console.error("User exceeded maximum refund limit:", userId);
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

  // Increment refund count (balance auto-adjusts via view since payment status changed)
  await supabase
    .from("profiles")
    .update({
      refund_count: (profile?.refund_count || 0) + 1,
    })
    .eq("id", userId);
}
