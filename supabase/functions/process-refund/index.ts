// Supabase Edge Function: Process Refund Request
// Allows users to request a refund (max 2 per account lifetime)
import { serve } from "https://deno.land/std@0.177.0/http/server.ts";
import { createClient } from "https://esm.sh/@supabase/supabase-js@2";
import Stripe from "https://esm.sh/stripe@14?target=deno";

const SUPABASE_URL = Deno.env.get("SUPABASE_URL") || "";
const SUPABASE_SERVICE_KEY = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") || "";
const STRIPE_SECRET_KEY = Deno.env.get("STRIPE_SECRET_KEY") || "";
const SUPABASE_ANON_KEY = Deno.env.get("SUPABASE_ANON_KEY") || "";

const stripe = new Stripe(STRIPE_SECRET_KEY, { apiVersion: "2024-06-20" });
const supabaseAdmin = createClient(SUPABASE_URL, SUPABASE_SERVICE_KEY);

serve(async (req) => {
  if (req.method !== "POST") {
    return new Response("Method not allowed", { status: 405 });
  }

  try {
    // Authenticate user
    const authHeader = req.headers.get("Authorization");
    if (!authHeader) {
      return jsonResponse({ error: "Unauthorized" }, 401);
    }

    const supabase = createClient(SUPABASE_URL, SUPABASE_ANON_KEY, {
      global: { headers: { Authorization: authHeader } },
    });
    const { data: { user }, error: authError } = await supabase.auth.getUser();
    if (authError || !user) {
      return jsonResponse({ error: "Unauthorized" }, 401);
    }

    const body = await req.json();
    const paymentId = body.payment_id;
    if (!paymentId) {
      return jsonResponse({ error: "payment_id is required" }, 400);
    }

    // Check refund limit
    const { data: profile, error: profileError } = await supabaseAdmin
      .from("profiles")
      .select("refund_count, free_renames_remaining")
      .eq("id", user.id)
      .single();

    if (profileError) {
      return jsonResponse({ error: "Failed to load profile" }, 500);
    }

    if (profile.refund_count >= 2) {
      return jsonResponse({
        error: "Maximum 2 refunds per account. You have used all your refunds."
      }, 403);
    }

    // Find the payment (must belong to this user and not already refunded)
    const { data: payment, error: paymentError } = await supabaseAdmin
      .from("payments")
      .select("*")
      .eq("id", paymentId)
      .eq("user_id", user.id)
      .eq("status", "completed")
      .single();

    if (paymentError || !payment) {
      return jsonResponse({ error: "Payment not found or already refunded" }, 404);
    }

    // Initiate refund via Stripe
    if (STRIPE_SECRET_KEY && payment.paddle_transaction_id) {
      try {
        // Get the payment intent from the checkout session
        const session = await stripe.checkout.sessions.retrieve(payment.paddle_transaction_id);
        const paymentIntentId = session.payment_intent as string;

        if (paymentIntentId) {
          await stripe.refunds.create({
            payment_intent: paymentIntentId,
            reason: "requested_by_customer",
          });
        }
      } catch (stripeErr) {
        console.error("Stripe refund failed:", stripeErr);
        return jsonResponse({ error: "Failed to process refund with payment provider" }, 502);
      }
    }

    // Mark payment as refunded
    await supabaseAdmin
      .from("payments")
      .update({
        status: "refunded",
        refunded_at: new Date().toISOString(),
      })
      .eq("id", payment.id);

    // Increment refund count (balance auto-adjusts via view since payment status changed)
    await supabaseAdmin
      .from("profiles")
      .update({
        refund_count: (profile.refund_count || 0) + 1,
      })
      .eq("id", user.id);

    const refundsRemaining = 2 - (profile.refund_count + 1);

    return jsonResponse({
      success: true,
      refunds_remaining: refundsRemaining,
      amount_refunded_cents: payment.amount_cents,
    });
  } catch (error) {
    console.error("Refund error:", error);
    return jsonResponse({ error: (error as Error).message }, 500);
  }
});

function jsonResponse(data: Record<string, unknown>, status = 200) {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}
