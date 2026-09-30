import type { Engine } from "../engine/client";

/**
 * The fonts a document embeds, loaded into the browser so text opened for
 * typing is shown in them.
 *
 * A PDF font is usually a subset: a browser draws the characters it has and
 * falls back, character by character, to the next family in the list for the
 * rest, which the editor names after the font's own family. A program the
 * browser will not load at all is left out; the fallbacks show the text.
 */
export interface DocumentFonts {
  /** Load the fonts `keys` name; resolves to every one loaded so far. */
  load(keys: readonly string[]): Promise<ReadonlyMap<string, string>>;
}

/** One set per engine and document: a restarted engine gives ids out again. */
const byEngine = new WeakMap<Engine, Map<number, DocumentFonts>>();

/** Browser-safe family names, unique to a document and font. */
let counter = 0;

export function documentFonts(engine: Engine, documentId: number): DocumentFonts {
  let byDocument = byEngine.get(engine);
  if (!byDocument) {
    byDocument = new Map();
    byEngine.set(engine, byDocument);
  }
  const known = byDocument.get(documentId);
  if (known) return known;

  const loaded = new Map<string, string>();
  const pending = new Map<string, Promise<void>>();

  const loadOne = async (key: string) => {
    const program = await engine.pdfDocumentFontProgram(documentId, key);
    if (!program) return;
    const family = `OnePDF Document ${++counter}`;
    const face = new FontFace(family, program.bytes as Uint8Array<ArrayBuffer>, {
      weight: String(program.weight),
      style: program.italic ? "italic" : "normal",
      display: "block",
    });
    try {
      await face.load();
    } catch {
      return;
    }
    document.fonts.add(face);
    loaded.set(key, family);
  };

  const fonts: DocumentFonts = {
    async load(keys) {
      const wanted = [...new Set(keys)].filter((key) => !loaded.has(key));
      await Promise.all(
        wanted.map((key) => {
          let loading = pending.get(key);
          if (!loading) {
            loading = loadOne(key).catch(() => undefined);
            pending.set(key, loading);
          }
          return loading;
        }),
      );
      return new Map(loaded);
    },
  };
  byDocument.set(documentId, fonts);
  return fonts;
}
