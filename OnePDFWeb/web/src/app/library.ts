/**
 * The files opened here before, so the home screen can offer them again.
 *
 * Two lists, never mixed, and which one shows depends on who is signed in:
 *
 * - **Signed out: this device's files, for this browser session only.** Kept
 *   in this browser's own storage (IndexedDB) and nowhere else, the 24 most
 *   recent, until the browser is closed or a day after each was last opened,
 *   whichever is first: the owner's rule of 2026-10-02, "if the user doesn't
 *   create an account, PDFs should only be cached locally till the session
 *   ends". Nothing is uploaded. See `deviceSession`.
 * - **Signed in: that account's files**, and only that account's. Every file
 *   opened or saved while signed in is also saved to the account by OnePDF's
 *   server (OnePDFWeb/server), counted against its storage, and listed on any
 *   device the person signs in to. They are not limited to 24 and are never
 *   dropped to make room: only this browser's *copies* of them are, and a
 *   copy comes back from the account when the file is opened.
 *
 * Every entry carries its `owner`: an account id, or null for the device's
 * own list. Another account's entries are never listed, reused or uploaded,
 * so a file in one account is not in another, even in a browser two people
 * share. Signing out takes the account's copies out of this browser
 * (`forgetAccountFiles`); what has not reached the account yet stays, hidden,
 * until the same account signs in again and it is sent.
 *
 * A copy of each file is kept rather than a handle to it, because a handle can
 * be re-read only in Chromium, and only after asking again: a list of recent
 * files that works in one browser and asks permission for every one of them
 * is not a list anyone uses.
 *
 * Every call here may fail: a private window, storage switched off, a full
 * disk, a server that cannot be reached. None of them may take the app down
 * with it: the library is a convenience, and the document is what matters.
 * Failures come back as an empty list or a no-op, and an upload that fails is
 * retried.
 */

import { formatNumber, locale, localeInfo, t } from "../i18n";
import { API, WRITE_HEADERS } from "./api";

/**
 * Where an account's file is: in the account, on its way, stuck (the reason
 * is in `cloudProblem`), or kept on this device only, at the person's choice.
 */
export type CloudState = "saved" | "saving" | "failed" | "device";

export interface LibraryEntry {
  id: string;
  name: string;
  /** Bytes. */
  size: number;
  pages: number;
  /** Milliseconds since the epoch. */
  openedAt: number;
  starred: boolean;
  /** The engine found pages that are pictures of text. */
  scanned: boolean;
  /** The file carries at least one digital signature. */
  signed: boolean;
  /** SHA-256 of the file, so opening the same file again finds it. */
  hash: string;
  /** The first page, small, kept here. */
  thumbnail: Blob | null;
  /** Whose: an account id, or null (or absent, in lists kept before accounts) for this device's. */
  owner?: string | null;
  /** For a device file: the browser session it was opened in. Gone with it. */
  session?: string;
  /** For an account's file: where it is. Absent for a device file. */
  cloud?: CloudState;
  /** Why an upload is stuck, in words for the person. */
  cloudProblem?: string;
  /** The first page as the account keeps it, for a file this browser has no copy of. */
  thumbnailUrl?: string | null;
  /** Whether this browser holds a copy. */
  local?: boolean;
}

export type LibraryFilter = "recent" | "starred" | "scanned" | "signed";

/** How many files this device keeps, and how many copies of an account's files. */
export const LIBRARY_LIMIT = 24;

const DATABASE = "onepdf-library";
const ENTRIES = "entries";
const FILES = "files";

let opening: Promise<IDBDatabase> | null = null;

function database(): Promise<IDBDatabase> {
  opening ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => {
      const db = request.result;
      if (!db.objectStoreNames.contains(ENTRIES)) db.createObjectStore(ENTRIES, { keyPath: "id" });
      if (!db.objectStoreNames.contains(FILES)) db.createObjectStore(FILES);
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("the file library could not be opened"));
    request.onblocked = () => reject(new Error("the file library is open in an older tab"));
  }).catch((error: unknown) => {
    // Try again next time rather than remembering the failure for good: a
    // blocked upgrade clears once the other tab closes.
    opening = null;
    throw error;
  });
  return opening;
}

