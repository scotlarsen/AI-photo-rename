// Supabase Edge Function: Check Usage Balance
// Server-side validation of user's remaining renames
import { serve } from "https://deno.land/std@0.177.0/http/server.ts";
import { createClient } from "https://esm.sh/@supabase/supabase-js@2";

const SUPABASE_URL = Deno.env.get("SUPABASE_URL") || "";
const SUPABASE_SERVICE_KEY = Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") || "";

const supabase = createClient(SUPABASE_URL, SUPABASE_SERVICE_KEY);

serve(async (req) => {
  if (req.method !== "POST") {
    return new Response("Method not allowed", { status: 405 });
  }

  try {
    // Get user from auth header
    const authHeader = req.headers.get("Authorization");
    if (!authHeader) {
      return new Response("Unauthorized", { status: 401 });
    }

    const token = authHeader.replace("Bearer ", "");
    const { data: { user }, error: authError } = await supabase.auth.getUser(token);

    if (authError || !user) {
      return new Response("Unauthorized", { status: 401 });
    }

    // Get balance
    const { data: balance, error: balanceError } = await supabase
      .from("user_rename_balance")
      .select("available_renames")
      .eq("user_id", user.id)
      .single();

    if (balanceError) {
      throw balanceError;
    }

    const body = await req.json();
    const requestedCount = body.count || 0;

    const available = balance?.available_renames || 0;
    const allowed = Math.min(requestedCount, available);

    return new Response(
      JSON.stringify({
        available_renames: available,
        requested: requestedCount,
        allowed,
        needs_purchase: requestedCount > available,
      }),
      { headers: { "Content-Type": "application/json" } }
    );
  } catch (error) {
    return new Response(
      JSON.stringify({ error: (error as Error).message }),
      { status: 500, headers: { "Content-Type": "application/json" } }
    );
  }
});
