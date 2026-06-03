// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { render, screen, fireEvent, cleanup, waitFor } from "@testing-library/react";

const requestPasswordReset = vi.fn();
const verifyPasswordResetOtp = vi.fn();
const updatePassword = vi.fn();

vi.mock("../../lib/supabase", () => ({
  requestPasswordReset: (...args: unknown[]) => requestPasswordReset(...args),
  verifyPasswordResetOtp: (...args: unknown[]) => verifyPasswordResetOtp(...args),
  updatePassword: (...args: unknown[]) => updatePassword(...args),
}));

import { ForgotPasswordForm } from "./ForgotPasswordForm";
import { useAuthStore } from "../../stores/authStore";

beforeEach(() => {
  requestPasswordReset.mockReset();
  verifyPasswordResetOtp.mockReset();
  updatePassword.mockReset();
  useAuthStore.setState({ user: null, isAuthenticated: false, isRecovering: false });
});

afterEach(() => {
  cleanup();
});

async function advanceToResetStep(emailValue = "scot@example.com") {
  requestPasswordReset.mockResolvedValueOnce(undefined);
  render(<ForgotPasswordForm onBackToLogin={() => {}} />);
  fireEvent.change(screen.getByPlaceholderText(/you@example\.com/i), {
    target: { value: emailValue },
  });
  fireEvent.click(screen.getByRole("button", { name: /send reset code/i }));
  await screen.findByText(/set a new password/i);
}

describe("ForgotPasswordForm", () => {
  it("requests a reset code and advances to the code-entry step", async () => {
    await advanceToResetStep();
    expect(requestPasswordReset).toHaveBeenCalledWith("scot@example.com");
    expect(screen.getByPlaceholderText(/enter code/i)).toBeTruthy();
  });

  it("verifies the OTP and updates the password, then signs the user in", async () => {
    verifyPasswordResetOtp.mockResolvedValueOnce({ user: { id: "u1" } });
    updatePassword.mockResolvedValueOnce({ user: { id: "u1" } });
    await advanceToResetStep();

    fireEvent.change(screen.getByPlaceholderText(/enter code/i), {
      target: { value: "123456" },
    });
    fireEvent.change(screen.getByPlaceholderText(/at least 8 characters/i), {
      target: { value: "newpassword1" },
    });
    fireEvent.change(screen.getByPlaceholderText(/confirm your new password/i), {
      target: { value: "newpassword1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: /reset password & sign in/i })
    );

    await waitFor(() => {
      expect(verifyPasswordResetOtp).toHaveBeenCalledWith("scot@example.com", "123456");
      expect(updatePassword).toHaveBeenCalledWith("newpassword1");
    });
    await waitFor(() => {
      expect(useAuthStore.getState().user).toEqual({ id: "u1" });
      expect(useAuthStore.getState().isRecovering).toBe(false);
    });
  });

  it("blocks submission and shows an error when passwords don't match", async () => {
    await advanceToResetStep();

    fireEvent.change(screen.getByPlaceholderText(/enter code/i), {
      target: { value: "123456" },
    });
    fireEvent.change(screen.getByPlaceholderText(/at least 8 characters/i), {
      target: { value: "newpassword1" },
    });
    fireEvent.change(screen.getByPlaceholderText(/confirm your new password/i), {
      target: { value: "different1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: /reset password & sign in/i })
    );

    expect(await screen.findByText(/passwords do not match/i)).toBeTruthy();
    expect(verifyPasswordResetOtp).not.toHaveBeenCalled();
  });

  it("clears the recovery flag and shows an error if the OTP is invalid", async () => {
    verifyPasswordResetOtp.mockRejectedValueOnce(new Error("Token has expired"));
    await advanceToResetStep();

    fireEvent.change(screen.getByPlaceholderText(/enter code/i), {
      target: { value: "999999" },
    });
    fireEvent.change(screen.getByPlaceholderText(/at least 8 characters/i), {
      target: { value: "newpassword1" },
    });
    fireEvent.change(screen.getByPlaceholderText(/confirm your new password/i), {
      target: { value: "newpassword1" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: /reset password & sign in/i })
    );

    expect(await screen.findByText(/expired|try again/i)).toBeTruthy();
    expect(updatePassword).not.toHaveBeenCalled();
    expect(useAuthStore.getState().isRecovering).toBe(false);
  });

  it("renders a friendly error if requesting the code fails", async () => {
    requestPasswordReset.mockRejectedValueOnce(new Error("rate limited"));
    render(<ForgotPasswordForm onBackToLogin={() => {}} />);
    fireEvent.change(screen.getByPlaceholderText(/you@example\.com/i), {
      target: { value: "scot@example.com" },
    });
    fireEvent.click(screen.getByRole("button", { name: /send reset code/i }));
    expect(await screen.findByText(/rate limited|try again/i)).toBeTruthy();
  });

  it("invokes onBackToLogin when the back link is clicked", () => {
    const onBackToLogin = vi.fn();
    render(<ForgotPasswordForm onBackToLogin={onBackToLogin} />);
    fireEvent.click(screen.getByRole("button", { name: /back to log in/i }));
    expect(onBackToLogin).toHaveBeenCalled();
  });
});
