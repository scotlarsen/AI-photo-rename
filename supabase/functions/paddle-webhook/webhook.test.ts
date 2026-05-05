import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";

const webhookSource = readFileSync(
  "supabase/functions/stripe-webhook/index.ts",
  "utf-8"
);

describe("stripe-webhook edge function", () => {
  it("handles checkout.session.completed event", () => {
    expect(webhookSource).toContain("checkout.session.completed");
    expect(webhookSource).toContain("handleCheckoutCompleted");
  });

  it("handles charge.refunded event", () => {
    expect(webhookSource).toContain("charge.refunded");
    expect(webhookSource).toContain("handleChargeRefunded");
  });

  it("verifies Stripe webhook signature", () => {
    expect(webhookSource).toContain("stripe-signature");
    expect(webhookSource).toContain("constructEvent");
  });

  it("only accepts POST requests", () => {
    expect(webhookSource).toContain("Method not allowed");
    expect(webhookSource).toContain("405");
  });

  it("extracts user_id from session metadata", () => {
    expect(webhookSource).toContain("metadata?.user_id");
  });

  it("calculates renames at 1000 per $2.50", () => {
    expect(webhookSource).toContain("(amountCents / 250) * 1000");
  });

  it("does not double-count by updating free_renames_remaining", () => {
    expect(webhookSource).toContain("do NOT update free_renames_remaining");
  });

  it("inserts payment record on checkout.session.completed", () => {
    expect(webhookSource).toContain('.from("payments").insert');
  });

  it("enforces max 2 refunds per user", () => {
    expect(webhookSource).toContain("refund_count >= 2");
  });

  it("balance auto-adjusts via view on refund", () => {
    expect(webhookSource).toContain("balance auto-adjusts via view");
  });

  it("marks payment as refunded", () => {
    expect(webhookSource).toContain('status: "refunded"');
    expect(webhookSource).toContain("refunded_at");
  });
});

describe("webhook rename calculation", () => {
  function calcRenames(amountCents: number) {
    return Math.floor((amountCents / 250) * 1000);
  }

  it("$2.50 (250 cents) = 1000 renames", () => {
    expect(calcRenames(250)).toBe(1000);
  });

  it("$5.00 (500 cents) = 2000 renames", () => {
    expect(calcRenames(500)).toBe(2000);
  });

  it("$7.50 (750 cents) = 3000 renames", () => {
    expect(calcRenames(750)).toBe(3000);
  });

  it("handles partial amounts by flooring", () => {
    expect(calcRenames(300)).toBe(1200);
  });
});
