// @vitest-environment jsdom
/**
 * Click-simulation tests for the Cluster Review panel.
 *
 * These exercise the actual React components — render → fire event → assert
 * outcome — to catch scope bugs like "setClusters is not defined inside
 * ClusterCard's onClick". A structural-text check would miss that because
 * the string `setClusters` appears elsewhere in the file.
 */
import React from "react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, fireEvent, cleanup } from "@testing-library/react";

// Mock the Tauri command layer so tests don't need a running backend
vi.mock("../../lib/tauri-commands", async () => {
  return {
    // The only command the Remove Group button path invokes
    removeCluster: vi.fn().mockResolvedValue(undefined),
    // Others the component imports at module scope (unused in these tests)
    scanPhotoForFaces: vi.fn(),
    scanPhotosForFacesBatch: vi.fn(),
    clusterDetections: vi.fn(),
    labelCluster: vi.fn(),
    updateClusterCategory: vi.fn(),
    moveFaceToCluster: vi.fn(),
    removeDetection: vi.fn(),
    getPeopleForPhoto: vi.fn(),
  };
});

// Stub out the Tauri path module (no runtime available in tests)
vi.mock("@tauri-apps/api/path", () => ({
  appDataDir: vi.fn().mockResolvedValue("C:/test/data"),
}));

// Avoid side effects from the settings store accessing localStorage
vi.mock("../../stores/settingsStore", () => ({
  useSettingsStore: () => ({
    geminiEndpoint: "https://example.com/gemini",
  }),
}));

vi.mock("../../stores/photoStore", () => ({
  usePhotoStore: () => ({
    photos: [],
    selectedPhotos: new Set(),
  }),
}));

import { ClusterReviewPanel } from "./ClusterReviewPanel";
import { useClusterStore } from "../../stores/clusterStore";
import { removeCluster } from "../../lib/tauri-commands";
import type { FaceDetectionDTO } from "../../lib/tauri-commands";

function mkDet(id: string, clusterId: string): FaceDetectionDTO {
  return {
    id,
    photo_hash: `h-${id}`,
    photo_path: `/photos/${id}.jpg`,
    bbox: [0.1, 0.1, 0.3, 0.3],
    crop_path: `/crops/${id}.jpg`,
    category: "female",
    cluster_id: clusterId,
    detected_at: "2026-04-13",
    data_url: "data:image/jpeg;base64,xxx",
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  useClusterStore.getState().reset();
  // Seed the store with two labeled clusters so the review panel renders them
  useClusterStore.setState({
    stage: "reviewing",
    clusters: [
      {
        cluster_id: "c1",
        category: "female",
        label: "Alice",
        detections: [mkDet("a1", "c1"), mkDet("a2", "c1")],
      },
      {
        cluster_id: "c2",
        category: "female",
        label: "Beth",
        detections: [mkDet("b1", "c2")],
      },
    ],
    allDetections: [mkDet("a1", "c1"), mkDet("a2", "c1"), mkDet("b1", "c2")],
  });
});

afterEach(() => {
  cleanup();
});

describe("ClusterReviewPanel: labeled clusters persist across rescans", () => {
  it("renders labeled clusters from review.clusters with their label already applied", () => {
    // Directly seed the store as if a scan just returned a labeled cluster
    useClusterStore.setState({
      stage: "reviewing",
      clusters: [
        {
          cluster_id: "alice-c",
          category: "female",
          label: "Alice",
          detections: [mkDet("a1", "alice-c")],
        },
      ],
    });
    render(<ClusterReviewPanel />);

    // The label should appear as an input value, not a placeholder
    const input = screen.getByPlaceholderText(
      /label this person/i,
    ) as HTMLInputElement;
    expect(input.value).toBe("Alice");

    // And the ✓ labeled indicator should be present
    expect(screen.getByText(/labeled/i)).toBeTruthy();
  });

  it("shows a mix of labeled and unlabeled clusters together", () => {
    useClusterStore.setState({
      stage: "reviewing",
      clusters: [
        {
          cluster_id: "c1",
          category: "female",
          label: "Alice",
          detections: [mkDet("a1", "c1")],
        },
        {
          cluster_id: "c2",
          category: "male",
          label: null, // unlabeled — needs review
          detections: [mkDet("b1", "c2")],
        },
      ],
    });
    render(<ClusterReviewPanel />);

    const inputs = screen.getAllByPlaceholderText(
      /label this person/i,
    ) as HTMLInputElement[];
    // Two cards, one pre-filled with "Alice", one empty and awaiting input
    expect(inputs).toHaveLength(2);
    const values = inputs.map((i) => i.value).sort();
    expect(values).toEqual(["", "Alice"]);
  });
});

