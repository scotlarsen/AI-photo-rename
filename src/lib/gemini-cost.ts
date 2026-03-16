/**
 * Gemini 2.0 Flash cost estimation for development tracking.
 *
 * Pricing (as of 2025):
 *   Input:  $0.10 per 1M tokens
 *   Output: $0.40 per 1M tokens
 *
 * Each image ≈ 258 tokens at standard resolution (resized to 1024px).
 * Prompt text ≈ 80 tokens. Output caption ≈ 15 tokens.
 */

const INPUT_COST_PER_TOKEN = 0.10 / 1_000_000;
const OUTPUT_COST_PER_TOKEN = 0.40 / 1_000_000;

const IMAGE_TOKENS = 258;
const PROMPT_TOKENS = 80;
const OUTPUT_TOKENS = 15;

/** Estimated input tokens per photo (image + prompt). */
export const INPUT_TOKENS_PER_PHOTO = IMAGE_TOKENS + PROMPT_TOKENS;

/** Estimated output tokens per photo (caption). */
export const OUTPUT_TOKENS_PER_PHOTO = OUTPUT_TOKENS;

/** Estimated cost in USD for captioning a given number of photos. */
export function estimateCost(photoCount: number): number {
  const inputCost = photoCount * INPUT_TOKENS_PER_PHOTO * INPUT_COST_PER_TOKEN;
  const outputCost = photoCount * OUTPUT_TOKENS_PER_PHOTO * OUTPUT_COST_PER_TOKEN;
  return inputCost + outputCost;
}

/** Format a USD cost for display. Shows 4 decimal places for small amounts. */
export function formatCost(cost: number): string {
  if (cost < 0.01) {
    return `$${cost.toFixed(4)}`;
  }
  return `$${cost.toFixed(2)}`;
}

/** Summarize cost estimate: e.g. "~$0.0040 (100 photos)" */
export function costSummary(photoCount: number): string {
  const cost = estimateCost(photoCount);
  return `~${formatCost(cost)} (${photoCount} photo${photoCount !== 1 ? "s" : ""})`;
}
