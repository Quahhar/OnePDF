/**
 * Edits on their way to the engine.
 *
 * A paragraph's edit is not handed to the engine the moment Done is pressed:
 * the faces it is set in are fetched first (libraryFonts.ts), from this site
 * or from Google Fonts, and only then does the edit go. For that moment the
 * edit exists nowhere the engine can see. The engine's worker answers calls in
 * the order they arrive, so anything that reads the whole document in that
 * window reads it without the edit: Done followed at once by Save wrote the
 * file as it was before, said "Saved", and then made the edit, unsaved.
 *
 * So every edit that waits on something before reaching the engine is tracked
 * here, and everything that reads the whole document — saving it, converting
 * it, handing its bytes to a tool — waits for the edits first.
 */

const pending = new Map<number, Set<Promise<unknown>>>();

/** Tracks `work`, an edit to `documentId` that has not reached the engine yet, until it settles. */
export function trackEdit<T>(documentId: number, work: Promise<T>): Promise<T> {
  let edits = pending.get(documentId);
  if (!edits) {
    edits = new Set();
    pending.set(documentId, edits);
  }
  const tracked = edits;
  tracked.add(work);
  const done = () => {
    tracked.delete(work);
    if (tracked.size === 0 && pending.get(documentId) === tracked) pending.delete(documentId);
  };
  work.then(done, done);
  return work;
}

/** Resolves once every edit tracked for `documentId` has reached the engine or failed, including any begun while waiting. */
export async function editsLanded(documentId: number): Promise<void> {
  for (let edits = pending.get(documentId); edits && edits.size > 0; edits = pending.get(documentId)) {
    await Promise.allSettled([...edits]);
  }
}

/** Whether an edit to `documentId` is still on its way. */
export function editsPending(documentId: number): boolean {
  return (pending.get(documentId)?.size ?? 0) > 0;
}
