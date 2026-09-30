import type { Engine } from "../engine/client";
import type { TitanPdfTextFormat } from "../engine/generated/api";

/**
 * The engine's open font library, fetched face by face as text needs it.
 *
 * The engine carries the catalogue (families, where each face is, its SHA-256
 * and small pictures of its letters) but none of the files. Before an edit is
 * committed it is asked which faces the edit would draw with that it does not
 * have yet (`pdfFontsWanted`): a family picked from the library, letters a
 * document's subset lacks drawn in their own family, a real bold, the face a
 * scan's words were printed in. Those are fetched from where the catalogue
 * says and handed over (`installLibraryFont`), which checks each file. A face
 * that cannot be fetched is left out: the edit still goes through, set as it
 * was before the library existed.
 */

/** Each face's file, fetched once per page load; the browser caches it too. */
const files = new Map<string, Promise<Uint8Array | null>>();

function fetchFace(url: string): Promise<Uint8Array | null> {
  let file = files.get(url);
  if (!file) {
    file = fetch(url, { mode: "cors" })
      .then(async (response) => (response.ok ? new Uint8Array(await response.arrayBuffer()) : null))
      .catch(() => null);
    files.set(url, file);
    // A failed fetch is tried again next time, when the network may be back.
    void file.then((bytes) => bytes === null && files.delete(url));
  }
  return file;
}

/**
 * Fetch and hand the engine every library face committing this edit would
 * draw with. Resolves to the families that could not be fetched.
 */
export async function prepareLibraryFonts(
  engine: Engine,
  documentId: number,
  elementIds: readonly number[],
  text: string,
  formats: readonly TitanPdfTextFormat[],
): Promise<string[]> {
  let wanted;
  try {
    wanted = await engine.pdfFontsWanted(documentId, [...elementIds], text, [...formats]);
  } catch {
    return [];
  }
  const missed: string[] = [];
  await Promise.all(
    wanted.map(async (face) => {
      const bytes = await fetchFace(face.url);
      try {
        if (bytes === null) throw new Error("not fetched");
        await engine.installLibraryFont(face.id, bytes);
      } catch {
        if (!missed.includes(face.family)) missed.push(face.family);
      }
    }),
  );
  return missed;
}

/** Families already loaded into the browser for showing text as it is typed. */
const shown = new Map<string, Promise<void>>();

/**
 * Load a library family into the browser under its own name, so text set in
 * it is shown in it while it is typed, before the engine has drawn a thing.
 */
export function showLibraryFamily(engine: Engine, family: string): Promise<void> {
  let loading = shown.get(family);
  if (!loading) {
    loading = engine
      .pdfLibraryFontFaces(family)
      .then(async (faces) => {
        await Promise.all(
          faces.map(async (face) => {
            const font = new FontFace(family, `url(${JSON.stringify(face.url)})`, {
              weight: String(face.weight),
              style: face.italic ? "italic" : "normal",
              display: "swap",
            });
            try {
              document.fonts.add(await font.load());
            } catch {
              // Shown in the nearest face instead; the page is drawn right.
            }
          }),
        );
      })
      .catch(() => undefined);
    shown.set(family, loading);
  }
  return loading;
}
