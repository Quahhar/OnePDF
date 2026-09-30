/**
 * The files opened here before, kept in this browser so the home screen can
 * offer them again.
 *
 * Everything stays on the machine: IndexedDB belongs to this site in this
 * browser and nothing here sends it anywhere. A copy of each file is kept
 * rather than a handle to it, because a handle can be re-read only in
 * Chromium, and only after asking again: a list of recent files that works in
 * one browser and asks permission for every one of them is not a list anyone
 * uses.
 *
 * Every call here may fail: a private window, storage switched off, a full
 * disk, and none of them may take the app down with it: the library is a
 * convenience, and the document is what matters. Failures come back as an
 * empty list or a no-op.
 */

export interface LibraryEntry {
  id: string;
  name: string;
  /** Bytes, of the copy kept here. */
  size: number;
  pages: number;
  /** Milliseconds since the epoch. */
  openedAt: number;
  starred: boolean;
  /** The engine found pages that are pictures of text. */
  scanned: boolean;
  /** The file carries at least one digital signature. */
  signed: boolean;
  /** SHA-256 of the copy kept here, so opening the same file again finds it. */
  hash: string;
  /** The first page, small. */
  thumbnail: Blob | null;
}

export type LibraryFilter = "recent" | "starred" | "scanned" | "signed";

/** How many files are kept. The oldest unstarred ones make room for new ones. */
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

/** Every file kept, the most recently opened first. */
export async function listLibrary(): Promise<LibraryEntry[]> {
  try {
    const db = await database();
    const entries = await result(db.transaction(ENTRIES).objectStore(ENTRIES).getAll() as IDBRequest<LibraryEntry[]>);
    return entries.sort((a, b) => b.openedAt - a.openedAt);
  } catch {
    return [];
  }
}

/** The copy kept of one file, or null when it is gone. */
export async function libraryBytes(id: string): Promise<Uint8Array | null> {
  try {
    const db = await database();
    const stored = await result(db.transaction(FILES).objectStore(FILES).get(id) as IDBRequest<ArrayBuffer | undefined>);
    return stored ? new Uint8Array(stored) : null;
  } catch {
    return null;
  }
}

export async function digest(bytes: Uint8Array): Promise<string> {
  const hashed = await crypto.subtle.digest("SHA-256", bytes as Uint8Array<ArrayBuffer>);
  return [...new Uint8Array(hashed)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
}

/**
 * Keep a file, or bring the one already kept to the top.
 *
 * A file is the same file when its name and contents are: opening it again
 * from disk finds the entry rather than adding a second, and keeps its star.
 * Returns the entry's id, or null when nothing could be kept.
 */
export async function remember(
  name: string,
  bytes: Uint8Array,
  facts: Pick<LibraryEntry, "pages" | "scanned" | "signed">,
  reuse: string | null = null,
): Promise<string | null> {
  try {
    const hash = await digest(bytes);
    const db = await database();
    const existing = (await listLibrary()).find((entry) => entry.id === reuse || (entry.name === name && entry.hash === hash));
    const entry: LibraryEntry = {
      id: existing?.id ?? crypto.randomUUID(),
      name,
      size: bytes.length,
      pages: facts.pages,
      openedAt: Date.now(),
      starred: existing?.starred ?? false,
      scanned: facts.scanned,
      signed: facts.signed,
      hash,
      thumbnail: existing?.thumbnail ?? null,
    };
    const write = db.transaction([ENTRIES, FILES], "readwrite");
    write.objectStore(ENTRIES).put(entry);
    // The bytes only when they are new: reopening a kept file changes when it
    // was opened, not what it holds. A plain ArrayBuffer of exactly the file,
    // since a view onto a larger buffer would store the whole buffer.
    if (existing?.hash !== hash) write.objectStore(FILES).put(bytes.slice().buffer, entry.id);
    await finished(write);
    await trim();
    return entry.id;
  } catch {
    return null;
  }
}

/** Change what is recorded about a file without touching its bytes. */
export async function updateEntry(id: string, change: Partial<Omit<LibraryEntry, "id">>): Promise<void> {
  try {
    const db = await database();
    const read = db.transaction(ENTRIES, "readwrite");
    const store = read.objectStore(ENTRIES);
    const current = await result(store.get(id) as IDBRequest<LibraryEntry | undefined>);
    if (current) store.put({ ...current, ...change });
    await finished(read);
  } catch {
    // The library is a convenience; the document is unaffected.
  }
}

export async function forget(id: string): Promise<void> {
  try {
    const db = await database();
    const write = db.transaction([ENTRIES, FILES], "readwrite");
    write.objectStore(ENTRIES).delete(id);
    write.objectStore(FILES).delete(id);
    await finished(write);
  } catch {
    // Nothing to undo.
  }
}

/** Drop the oldest unstarred files past the limit. */
async function trim(): Promise<void> {
  // Newest first, so the oldest unstarred are at the end.
  const entries = await listLibrary();
  const over = entries.length - LIBRARY_LIMIT;
  if (over <= 0) return;
  for (const entry of entries.filter((candidate) => !candidate.starred).slice(-over)) await forget(entry.id);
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
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return new Date(at).toLocaleDateString(undefined, { weekday: "short" });
  return new Date(at).toLocaleDateString(undefined, { month: "short", day: "numeric" });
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
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}
