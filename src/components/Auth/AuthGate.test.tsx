// @vitest-environment jsdom
/**
 * AuthGate is the full-screen first-launch experience: it renders Sign In by
 * default and lets the user switch to Sign Up. Until the user authenticates,
 * the rest of the app must not be rendered behind it.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, fireEvent, cleanup } from "@testing-library/react";

vi.mock("../../lib/supabase", () => ({
  signIn: vi.fn().mockResolvedValue({ user: null }),
  signUp: vi.fn().mockResolvedValue({ user: null, session: null }),
  getProfile: vi.fn(),
  getRenameBalance: vi.fn(),
  updateAiConsent: vi.fn(),
  verifyOtp: vi.fn(),
  resendVerification: vi.fn(),
}));

import { AuthGate } from "./AuthGate";

beforeEach(() => {
  vi.clearAllMocks();
});

afterEach(() => {
  cleanup();
});

describe("AuthGate", () => {
  it("renders the Sign In form by default", () => {
    render(<AuthGate />);
    expect(screen.getByRole("button", { name: /^log in$/i })).toBeTruthy();
    expect(screen.getByText(/welcome back/i)).toBeTruthy();
  });

  it("switches to Sign Up when the user clicks the Sign up link", () => {
    render(<AuthGate />);
    const switchLink = screen.getByRole("button", { name: /^sign up$/i });
    fireEvent.click(switchLink);
    expect(screen.getByRole("button", { name: /^sign up$/i })).toBeTruthy();
    expect(screen.getByText(/create account/i)).toBeTruthy();
  });

  it("switches back to Sign In when the user clicks the Log in link from signup", () => {
    render(<AuthGate />);
    fireEvent.click(screen.getByRole("button", { name: /^sign up$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^log in$/i }));
    expect(screen.getByText(/welcome back/i)).toBeTruthy();
  });

  it("does not render a 'Continue without account' escape hatch", () => {
    render(<AuthGate />);
    expect(screen.queryByText(/continue without account/i)).toBeNull();
  });
});
