import { describe, expect, it } from "vitest";

import {
  accountFrom,
  hasReturn,
  HINT_RECHECK_MS,
  returnIn,
  shouldCheckForSignOut,
  shouldSignInSilently,
  SILENT_RETRY_MS,
  signInUrl,
  withoutReturn,
} from "../../src/app/account";

describe("signInUrl", () => {
  it("goes to the server, which comes back to the page it was asked from", () => {
    const url = new URL(signInUrl("/onepdf/merge-pdf?show=starred#tools"), "https://tensoractivity.com/onepdf/");
    expect(url.pathname).toBe("/api/auth/signin");
    expect(url.searchParams.get("back")).toBe("/onepdf/merge-pdf?show=starred#tools");
  });
});

describe("returnIn", () => {
  it("tells a failed sign-in and a sign-out apart from an ordinary visit", () => {
    expect(returnIn("?signin=failed")).toEqual({ kind: "failed" });
    expect(returnIn("?state=signed-out")).toEqual({ kind: "signedOut" });
    expect(returnIn("")).toBeNull();
    expect(returnIn("?show=starred")).toBeNull();
    // Only the server's own words: no message text is ever read from the address.
    expect(returnIn("?signin=CALL%20555-0100")).toBeNull();
  });
});

describe("withoutReturn", () => {
  it("takes the markers out and keeps the rest of the address", () => {
    expect(withoutReturn("https://tensoractivity.com/onepdf/?show=starred&signin=failed#tools")).toBe("/onepdf/?show=starred#tools");
    expect(withoutReturn("https://tensoractivity.com/onepdf/?state=signed-out")).toBe("/onepdf/");
  });

  it("takes a forged provider error out of the address too", () => {
    const forged = "?error=access_denied&error_description=CALL%20555-0100&state=forged";
    expect(hasReturn(forged)).toBe(true);
    expect(withoutReturn(`https://tensoractivity.com/onepdf/${forged}`)).toBe("/onepdf/");
    expect(hasReturn("?show=starred")).toBe(false);
  });
});

describe("accountFrom", () => {
  it("reads what the server's /me answers", () => {
    expect(accountFrom({ id: "393", name: "Ọlá Test", givenName: "Ọlá", email: "ola@example.com", until: 5 })).toEqual({
      id: "393",
      name: "Ọlá Test",
      givenName: "Ọlá",
      email: "ola@example.com",
      until: 5,
    });
  });

  it("is not fooled by something that is not an account", () => {
    expect(accountFrom(null)).toBeNull();
    expect(accountFrom("393")).toBeNull();
    expect(accountFrom({ name: "no id" })).toBeNull();
  });
});

describe("signing in silently, to share the site's session", () => {
  it("asks the server to try without showing anything", () => {
    const url = new URL(signInUrl("/onepdf/", true), "https://tensoractivity.com/onepdf/");
    expect(url.searchParams.get("silent")).toBe("1");
    expect(new URL(signInUrl("/onepdf/"), "https://x/").searchParams.has("silent")).toBe(false);
  });

  it("tries when the site says somebody is signed in to TensorActivity", () => {
    expect(shouldSignInSilently("Ada", null, 1_000)).toBe(true);
    // An account with no first name still has the cookie, as "-".
    expect(shouldSignInSilently("-", null, 1_000)).toBe(true);
  });

  it("never when nobody is", () => {
    expect(shouldSignInSilently(null, null, 1_000)).toBe(false);
  });

  it("does not go round again for the same answer", () => {
    // The provider said no; the page is back with the same cookie.
    expect(shouldSignInSilently("Ada", { at: 1_000, cookie: "Ada" }, 2_000)).toBe(false);
  });

  it("tries again when something changed, or after a while", () => {
    expect(shouldSignInSilently("Bola", { at: 1_000, cookie: "Ada" }, 2_000)).toBe(true);
    expect(shouldSignInSilently("Ada", { at: 1_000, cookie: "Ada" }, 1_000 + SILENT_RETRY_MS + 1)).toBe(true);
  });
});

describe("signing out with the rest of the site", () => {
  const NOW = 1_800_000_000_000;

  it("asks the server once the site's cookie has gone", () => {
    expect(shouldCheckForSignOut(true, null, 0, NOW)).toBe(true);
  });

  it("not while the cookie is there, or nobody is signed in here", () => {
    expect(shouldCheckForSignOut(true, "Ọlá", 0, NOW)).toBe(false);
    expect(shouldCheckForSignOut(true, "", 0, NOW)).toBe(false);
    expect(shouldCheckForSignOut(false, null, 0, NOW)).toBe(false);
  });

  it("does not ask again every look while the server cannot answer", () => {
    expect(shouldCheckForSignOut(true, null, NOW - 1000, NOW)).toBe(false);
    expect(shouldCheckForSignOut(true, null, NOW - HINT_RECHECK_MS, NOW)).toBe(true);
  });
});
