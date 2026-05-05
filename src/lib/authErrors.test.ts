import { describe, it, expect } from "vitest";
import { friendlyAuthError } from "./authErrors";

describe("friendlyAuthError", () => {
  it("maps 'email rate limit exceeded' to friendly message", () => {
    const err = new Error("email rate limit exceeded");
    expect(friendlyAuthError(err)).toBe(
      "Too many signup attempts. Please wait a minute and try again."
    );
  });

  it("maps case-insensitively", () => {
    const err = new Error("Email Rate Limit Exceeded");
    expect(friendlyAuthError(err)).toBe(
      "Too many signup attempts. Please wait a minute and try again."
    );
  });

  it("maps 'User already registered'", () => {
    const err = new Error("User already registered");
    expect(friendlyAuthError(err)).toBe(
      "An account with this email already exists. Try logging in instead."
    );
  });

  it("maps 'Invalid login credentials'", () => {
    const err = new Error("Invalid login credentials");
    expect(friendlyAuthError(err)).toBe(
      "Incorrect email or password. Please try again."
    );
  });

  it("maps 'email not confirmed'", () => {
    const err = new Error("Email not confirmed");
    expect(friendlyAuthError(err)).toBe(
      "Please check your inbox and confirm your email before logging in."
    );
  });

  it("maps 'otp has expired'", () => {
    const err = new Error("otp has expired");
    expect(friendlyAuthError(err)).toBe(
      "That code has expired. Please request a new one."
    );
  });

  it("maps 'token expired'", () => {
    const err = new Error("token expired");
    expect(friendlyAuthError(err)).toBe(
      "That code has expired. Please request a new one."
    );
  });

  it("maps 'invalid otp'", () => {
    const err = new Error("invalid otp");
    expect(friendlyAuthError(err)).toBe(
      "Invalid verification code. Please check and try again."
    );
  });

  it("maps 'otp invalid or expired' to expired (first match wins)", () => {
    const err = new Error("otp expired");
    expect(friendlyAuthError(err)).toBe(
      "That code has expired. Please request a new one."
    );
  });

  it("maps 'password is too short'", () => {
    const err = new Error("password is too short");
    expect(friendlyAuthError(err)).toBe(
      "Password must be at least 8 characters."
    );
  });

  it("maps network errors", () => {
    const err = new Error("network error");
    expect(friendlyAuthError(err)).toBe(
      "Unable to connect. Please check your internet connection and try again."
    );
  });

  it("passes through unknown errors unchanged", () => {
    const err = new Error("something completely unexpected");
    expect(friendlyAuthError(err)).toBe("something completely unexpected");
  });

  it("handles non-Error values", () => {
    expect(friendlyAuthError("email rate limit exceeded")).toBe(
      "Too many signup attempts. Please wait a minute and try again."
    );
  });

  it("handles non-Error objects", () => {
    expect(friendlyAuthError({ message: "not an Error instance" })).toBe(
      "[object Object]"
    );
  });

  it("handles null/undefined", () => {
    expect(friendlyAuthError(null)).toBe("null");
    expect(friendlyAuthError(undefined)).toBe("undefined");
  });
});
