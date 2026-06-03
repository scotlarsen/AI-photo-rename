import { describe, it, expect } from "vitest";
import { readFileSync } from "fs";
import { join } from "path";

/**
 * Structural tests for the re-Generate AI descriptions affordance.
 *
 * After the first successful Generate pass on a folder, every visible photo
 * has an ai_description and the original "Generate AI descriptions?" banner
 * disappears — leaving the user with no way to ask for fresh captions. This
 * feature re-uses the same banner but relabels the button to
 * "re-Generate (N photos)" and warns the user that re-generating will
 * decrement their remaining-renames balance (since each Gemini call costs
 * real money).
 */
describe("RenamePreview re-Generate banner", () => {
  const source = readFileSync(
    join(__dirname, "RenamePreview.tsx"),
    "utf-8",
  );

  it("computes whether all target photos already have an ai_description", () => {
    // The component needs a derived flag to choose between Generate vs
    // re-Generate semantics. We assert it's tracked so the label / handler
    // can branch on it.
    expect(source).toMatch(/allCaptioned|isRegenerate/);
  });

  it("button label switches to 're-Generate' when all photos are already captioned", () => {
    expect(source).toContain("re-Generate");
  });

  it("warns the user that re-Generate will decrement the renames balance", () => {
    expect(source.toLowerCase()).toMatch(/decrement|deduct|use.*renames|count against/);
  });

  it("re-Generate handler clears existing ai_description before re-running", () => {
    // Otherwise generateAiDescriptions() filters them out and does nothing.
    expect(source).toMatch(/ai_description:\s*null|ai_description:\s*undefined/);
  });

  it("re-Generate handler deducts from the rename balance", () => {
    // Mirrors handleExecute's pattern: recordUsage for authed users,
    // addOfflineUsage as fallback, and update the cached balance.
    expect(source).toMatch(/recordUsage|addOfflineUsage|setRenameBalance/);
  });
});
