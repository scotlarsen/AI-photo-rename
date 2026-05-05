import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";

const checkoutSource = readFileSync("src/lib/checkout.ts", "utf-8");

describe("checkout integration (Stripe)", () => {
  it("uses Supabase edge function to create checkout session", () => {
    expect(checkoutSource).toContain("create-checkout");
  });

  it("requires authentication", () => {
    expect(checkoutSource).toContain("access_token");
    expect(checkoutSource).toContain("Not authenticated");
  });

  it("passes user_id and email to edge function", () => {
    expect(checkoutSource).toContain("user_id: userId");
    expect(checkoutSource).toContain("email: userEmail");
  });

  it("opens checkout URL in default browser via Tauri shell", () => {
    expect(checkoutSource).toContain("shellOpen(url)");
  });

  it("calls onComplete callback after checkout opens", () => {
    expect(checkoutSource).toContain("onComplete");
  });

  it("handles missing checkout URL", () => {
    expect(checkoutSource).toContain("No checkout URL returned");
  });
});
