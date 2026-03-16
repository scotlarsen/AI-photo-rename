import { describe, it, expect } from "vitest";
import {
  estimateCost,
  formatCost,
  costSummary,
  INPUT_TOKENS_PER_PHOTO,
  OUTPUT_TOKENS_PER_PHOTO,
} from "./gemini-cost";

describe("gemini-cost", () => {
  describe("constants", () => {
    it("has expected token counts per photo", () => {
      // Image (258) + prompt (~80)
      expect(INPUT_TOKENS_PER_PHOTO).toBe(338);
      expect(OUTPUT_TOKENS_PER_PHOTO).toBe(15);
    });
  });

  describe("estimateCost", () => {
    it("returns 0 for 0 photos", () => {
      expect(estimateCost(0)).toBe(0);
    });

    it("returns a positive number for 1 photo", () => {
      const cost = estimateCost(1);
      expect(cost).toBeGreaterThan(0);
      // Should be roughly $0.00004 per photo
      expect(cost).toBeCloseTo(0.0000398, 6);
    });

    it("scales linearly with photo count", () => {
      const cost1 = estimateCost(1);
      const cost100 = estimateCost(100);
      expect(cost100).toBeCloseTo(cost1 * 100, 10);
    });

    it("estimates ~$0.04 for 1000 photos", () => {
      const cost = estimateCost(1000);
      expect(cost).toBeGreaterThan(0.03);
      expect(cost).toBeLessThan(0.05);
    });
  });

  describe("formatCost", () => {
    it("shows 4 decimal places for costs under $0.01", () => {
      expect(formatCost(0.0004)).toBe("$0.0004");
      expect(formatCost(0.0039)).toBe("$0.0039");
    });

    it("shows 2 decimal places for costs >= $0.01", () => {
      expect(formatCost(0.04)).toBe("$0.04");
      expect(formatCost(1.5)).toBe("$1.50");
    });

    it("formats zero", () => {
      expect(formatCost(0)).toBe("$0.0000");
    });
  });

  describe("costSummary", () => {
    it("includes photo count and estimated cost", () => {
      const summary = costSummary(100);
      expect(summary).toContain("100 photos");
      expect(summary).toContain("$");
      expect(summary).toMatch(/^~/);
    });

    it("uses singular for 1 photo", () => {
      const summary = costSummary(1);
      expect(summary).toContain("1 photo)");
      expect(summary).not.toContain("photos");
    });

    it("handles 0 photos", () => {
      const summary = costSummary(0);
      expect(summary).toContain("$0.0000");
      expect(summary).toContain("0 photos");
    });
  });
});