describe("ClusterReviewPanel: Remove Group button", () => {
  it("invokes removeCluster with the correct cluster id when clicked", async () => {
    render(<ClusterReviewPanel />);

    const buttons = await screen.findAllByRole("button", { name: /remove group/i });
    expect(buttons.length).toBeGreaterThanOrEqual(2);

    // Click the first "Remove group" button (c1 / Alice)
    fireEvent.click(buttons[0]);

    // Wait a tick for the async handler to run
    await new Promise((r) => setTimeout(r, 0));

    expect(removeCluster).toHaveBeenCalledTimes(1);
    const [clusterId, dataDir] = (removeCluster as unknown as {
      mock: { calls: [string, string][] };
    }).mock.calls[0];
    expect(clusterId).toBe("c1");
    expect(dataDir).toBe("C:/test/data");
  });

  it("removes the cluster from the grid after successful click", async () => {
    render(<ClusterReviewPanel />);

    // Both clusters should be rendered initially
    expect(screen.getAllByText(/face/i).length).toBeGreaterThan(0);
    const beforeButtons = await screen.findAllByRole("button", {
      name: /remove group/i,
    });
    expect(beforeButtons).toHaveLength(2);

    fireEvent.click(beforeButtons[0]);

    // After the backend resolves, the first cluster should be removed from state
    await new Promise((r) => setTimeout(r, 10));

    const afterButtons = screen.queryAllByRole("button", {
      name: /remove group/i,
    });
    expect(afterButtons).toHaveLength(1);

    // The remaining cluster (c2 / Beth) should still be rendered
    const storeClusters = useClusterStore.getState().clusters;
    expect(storeClusters).toHaveLength(1);
    expect(storeClusters[0].cluster_id).toBe("c2");
  });

  it("does not throw a ReferenceError when the button handler runs (regression test)", async () => {
    // This is the SPECIFIC bug that slipped through: an inline onClick in the
    // child component referencing setClusters, which only exists in the parent
    // scope. That would throw ReferenceError at click time.
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});

    render(<ClusterReviewPanel />);
    const btn = (await screen.findAllByRole("button", {
      name: /remove group/i,
    }))[0];
    fireEvent.click(btn);

    await new Promise((r) => setTimeout(r, 10));

    // No ReferenceError / scope errors should have been logged
    const logged = errorSpy.mock.calls
      .map((c) => c.join(" "))
      .join("\n");
    expect(logged).not.toMatch(/ReferenceError/);
    expect(logged).not.toMatch(/is not defined/);
  });

  it("surfaces backend errors without crashing the component", async () => {
    (removeCluster as unknown as { mockRejectedValueOnce: (e: Error) => void })
      .mockRejectedValueOnce(new Error("DB lock contention"));

    render(<ClusterReviewPanel />);
    const btn = (await screen.findAllByRole("button", {
      name: /remove group/i,
    }))[0];
    fireEvent.click(btn);

    await new Promise((r) => setTimeout(r, 10));

    // Both clusters should STILL be on screen — nothing was removed
    const afterButtons = screen.getAllByRole("button", {
      name: /remove group/i,
    });
    expect(afterButtons).toHaveLength(2);
  });
});