function finished(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error ?? new Error("the file library refused a change"));
    transaction.onabort = () => reject(transaction.error ?? new Error("the file library refused a change"));
  });
}

function result<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error ?? new Error("the file library could not be read"));
  });
}

// --------------------------------------------------------------- who, events --

let owner: string | null = null;
const changeListeners = new Set<() => void>();
const problemListeners = new Set<(message: string) => void>();

/** Whose list shows: an account id, or null for this device's. Set by account.ts. */
export function setLibraryOwner(next: string | null): void {
  if (next === owner) return;
  owner = next;
  remote = null;
  changed();
  if (next) void resumeUploads();
}

export function libraryOwner(): string | null {
  return owner;
}

/** Called whenever the list may have changed on its own: an upload finishing, a sign-in. */
export function onLibraryChange(listener: () => void): () => void {
  changeListeners.add(listener);
  return () => changeListeners.delete(listener);
}

/** Called with a problem the person should hear about: a full account, an upload refused. */
export function onLibraryProblem(listener: (message: string) => void): () => void {
  problemListeners.add(listener);
  return () => problemListeners.delete(listener);
}

function changed() {
  for (const listener of changeListeners) listener();
}

function problem(message: string) {
  for (const listener of problemListeners) listener(message);
}

const ownedBy = (who: string | null) => (entry: LibraryEntry) => (entry.owner ?? null) === who;

// ------------------------------------------------------- the browser session --
//
// Signed-out files last as long as the browser session. The session is a
// cookie with no expiry date, which the browser deletes when it is closed;
// every device file is tagged with its value, and a file tagged with any other
// value is from a session that has ended, and is deleted the next time this
// page runs. A cookie rather than sessionStorage because sessionStorage
// belongs to one tab: a second tab would think the first one's files were
// from another session and delete them while they were still open.
//
// Browsers set to "continue where you left off" restore session cookies, and
// a phone's browser is rarely closed at all, so a session alone could keep a
// file for weeks. So a device file also goes a day after it was last opened,
// whatever the session: the owner's rule was "till the session ends", and on
// a phone a day is the longest a session honestly lasts (TensorActivity's
// 08-implementation-log.md §22).
//
// Deleting needs this page to run: a file is removed the next time OnePDF is
// opened in this browser after either limit, or by clearing site data. A web
// page cannot delete anything while it is not open.

const SESSION_COOKIE = "onepdf_device_session";

/** The longest a signed-out device file is kept: a day since last opened. */
export const DEVICE_FILE_LIFETIME_MS = 24 * 60 * 60 * 1000;

/** This browser session's id, made the first time it is asked for. */
export function deviceSession(): string {
  const found = new RegExp(`(?:^|;\\s*)${SESSION_COOKIE}=([\\w-]+)`).exec(document.cookie)?.[1];
  if (found) return found;
  const made = crypto.randomUUID();
  // No Expires and no Max-Age: a session cookie. Only this app reads it.
  document.cookie = `${SESSION_COOKIE}=${made}; Path=${import.meta.env.BASE_URL}; SameSite=Lax${location.protocol === "https:" ? "; Secure" : ""}`;
  return made;
}

/**
 * Whether a device file's time is up: its browser session has ended, or it
 * was last opened more than a day ago. An account's files are the account's,
 * and never expire here.
 */
export function fromEndedSession(
  entry: Pick<LibraryEntry, "owner" | "session"> & { openedAt?: number },
  current: string,
  now: number = Date.now(),
): boolean {
  if ((entry.owner ?? null) !== null) return false;
  return entry.session !== current || !(now - (entry.openedAt ?? 0) < DEVICE_FILE_LIFETIME_MS);
}

let swept: Promise<void> | null = null;
let sweptAt = 0;

/**
 * Deletes the device files whose time is up. At most once an hour, rather
 * than once per page: a tab left open for days must not keep them past
 * their day.
 */
