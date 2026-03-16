// Supabase Edge Function: Process Refund Request
// Allows users to request a refund (max 2 per account lifetime)
import { serve } from "https://deno.land/std@0.177.0/http/server.ts";
import { createClient } from "https://esm.sh/@supabase/supabase-js@2";

const SUPABASE_URL = Deno.env.get("SUPABASE_URL") || "";
const SUPABASE_SERVICE_KEY = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") || "";
const PADDLE_API_KEY = Deno.env.get("PADDLE_API_KEY") || "";
const PADDLE_API_URL = Deno.env.get("PADDLE_ENV") === "production"
  ? "https://api.paddle.com"
  : "https://sandbox-api.paddle.com";

const supabase = createClient(SUPABASE_URL, SUPABASE_SERVICE_KEY);

serve(async (req) => {
  if (req.method !== "POST") {
    return new Response("Method not allowed", { status: 405 });
  }

  try {
    // Authenticate user
    const authHeader = req.headers.get("Authorization");
    if (!authHeader) {
      return new Response("Unauthorized", { status: 401 });
    }

    const token = authHeader.replace("Bearer ", "");
    const { data: { user }, error: authError } = await supabase.auth.getUser(token);
    if (authError || !user) {
      return new Response("Unauthorized", { status: 401 });
    }

    const body = await req.json();
    const paymentId = body.payment_id;
    if (!paymentId) {
      return jsonResponse({ error: "payment_id is required" }, 400);
    }

    // Check refund limit
    const { data: profile, error: profileError } = await supabase
      .from("profiles")
      .select("refund_count")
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
    const { data: payment, error: paymentError } = await supabase
      .from("payments")
      .select("*")
      .eq("id", paymentId)
      .eq("user_id", user.id)
      .eq("status", "completed")
      .single();

    if (paymentError || !payment) {
      return jsonResponse({ error: "Payment not found or already refunded" }, 404);
    }

    // Initiate refund via Paddle API
    if (PADDLE_API_KEY && payment.paddle_transaction_id) {
      try {
        const paddleResponse = await fetch(
          `${PADDLE_API_URL}/transactions/${payment.paddle_transaction_id}/refund`,
          {
            method: "POST",
            headers: {
              "Authorization": `Bearer ${PADDLE_API_KEY}`,
              "Content-Type": "application/json",
            },
            body: JSON.stringify({ reason: "User requested refund" }),
          }
        );

        if (!paddleResponse.ok) {
          const errorBody = await paddleResponse.text();
          console.error("Paddle refund API error:", errorBody);
          return jsonResponse({ error: "Failed to process refund with payment provider" }, 502);
        }
      } catch (paddleErr) {
        console.error("Paddle refund request failed:", paddleErr);
        return jsonResponse({ error: "Failed to reach payment provider" }, 502);
      }
    }

    // Mark payment as refunded
    await supabase
      .from("payments")
      .update({
        status: "refunded",
        refunded_at: new Date().toISOString(),
      })
      .eq("id", payment.id);

    // Increment refund count
    await supabase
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
