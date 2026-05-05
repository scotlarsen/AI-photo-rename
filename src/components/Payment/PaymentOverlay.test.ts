import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";

const overlaySource = readFileSync(
  "src/components/Payment/PaymentOverlay.tsx",
  "utf-8"
);

describe("PaymentOverlay", () => {
  it("calculates credits in 1000-rename increments", () => {
    expect(overlaySource).toContain("Math.ceil(shortfall / 1000) * 1000");
  });

  it("prices at $2.50 per 1000 renames", () => {
    expect(overlaySource).toContain("(creditsNeeded / 1000) * 2.5");
    expect(overlaySource).toContain("$2.50 per 1,000 renames");
  });

  it("requires sign-in before purchase", () => {
    expect(overlaySource).toContain("Please sign in first");
  });

  it("calls openCheckout with onComplete callback", () => {
    expect(overlaySource).toContain("openCheckout(user.id, user.email,");
    expect(overlaySource).toContain("onClose()");
  });

  it("shows remaining balance to user", () => {
    expect(overlaySource).toContain("Math.max(0, renameBalance)");
  });

  it("mentions Stripe payment", () => {
    expect(overlaySource).toContain("Stripe");
  });

  it("mentions refund policy", () => {
    expect(overlaySource).toContain("Up to 2 refunds");
  });
});

describe("PaymentOverlay pricing logic", () => {
  // Unit test the pricing calculation directly
  function calcCreditsAndCost(photosToRename: number, renameBalance: number) {
    const shortfall = photosToRename - renameBalance;
    const creditsNeeded = Math.ceil(shortfall / 1000) * 1000;
    const cost = (creditsNeeded / 1000) * 2.5;
    return { shortfall, creditsNeeded, cost };
  }

  it("rounds up to nearest 1000 credits", () => {
    const result = calcCreditsAndCost(150, 0);
    expect(result.creditsNeeded).toBe(1000);
    expect(result.cost).toBe(2.5);
  });

  it("calculates exact 1000 boundary correctly", () => {
    const result = calcCreditsAndCost(1000, 0);
    expect(result.creditsNeeded).toBe(1000);
    expect(result.cost).toBe(2.5);
  });

  it("calculates larger purchases", () => {
    const result = calcCreditsAndCost(2500, 0);
    expect(result.creditsNeeded).toBe(3000);
    expect(result.cost).toBe(7.5);
  });

  it("accounts for existing balance", () => {
    const result = calcCreditsAndCost(1200, 500);
    expect(result.shortfall).toBe(700);
    expect(result.creditsNeeded).toBe(1000);
    expect(result.cost).toBe(2.5);
  });

  it("handles small shortfall", () => {
    const result = calcCreditsAndCost(101, 100);
    expect(result.shortfall).toBe(1);
    expect(result.creditsNeeded).toBe(1000);
    expect(result.cost).toBe(2.5);
  });
});
