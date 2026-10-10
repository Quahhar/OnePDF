/**
 * The document being written, kept in this browser while it is written: a
 * reload, a closed tab or a crash does not lose it, and "Create PDF" does not
 * end it (the PDF can be made again after a change).
 *
 * Kept by the same rule as a signed-out file (library.ts): for this browser
 * session, and at most a day since it was last changed. And it is the
 * writer's: it carries who was signed in when it was written, is never shown
 * to another account, and goes when they sign out. Until 2026-10-08 it carried neither,
 * so the next person at a shared computer opened the writer to the last
 * person's document (TensorActivity's 08-implementation-log.md §22).
 *
 * In IndexedDB rather than localStorage: pictures are kept inside the
 * document as `data:` addresses, which outgrow localStorage's few megabytes.
 * Never uploaded; a browser that refuses storage (a private window, blocked
 * site data) only means the draft lives as long as the page.
 */

import { DEVICE_FILE_LIFETIME_MS, deviceSession, libraryOwner } from "../library";
import type { WriterSettings } from "./fromHtml";

export interface Draft {
  html: string;
  settings: WriterSettings;
  savedAt: number;
}

/** What is stored: the draft, and whose and which session's it is. */
interface Kept extends Draft {
  owner?: string | null;
  session?: string;
}

const DATABASE = "onepdf-writer";
const STORE = "drafts";
const KEY = "current";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function run<T>(mode: IDBTransactionMode, work: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const database = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const request = work(database.transaction(STORE, mode).objectStore(STORE));
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } finally {
    database.close();
  }
}

/** Whether a kept draft's time is up: its session ended, or a day passed. */
export function draftExpired(kept: Pick<Kept, "session" | "savedAt">, session: string, now: number = Date.now()): boolean {
  return kept.session !== session || !(now - (kept.savedAt ?? 0) < DEVICE_FILE_LIFETIME_MS);
}

/**
 * Whether the person signed in now may see a kept draft. Their own, yes. One
 * written signed out, yes, in its session: somebody who signs in half way
 * through writing must not find the page empty; the next save makes it
 * theirs. Another account's, never: that is the shared-computer case.
 */
export function draftVisibleTo(kept: Pick<Kept, "owner">, current: string | null): boolean {
  const owner = kept.owner ?? null;
  return owner === null || owner === current;
}

/**
 * The draft, if it is still in its time and may be shown to whoever is signed
 * in now. One whose time is up is deleted. Another account's is left alone,
 * not shown: who is signed in may not be settled yet when the writer opens,
 * and a draft must not be lost to that.
 */
export async function loadDraft(): Promise<Draft | null> {
  try {
    const kept = (await run("readonly", (store) => store.get(KEY))) as Kept | undefined;
    if (!kept || typeof kept.html !== "string") return null;
    if (draftExpired(kept, deviceSession())) {
      await clearDraft();
      return null;
    }
    if (!draftVisibleTo(kept, libraryOwner())) return null;
    return { html: kept.html, settings: kept.settings, savedAt: kept.savedAt };
  } catch {
    return null;
  }
}

export async function saveDraft(draft: Draft): Promise<void> {
  try {
    const kept: Kept = { ...draft, owner: libraryOwner(), session: deviceSession() };
    await run("readwrite", (store) => store.put(kept, KEY));
  } catch {
    // Kept for this page only.
  }
}

export async function clearDraft(): Promise<void> {
  try {
    await run("readwrite", (store) => store.delete(KEY));
  } catch {
    // Nothing kept to clear.
  }
}

/** On signing out: the draft goes if it is theirs. */
export async function forgetDraftOf(account: string): Promise<void> {
  try {
    const kept = (await run("readonly", (store) => store.get(KEY))) as Kept | undefined;
    if (kept && kept.owner === account) await clearDraft();
  } catch {
    // Nothing kept, or nothing that can be removed now.
  }
}