function sweepEndedSessions(): Promise<void> {
  if (swept && Date.now() - sweptAt < 60 * 60 * 1000) return swept;
  sweptAt = Date.now();
  swept = (async () => {
    try {
      const current = deviceSession();
      for (const ended of (await allEntries()).filter((e) => fromEndedSession(e, current))) await forgetHere(ended.id);
    } catch {
      // Nothing kept, or nothing that can be removed now: tried again later.
    }
  })();
  return swept;
}
const newestFirst = (entries: LibraryEntry[]) => entries.sort((a, b) => b.openedAt - a.openedAt);

// ------------------------------------------------------------- this browser --

async function allEntries(): Promise<LibraryEntry[]> {
  const db = await database();
  return result(db.transaction(ENTRIES).objectStore(ENTRIES).getAll() as IDBRequest<LibraryEntry[]>);
}

async function entry(id: string): Promise<LibraryEntry | null> {
  const db = await database();
  return (await result(db.transaction(ENTRIES).objectStore(ENTRIES).get(id) as IDBRequest<LibraryEntry | undefined>)) ?? null;
}

async function localBytes(id: string): Promise<Uint8Array | null> {
  const db = await database();
  const stored = await result(db.transaction(FILES).objectStore(FILES).get(id) as IDBRequest<ArrayBuffer | undefined>);
  return stored ? new Uint8Array(stored) : null;
}

async function putEntry(value: LibraryEntry, bytes: Uint8Array | null): Promise<void> {
  const db = await database();
  const write = db.transaction([ENTRIES, FILES], "readwrite");
  // What is kept here, not what is drawn from the account each time.
  const { thumbnailUrl: _url, local: _local, ...kept } = value;
  write.objectStore(ENTRIES).put(kept);
  // A plain ArrayBuffer of exactly the file, since a view onto a larger
  // buffer would store the whole buffer.
  if (bytes) write.objectStore(FILES).put(bytes.slice().buffer, value.id);
  await finished(write);
}

async function forgetHere(id: string): Promise<void> {
  const db = await database();
  const write = db.transaction([ENTRIES, FILES], "readwrite");
  write.objectStore(ENTRIES).delete(id);
  write.objectStore(FILES).delete(id);
  await finished(write);
}

/**
 * Changes what is kept about a file in one transaction, so two changes at once
 * (the first page's picture, and the upload marking the file saved) both land.
 * `change` answers null to leave the file as it is. Resolves to the file as it
 * is now, or null when there is none.
 */
async function modifyEntry(id: string, change: (current: LibraryEntry) => LibraryEntry | null): Promise<LibraryEntry | null> {
  const db = await database();
  const write = db.transaction(ENTRIES, "readwrite");
  const store = write.objectStore(ENTRIES);
  let now: LibraryEntry | null = null;
  const read = store.get(id) as IDBRequest<LibraryEntry | undefined>;
  read.onsuccess = () => {
    if (!read.result) return;
    const next = change(read.result);
    now = next ?? read.result;
    if (!next) return;
    const { thumbnailUrl: _url, local: _local, ...kept } = next;
    store.put(kept);
  };
  await finished(write);
  return now;
}

async function setCloud(id: string, cloud: CloudState, cloudProblem?: string): Promise<void> {
  await modifyEntry(id, (current) => {
    const next: LibraryEntry = { ...current, cloud };
    if (cloudProblem) next.cloudProblem = cloudProblem;
    else delete next.cloudProblem;
    return next;
  });
}

// ---------------------------------------------------------------- the account --

interface RemoteFile {
  id: string;
  name: string;
  size: number;
  pages: number;
  starred: boolean;
  scanned: boolean;
  signed: boolean;
  hash: string;
  openedAt: number;
  updatedAt: number;
  hasThumbnail: boolean;
}

/** The account's list as last fetched, for opening a file this browser has no copy of. */
let remote: { owner: string; files: RemoteFile[] } | null = null;

const fileUrl = (id: string) => `${API}files/${encodeURIComponent(id)}`;

/** The server says nobody is signed in: account.ts asks again, and signs this page out. */
function signedOutUnderneath() {
  window.dispatchEvent(new Event("onepdf-signed-out"));
}

