/**
 * Signing in with a TensorActivity account: optional. Signed out, OnePDF works
 * as it always has, and files stay on this device. Signed in, the files opened
 * and saved here are also kept in the account (library.ts), counted against
 * its storage, and on any device the person signs in to.
 *
 * Signing in is the server's, not this page's (OnePDFWeb/server). The page
 * sends the browser to `api/auth/signin`; the server runs the OpenID Connect
 * flow with TensorActivity Accounts as a confidential client, keeps a session,
 * and hands the browser an `HttpOnly` cookie no script here can read. So the
 * page holds no token of any kind: a token the provider gives OnePDF is one
 * TensorActivity's Base services accept (08-implementation-log.md §17.6 in
 * that repository), and this origin is shared with the rest of
 * tensoractivity.com.
 *
 * Single sign-on comes from the provider: somebody already signed in to their
 * TensorActivity account is not asked for a password again.
 *
 * What the page keeps: who is signed in (name, email, id), in localStorage, to
 * draw the account badge before the server has answered and while offline. It
 * opens nothing; the server decides on every request. It is removed on signing
 * out, and whenever the server says nobody is signed in.
 */

import { useSyncExternalStore } from "react";

import { msg, t } from "../i18n";
import { API, WRITE_HEADERS } from "./api";
import { forgetAccountFiles, setLibraryOwner } from "./library";
import { forgetDraftOf } from "./writer/draft";

/** Where people manage their TensorActivity account. */
export const ACCOUNT_PAGE = (import.meta.env.ONEPDF_ACCOUNT_PAGE as string | undefined) || "https://accounts.tensoractivity.com/account/";

export interface Account {
  /** The account's id at the provider: what TensorActivity calls this person. */
  id: string;
  name: string;
  givenName: string;
  email: string;
  /** When the provider will want the password again, in milliseconds. */
  until: number;
}

export type AccountState =
  /** Not known yet: the page as published, before any script has looked. */
  | { kind: "unknown" }
  | { kind: "signedOut"; problem: string | null }
  | { kind: "signingIn" }
  | { kind: "signedIn"; account: Account };

const ACCOUNT_KEY = "onepdf.account";

// ---------------------------------------------------------------- pure parts --

/** Whether an address is the server sending somebody back here, and why. */
export type Return = { kind: "failed" } | { kind: "signedOut" } | null;

export function returnIn(search: string): Return {
  const query = new URLSearchParams(search);
  if (query.get("signin") === "failed") return { kind: "failed" };
  if (query.get("state") === "signed-out") return { kind: "signedOut" };
  return null;
}

/**
 * What the address may carry from signing in, and is taken out of it: the
 * server's own markers, and anything a provider would send. The provider
 * answers the server, never this page, so `?error=…&error_description=…` here
 * is a link somebody wrote; its words are never shown, and not left in the
 * address bar either.
 */
const RETURN_KEYS = ["signin", "state", "code", "error", "error_description", "error_uri", "session_state", "iss"];

/** Whether the address carries any of them. */
export function hasReturn(search: string): boolean {
  const query = new URLSearchParams(search);
  return RETURN_KEYS.some((key) => query.has(key));
}

/** An address with those taken out of its query, and nothing else changed. */
export function withoutReturn(href: string): string {
  const url = new URL(href);
  for (const key of RETURN_KEYS) url.searchParams.delete(key);
  return url.pathname + url.search + url.hash;
}

/**
 * Where "Sign in" goes: the server, which comes back to `back`. `silent` asks
 * the provider without showing anything, for somebody already signed in to
 * TensorActivity; a refusal returns quietly.
 */
export function signInUrl(back: string, silent = false): string {
  const query = new URLSearchParams({ back });
  if (silent) query.set("silent", "1");
  return `${API}auth/signin?${query}`;
}

/** The silent sign-in last tried in this tab: when, and what the site's cookie said then. */
export interface SilentTry {
  at: number;
  cookie: string;
}

/** How long a silent sign-in that did not work is not tried again, unless something changed. */
export const SILENT_RETRY_MS = 10 * 60 * 1000;

/**
 * Whether to sign in silently now: the site says somebody is signed in to
 * TensorActivity, and either this tab has not tried, or it tried before that
 * changed (the cookie is different: somebody signed in again somewhere), or
 * long enough ago. Never twice in a row for the same answer: a silent sign-in
 * the provider refuses comes straight back here, and must not go round again.
 */
export function shouldSignInSilently(siteCookie: string | null, last: SilentTry | null, now: number): boolean {
  if (siteCookie === null) return false;
  if (!last) return true;
  return last.cookie !== siteCookie || now - last.at > SILENT_RETRY_MS;
}

