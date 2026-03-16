import { describe, it, expect, beforeEach } from "vitest";
import { useAuthStore } from "./authStore";

describe("authStore", () => {
  beforeEach(() => {
    // Reset store to defaults before each test
    useAuthStore.getState().logout();
  });

  it("starts with default values", () => {
    const state = useAuthStore.getState();
    expect(state.user).toBeNull();
    expect(state.isAuthenticated).toBe(false);
    expect(state.isLoading).toBe(false);
    expect(state.aiConsentGiven).toBe(false);
    expect(state.renameBalance).toBe(100);
    expect(state.error).toBeNull();
  });

  it("setUser sets user and isAuthenticated", () => {
    const mockUser = { id: "user-123" } as any;
    useAuthStore.getState().setUser(mockUser);

    const state = useAuthStore.getState();
    expect(state.user).toBe(mockUser);
    expect(state.isAuthenticated).toBe(true);
  });

  it("setUser with null clears authentication", () => {
    const mockUser = { id: "user-123" } as any;
    useAuthStore.getState().setUser(mockUser);
    useAuthStore.getState().setUser(null);

    const state = useAuthStore.getState();
    expect(state.user).toBeNull();
    expect(state.isAuthenticated).toBe(false);
  });

  it("setRenameBalance updates balance", () => {
    useAuthStore.getState().setRenameBalance(42);
    expect(useAuthStore.getState().renameBalance).toBe(42);
  });

  it("setRenameBalance handles zero", () => {
    useAuthStore.getState().setRenameBalance(0);
    expect(useAuthStore.getState().renameBalance).toBe(0);
  });

  it("setRenameBalance handles negative (overage)", () => {
    useAuthStore.getState().setRenameBalance(-5);
    expect(useAuthStore.getState().renameBalance).toBe(-5);
  });

  it("setAiConsentGiven updates consent flag", () => {
    useAuthStore.getState().setAiConsentGiven(true);
    expect(useAuthStore.getState().aiConsentGiven).toBe(true);
  });

  it("setLoading updates loading state", () => {
    useAuthStore.getState().setLoading(true);
    expect(useAuthStore.getState().isLoading).toBe(true);
  });

  it("setError sets and clears error", () => {
    useAuthStore.getState().setError("Something went wrong");
    expect(useAuthStore.getState().error).toBe("Something went wrong");

    useAuthStore.getState().setError(null);
    expect(useAuthStore.getState().error).toBeNull();
  });

  it("logout resets all state to defaults", () => {
    const mockUser = { id: "user-123" } as any;
    useAuthStore.getState().setUser(mockUser);
    useAuthStore.getState().setAiConsentGiven(true);
    useAuthStore.getState().setRenameBalance(50);
    useAuthStore.getState().setError("some error");

    useAuthStore.getState().logout();

    const state = useAuthStore.getState();
    expect(state.user).toBeNull();
    expect(state.isAuthenticated).toBe(false);
    expect(state.aiConsentGiven).toBe(false);
    expect(state.renameBalance).toBe(100);
    expect(state.error).toBeNull();
  });
});