async function remoteList(who: string): Promise<RemoteFile[] | null> {
  try {
    const response = await fetch(`${API}files`, { credentials: "same-origin", cache: "no-store" });
    if (response.status === 401) {
      signedOutUnderneath();
      return null;
    }
    if (!response.ok) return null;
    const files = ((await response.json()) as { files: RemoteFile[] }).files;
    if (owner === who) remote = { owner: who, files };
    return files;
  } catch {
    return null;
  }
}

function base64url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function send(id: string, method: string, body?: BodyInit, headers: Record<string, string> = {}): Promise<Response | null> {
  try {
    const response = await fetch(`${fileUrl(id)}${method === "PUT-THUMBNAIL" ? "/thumbnail" : ""}`, {
      method: method === "PUT-THUMBNAIL" ? "PUT" : method,
      headers: { ...WRITE_HEADERS, ...headers },
      body: body ?? null,
      credentials: "same-origin",
    });
    if (response.status === 401) signedOutUnderneath();
    return response;
  } catch {
    return null;
  }
}

/** One upload at a time, in order: a phone on a slow line is not asked to send five at once. */
let uploads: Promise<void> = Promise.resolve();
const queued = new Set<string>();

function enqueueUpload(id: string, who: string) {
  if (queued.has(id)) return;
  queued.add(id);
  uploads = uploads
    .then(() => upload(id, who))
    .catch(() => {})
    .finally(() => queued.delete(id));
}

async function upload(id: string, who: string): Promise<void> {
  // Signed out, or into another account, since it was queued: it waits, here,
  // for this account to sign in again.
  if (owner !== who) return;
  const current = await entry(id);
  if (!current || current.owner !== who || current.cloud === "device" || current.cloud === "saved") return;
  const bytes = await localBytes(id);
  if (!bytes) return;
  await setCloud(id, "saving");
  changed();

  const meta = {
    name: current.name,
    pages: current.pages,
    starred: current.starred,
    scanned: current.scanned,
    signed: current.signed,
    hash: current.hash,
    openedAt: current.openedAt,
  };
  const response = await send(id, "PUT", bytes as Uint8Array<ArrayBuffer>, {
    "onepdf-meta": base64url(JSON.stringify(meta)),
    "content-type": "application/pdf",
  });
  if (!response) {
    await setCloud(id, "failed", t("Not saved to your account yet: OnePDF couldn’t be reached. It will try again."));
    retrySoon();
  } else if (response.ok) {
    await setCloud(id, "saved");
    // What changed here while the bytes were on their way (the first page's
    // picture, drawn just after the upload began, or a new name or star)
    // waited for the account to have the file (`updateEntry`). It goes now.
    const latest = (await entry(id)) ?? current;
    const patch: Record<string, unknown> = {};
    if (latest.name !== meta.name) patch.name = latest.name;
    if (latest.starred !== meta.starred) patch.starred = latest.starred;
    if (Object.keys(patch).length) await send(id, "PATCH", JSON.stringify(patch), { "content-type": "application/json" });
    if (latest.thumbnail) await send(id, "PUT-THUMBNAIL", latest.thumbnail, { "content-type": latest.thumbnail.type || "image/webp" });
  } else if (response.status !== 401) {
    const message =
      ((await response.json().catch(() => null)) as { message?: string } | null)?.message ?? t("This file couldn’t be saved to your account.");
    await setCloud(id, "failed", message);
    problem(`${current.name}: ${message}`);
    // A full account stays full until something is deleted; anything else
    // may clear by itself.
    if (response.status !== 507 && response.status !== 413 && response.status !== 400) retrySoon();
  } else {
    await setCloud(id, "failed", t("Not saved to your account yet: sign in again to save it."));
  }
  changed();
}

let retryTimer = 0;
function retrySoon() {
  if (retryTimer) return;
  retryTimer = window.setTimeout(() => {
    retryTimer = 0;
    void resumeUploads();
  }, 30_000);
}