/** What `/me` answers, as an account, or null when it is not one. */
export function accountFrom(value: unknown): Account | null {
  if (!value || typeof value !== "object") return null;
  const v = value as Record<string, unknown>;
  const text = (x: unknown) => (typeof x === "string" ? x : "");
  if (!text(v.id)) return null;
  return {
    id: text(v.id),
    name: text(v.name),
    givenName: text(v.givenName),
    email: text(v.email),
    until: typeof v.until === "number" ? v.until : 0,
  };
}

// ---------------------------------------------------------------- the store --

const UNKNOWN: AccountState = { kind: "unknown" };
let state: AccountState = UNKNOWN;
const listeners = new Set<() => void>();

function set(next: AccountState) {
  state = next;
  // The library shows the account's files when somebody is signed in, and
  // this device's when nobody is.
  if (next.kind === "signedIn") setLibraryOwner(next.account.id);
  else if (next.kind === "signedOut") setLibraryOwner(null);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * Who is signed in. A published page is drawn before anybody is known, so it
 * starts `unknown`, as the server drew it, and settles straight after.
 */
export function useAccount(): AccountState {
  return useSyncExternalStore(
    subscribe,
    () => state,
    () => UNKNOWN,
  );
}

/** The signed-in account, for code outside React. */
export function signedInAccount(): Account | null {
  return state.kind === "signedIn" ? state.account : null;
}

/** Puts away a problem shown after a sign-in that did not finish. */
export function dismissProblem() {
  if (state.kind === "signedOut" && state.problem) set({ kind: "signedOut", problem: null });
}

// ------------------------------------------------------------ browser parts --

function remembered(): Account | null {
  try {
    return accountFrom(JSON.parse(localStorage.getItem(ACCOUNT_KEY) || "null"));
  } catch {
    return null;
  }
}

function remember(account: Account | null) {
  try {
    if (account) localStorage.setItem(ACCOUNT_KEY, JSON.stringify(account));
    else localStorage.removeItem(ACCOUNT_KEY);
  } catch {
    // Kept for this page only; the server still knows.
  }
}

/** Off to sign in, and back to this page. */
export function signIn(): void {
  set({ kind: "signingIn" });
  window.location.assign(signInUrl(window.location.pathname + window.location.search + window.location.hash));
}

/**
 * Signs out of the TensorActivity account in this browser, not only out of
 * OnePDF: the server ends its session and clears the site's cookie, and the
 * browser then goes to the provider to end its session too. That is what the
 * account page's "Sign out" does, for the same reason: a sign-out that left
 * the provider signed in would let the next person at a shared computer
 * press "Sign in" and walk straight back in.
 *
 * The account's files leave this browser with it (library.ts): they are in the
 * account, and the next person to use this browser should not find them here.
 */
export async function signOut(): Promise<void> {
  const account = signedInAccount() ?? remembered();
  let endSession: string | null = null;
  try {
    const response = await fetch(`${API}auth/signout`, { method: "POST", headers: WRITE_HEADERS, credentials: "same-origin" });
    if (response.ok) endSession = ((await response.json()) as { endSession?: string | null }).endSession ?? null;
  } catch {
    // The server could not be reached: this browser forgets the account anyway.
  }
  if (account) {
    await forgetAccountFiles(account.id);
    await forgetDraftOf(account.id);
  }
  remember(null);
  set({ kind: "signedOut", problem: null });
  if (endSession) window.location.assign(endSession);
}

const DID_NOT_FINISH = msg("Signing in didn’t finish. Please try again.");

/**
 * Settles who is signed in, before the page is drawn: tidies the address the
 * server or the provider sent the browser back with, then asks the server.
 *
 * A remembered account is shown at once, so a signed-in visitor never sees
 * "Sign in" flash first, and the server's answer replaces it.
 */
export async function settle(): Promise<void> {
  const answer = returnIn(window.location.search);
  if (hasReturn(window.location.search)) window.history.replaceState(window.history.state, "", withoutReturn(window.location.href));

  const kept = remembered();
  if (kept) set({ kind: "signedIn", account: kept });
  // Drawn as soon as this is known; the server's answer follows.
  void check(answer?.kind === "failed" ? t(DID_NOT_FINISH) : null, { mayJoin: true });
}

/** The site's own "somebody is signed in" cookie, which the account page and OnePDF's server set. */
function siteCookie(): string | null {
  const found = /(?:^|;\s*)ta_signed_in=([^;]*)/.exec(document.cookie);
  return found ? (found[1] ?? "") : null;
}

const SILENT_KEY = "onepdf.silent";

/**
 * One session for the whole site. Somebody signed in to TensorActivity — on
 * the account page, or in another app — and opening OnePDF without a session
 * of its own is signed in to it too, with no click and no password: a round
 * trip to the provider with `prompt=none`, which answers at once. When the
 * provider would have to ask them something (several accounts in this
 * browser, or the password due again) it comes back quietly, and "Sign in" is
 * there as before. The same is how OnePDF follows a newer sign-in elsewhere
 * once its own session has run out.
 *
 * Only on arriving at a page, never later: a round trip while a document is
 * open would lose unsaved work.
 */
function joinSiteSession(): boolean {
  let last: SilentTry | null = null;
  try {
    last = JSON.parse(sessionStorage.getItem(SILENT_KEY) || "null") as SilentTry | null;
  } catch {
    // Treated as never tried.
  }
  const cookie = siteCookie();
  if (!shouldSignInSilently(cookie, last, Date.now())) return false;
  try {
    sessionStorage.setItem(SILENT_KEY, JSON.stringify({ at: Date.now(), cookie }));
  } catch {
    // Without somewhere to note the try, it could go round again: not tried.
    return false;
  }
  window.location.replace(signInUrl(window.location.pathname + window.location.search + window.location.hash, true));
  return true;
}

/** Asks the server who is signed in, and believes it. */
export async function check(problem: string | null = null, { mayJoin = false }: { mayJoin?: boolean } = {}): Promise<void> {
  try {
    const response = await fetch(`${API}me`, { credentials: "same-origin", cache: "no-store" });
    if (response.ok) {
      const account = accountFrom(await response.json());
      if (account) {
        remember(account);
        set({ kind: "signedIn", account });
        return;
      }
    }
    if (response.status === 401 || response.ok) {
      // Signed out — here, or somewhere else (the account page, or the
      // account deleted there). Whatever of theirs this browser held goes.
      const was = remembered();
      if (was) {
        await forgetAccountFiles(was.id);
        await forgetDraftOf(was.id);
      }
      remember(null);
      // Signed in to TensorActivity, though, by the site's word: join that.
      if (mayJoin && !problem && joinSiteSession()) return;
      set({ kind: "signedOut", problem });
      return;
    }
    throw new Error(`the server answered ${response.status}`);
  } catch {
    // The server cannot be reached: offline, or OnePDF's server down. A
    // remembered account stays shown, with its files as kept here; nothing
    // is uploaded until the server answers again.
    if (state.kind !== "signedIn") set({ kind: "signedOut", problem });
  }
}

/** How often an open, visible tab looks at the site's cookie while signed in. */
export const HINT_LOOK_MS = 2000;
/** How soon the server is asked again when the cookie is still gone but the last answer changed nothing (offline). */
export const HINT_RECHECK_MS = 15_000;

/**
 * Whether a signed-in tab should ask the server now: the site's cookie has
 * gone, which is what signing out anywhere does — the account page clears it,
 * and so does this server — and it has not just asked.
 */
export function shouldCheckForSignOut(signedIn: boolean, siteCookie: string | null, lastAsked: number, now: number): boolean {
  return signedIn && siteCookie === null && now - lastAsked >= HINT_RECHECK_MS;
}

let lastHintCheck = 0;

if (typeof window !== "undefined") {
  // The server said nobody is signed in, answering the library (library.ts).
  window.addEventListener("onepdf-signed-out", () => void check());
  // Signed out in another app or tab: one sign-in for the whole site means
  // one sign-out too. The server ends its session on the next request that
  // comes without the site's cookie, but a tab sitting open makes none, so it
  // looks at the cookie itself while it is visible, and asks the server the
  // moment the cookie has gone. TensorActivity's 08-implementation-log.md §19.1.
  window.setInterval(() => {
    const now = Date.now();
    if (document.visibilityState !== "visible") return;
    if (!shouldCheckForSignOut(state.kind === "signedIn", siteCookie(), lastHintCheck, now)) return;
    lastHintCheck = now;
    void check();
  }, HINT_LOOK_MS);
  // Back to this tab, perhaps after signing out on the account page in another.
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" && state.kind === "signedIn") void check();
  });
  // Back from the provider's page without signing in: the browser shows this
  // page as it was left, mid-way through "Signing in".
  window.addEventListener("pageshow", (event) => {
    if (event.persisted && state.kind === "signingIn") void check();
  });
}
