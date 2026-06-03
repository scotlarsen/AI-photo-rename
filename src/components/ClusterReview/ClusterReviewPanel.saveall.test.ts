import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const source = readFileSync(
  resolve(__dirname, "./ClusterReviewPanel.tsx"),
  "utf-8",
);

/**
 * Structural tests for the "Save All" action on Organize Faces.
 *
 * When a user has filled in many label drafts but not pressed Save on each
 * one, the work to commit them is repetitive. Save All commits every
 * dirty, non-empty draft in one shot — skipping clusters that have no
 * draft or whose draft matches the already-saved label.
 */
describe("ClusterReviewPanel Save All", () => {
  it("declares a handleSaveAll function", () => {
    expect(source).toMatch(/handleSaveAll/);
  });

  it("renders a 'Save All' button", () => {
    expect(source).toMatch(/Save All/);
  });

  it("Save All saves every cluster with a non-empty draft that differs from the current label", () => {
    // The handler needs to read labelDrafts and skip clusters whose draft
    // is empty or unchanged from cluster.label.
    expect(source).toMatch(/labelDrafts\[/);
    // Differs-from-current guard: should reference cluster.label inside the
    // handler so unchanged drafts don't waste an API call.
    const handler = source.slice(
      source.indexOf("const handleSaveAll"),
      source.indexOf("const handleChangeCategory"),
    );
    expect(handler.length).toBeGreaterThan(0);
    expect(handler).toContain("labelDrafts");
    expect(handler).toMatch(/cluster\.label|c\.label/);
  });

  it("Save All calls labelCluster for each dirty draft", () => {
    const handler = source.slice(
      source.indexOf("const handleSaveAll"),
      source.indexOf("const handleChangeCategory"),
    );
    expect(handler).toContain("labelCluster");
  });

  it("Save All updates the in-memory cluster label via updateClusterLabel", () => {
    const handler = source.slice(
      source.indexOf("const handleSaveAll"),
      source.indexOf("const handleChangeCategory"),
    );
    expect(handler).toContain("updateClusterLabel");
  });

  it("Save All button is disabled when there are no dirty drafts", () => {
    // Should reference a derived flag (e.g. dirtyDraftCount) in the
    // disabled prop so the button doesn't fire on an empty set.
    expect(source).toMatch(/dirtyDraftCount|hasDirtyDrafts/);
  });
});