/** Sends whatever of this account's has not reached it yet. */
async function resumeUploads(): Promise<void> {
  const who = owner;
  if (!who) return;
  try {
    for (const pending of (await allEntries()).filter(ownedBy(who))) {
      if (pending.cloud === "saving" || pending.cloud === "failed") enqueueUpload(pending.id, who);
    }
  } catch {
    // Nothing can be read here; nothing can be sent.
  }
}

if (typeof window !== "undefined") window.addEventListener("online", () => void resumeUploads());

// ----------------------------------------------------------------- the list --

/** The files to show, the most recently opened first: the account's, or this device's. */
export async function listLibrary(): Promise<LibraryEntry[]> {
  await sweepEndedSessions();
  const who = owner;
  let here: LibraryEntry[];
  try {
    here = (await allEntries()).filter(ownedBy(who));
  } catch {
    here = [];
  }
  if (!who) return newestFirst(here);

  const files = await remoteList(who);
  if (owner !== who) return [];
  // Offline: what this browser holds of the account's files.
  if (!files) return newestFirst(here.map((e) => ({ ...e, local: true })));

  const mine = new Map(here.map((e) => [e.id, e]));
  const listed: LibraryEntry[] = [];
  for (const file of files) {
    const copy = mine.get(file.id);
    mine.delete(file.id);
    listed.push({
      id: file.id,
      name: file.name,
      size: file.size,
      pages: file.pages,
      starred: file.starred,
      scanned: file.scanned,
      signed: file.signed,
      hash: file.hash,
      openedAt: Math.max(file.openedAt, copy?.openedAt ?? 0),
      thumbnail: copy?.thumbnail ?? null,
      thumbnailUrl: file.hasThumbnail ? `${fileUrl(file.id)}/thumbnail?v=${file.updatedAt}` : null,
      owner: who,
      // A newer version on its way is still on its way.
      cloud: copy && copy.hash !== file.hash && (copy.cloud === "saving" || copy.cloud === "failed") ? copy.cloud : "saved",
      local: Boolean(copy),
    });
  }
  for (const rest of mine.values()) {
    // In the account once, and not any more: deleted from another device.
    if (rest.cloud === "saved") {
      await forgetHere(rest.id).catch(() => {});
      continue;
    }
    listed.push({ ...rest, local: true });
  }
  return newestFirst(listed);
}

/** The bytes of one file: this browser's copy, or the account's. Null when there is neither. */
export async function libraryBytes(id: string): Promise<Uint8Array | null> {
  try {
    const kept = await entry(id);
    if (kept && ownedBy(owner)(kept)) {
      const bytes = await localBytes(id);
      if (bytes) return bytes;
    }
  } catch {
    // Try the account.
  }
  const who = owner;
  if (!who) return null;
  try {
    const response = await fetch(fileUrl(id), { credentials: "same-origin" });
    if (response.status === 401) signedOutUnderneath();
    if (!response.ok) return null;
    const bytes = new Uint8Array(await response.arrayBuffer());
    const known = remote?.owner === who ? remote.files.find((f) => f.id === id) : undefined;
    // Kept here as a copy of the account's file, so it opens at once next time.
    if (known && (await digest(bytes)) === known.hash && owner === who) {
      await putEntry(
        {
          id,
          name: known.name,
          size: known.size,
          pages: known.pages,
          openedAt: known.openedAt,
          starred: known.starred,
          scanned: known.scanned,
          signed: known.signed,
          hash: known.hash,
          thumbnail: null,
          owner: who,
          cloud: "saved",
        },
        bytes,
      ).catch(() => {});
      await trim().catch(() => {});
    }
    return bytes;
  } catch {
    return null;
  }
}

export async function digest(bytes: Uint8Array): Promise<string> {
  const hashed = await crypto.subtle.digest("SHA-256", bytes as Uint8Array<ArrayBuffer>);
  return [...new Uint8Array(hashed)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * Keep a file, or bring the one already kept to the top; signed in, also save
 * it to the account.
 *
 * A file is the same file when its name and contents are: opening it again
 * finds the entry rather than adding a second, and keeps its star. Only the
 * current list's own entries are looked at, so a file opened in one account
 * never becomes an entry of another. Returns the entry's id, or null when
 * nothing could be kept.
 */
export async function remember(
  name: string,
  bytes: Uint8Array,
  facts: Pick<LibraryEntry, "pages" | "scanned" | "signed">,
  reuse: string | null = null,
): Promise<string | null> {
  const who = owner;
  try {
    await sweepEndedSessions();
    const hash = await digest(bytes);
    const mine = (await allEntries()).filter(ownedBy(who));
    const existing = mine.find((e) => e.id === reuse || (e.name === name && e.hash === hash));
    const listedRemotely = who && remote?.owner === who ? remote.files.find((f) => f.id === (existing?.id ?? reuse)) : undefined;
    const id = existing?.id ?? listedRemotely?.id ?? crypto.randomUUID();
    const unchanged = (existing?.hash ?? listedRemotely?.hash) === hash;

    let cloud: CloudState | undefined;
    if (who) {
      if (existing?.cloud === "device") cloud = "device";
      else if (unchanged && (existing?.cloud === "saved" || (!existing && listedRemotely))) cloud = "saved";
      else cloud = "saving";
    }
    const kept: LibraryEntry = {
      id,
      name,
      size: bytes.length,
      pages: facts.pages,
      openedAt: Date.now(),
      starred: existing?.starred ?? listedRemotely?.starred ?? false,
      scanned: facts.scanned,
      signed: facts.signed,
      hash,
      thumbnail: existing?.thumbnail ?? null,
      owner: who,
    };
    if (cloud) kept.cloud = cloud;
    // A device file lasts as long as this browser session.
    if (!who) kept.session = deviceSession();
    // The bytes only when they are new: reopening a kept file changes when it
    // was opened, not what it holds.
    await putEntry(kept, existing?.hash !== hash ? bytes : null);
    await trim();
    if (who && cloud === "saving") enqueueUpload(id, who);
    else if (who && cloud === "saved") void send(id, "PATCH", JSON.stringify({ openedAt: kept.openedAt }), { "content-type": "application/json" });
    return id;
  } catch {
    return null;
  }
}

/** Change what is recorded about a file without touching its bytes; signed in, in the account too. */
export async function updateEntry(id: string, change: Partial<Omit<LibraryEntry, "id">>): Promise<void> {
  try {
    const who = owner;
    const current = await modifyEntry(id, (kept) => (ownedBy(who)(kept) ? { ...kept, ...change } : null));
    if (!who || current?.cloud === "device") return;
    // On its way to the account: until its bytes land, the account may not
    // have the file at all, and would answer 404. The upload sends this change
    // once they have.
    if (current?.cloud === "saving") return;
    const patch: Record<string, unknown> = {};
    if (change.name !== undefined) patch.name = change.name;
    if (change.starred !== undefined) patch.starred = change.starred;
    // A file stuck on its way answers 404 here, and is fine: the upload that
    // gets it there carries what is kept here, this change included.
    if (Object.keys(patch).length) await send(id, "PATCH", JSON.stringify(patch), { "content-type": "application/json" });
    if (change.thumbnail) await send(id, "PUT-THUMBNAIL", change.thumbnail, { "content-type": change.thumbnail.type || "image/webp" });
  } catch {
    // The library is a convenience; the document is unaffected.
  }
}

/**
 * Takes a file off the list. Signed out, that is this device's list alone and
 * the file itself is untouched. Signed in, it deletes the file from the
 * account, on every device, and gives its storage back.
 */
export async function forget(id: string): Promise<boolean> {
  try {
    const current = await entry(id);
    if (owner && current?.cloud !== "device") {
      const response = await send(id, "DELETE");
      if (!response || (!response.ok && response.status !== 404)) {
        problem(t("That file couldn’t be deleted from your account right now. Please try again."));
        return false;
      }
    }
    if (!current || ownedBy(owner)(current)) await forgetHere(id);
    return true;
  } catch {
    return false;
  }
}

/** Keeps a file of the account's on this device only, deleting it from the account. */
export async function keepOnDeviceOnly(id: string): Promise<void> {
  if (!owner) return;
  const bytes = await libraryBytes(id);
  const current = await entry(id);
  if (!bytes || !current) {
    problem(t("That file couldn’t be kept on this device. Please try again."));
    return;
  }
  const response = await send(id, "DELETE");
  if (!response || (!response.ok && response.status !== 404)) {
    problem(t("That file couldn’t be removed from your account right now. Please try again."));
    return;
  }
  await setCloud(id, "device");
  changed();
}

/** Saves a file kept on this device only to the account after all. */
export async function saveToAccount(id: string): Promise<void> {
  const who = owner;
  if (!who) return;
  await setCloud(id, "saving");
  enqueueUpload(id, who);
  changed();
}

/** How many of this device's own files (opened while signed out) there are. */
export async function deviceFileCount(): Promise<number> {
  await sweepEndedSessions();
  try {
    return (await allEntries()).filter(ownedBy(null)).length;
  } catch {
    return 0;
  }
}

/** Moves this device's own files into the signed-in account, and saves them there. */
export async function addDeviceFiles(): Promise<void> {
  const who = owner;
  if (!who) return;
  for (const file of (await allEntries()).filter(ownedBy(null))) {
    const { session: _session, ...adopted } = file;
    await putEntry({ ...adopted, owner: who, cloud: "saving" }, null);
    enqueueUpload(file.id, who);
  }
  changed();
}

/**
 * Takes an account's files out of this browser, on signing out. What is in
 * the account goes; what has not reached it yet stays, hidden from everyone
 * but that account, and is sent when it signs in here again. Losing a file
 * because somebody signed out before it finished uploading would be worse
 * than keeping it a little longer.
 */
export async function forgetAccountFiles(account: string): Promise<void> {
  try {
    for (const file of (await allEntries()).filter(ownedBy(account))) {
      if (file.cloud === "saved") await forgetHere(file.id);
    }
  } catch {
    // Nothing kept, or nothing that can be removed now.
  }
  if (owner === account) remote = null;
}

/**
 * Deletes every one of the account's files from the account, and this
 * browser's copies of them. The account page's own "Delete account" leaves
 * what apps keep to the apps; this is how OnePDF's is removed.
 */
export async function deleteAllAccountFiles(): Promise<boolean> {
  const who = owner;
  if (!who) return false;
  try {
    const response = await fetch(`${API}files`, { method: "DELETE", headers: WRITE_HEADERS, credentials: "same-origin" });
    if (response.status === 401) signedOutUnderneath();
    if (!response.ok) return false;
    for (const file of (await allEntries()).filter(ownedBy(who))) await forgetHere(file.id);
    remote = null;
    changed();
    return true;
  } catch {
    return false;
  }
}

/** Make room. This device's list: drop the oldest unstarred files. An account's: drop only copies of files the account has. */
async function trim(): Promise<void> {
  const who = owner;
  const mine = newestFirst((await allEntries()).filter(ownedBy(who)));
  const over = mine.length - LIBRARY_LIMIT;
  if (over <= 0) return;
  const spare = who ? mine.filter((e) => e.cloud === "saved") : mine.filter((e) => !e.starred);
  for (const extra of spare.slice(-over)) await forgetHere(extra.id);
}

export function matchesFilter(entry: LibraryEntry, filter: LibraryFilter): boolean {
  switch (filter) {
    case "recent":
      return true;
    case "starred":
      return entry.starred;
    case "scanned":
      return entry.scanned;
    case "signed":
      return entry.signed;
  }
}

/** "Today", "Yesterday", a weekday within the week, else the date. */
export function whenOpened(at: number, now = Date.now()): string {
  const day = (time: number) => {
    const date = new Date(time);
    return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  };
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  if (days <= 0) return t("Today");
  if (days === 1) return t("Yesterday");
  const language = localeInfo[locale()].tag;
  if (days < 7) return new Date(at).toLocaleDateString(language, { weekday: "short" });
  return new Date(at).toLocaleDateString(language, { month: "short", day: "numeric" });
}

/** A byte count the way a person reads one. */
export function sizeOf(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const shown = value < 10 ? formatNumber(value, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) : formatNumber(Math.round(value));
  return `${shown} ${units[unit]}`;
}
