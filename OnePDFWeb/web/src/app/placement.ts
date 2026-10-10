/**
 * What the tools that put words or a picture on the page are given to put
 * there.
 *
 * These used to be asked for in a browser prompt after the box was drawn: a
 * grey system dialog over the page, for every note and every stamp. They are
 * now fields in the side panel, beside the tool's other settings. A field that
 * is filled in before the drag is used straight away; an empty one leaves the
 * box waiting on the page while the panel asks for it.
 */

import { msg, t } from "../i18n";
import type { Tool } from "./tools";

export interface PickedImage {
  bytes: Uint8Array;
  name: string;
  /** Width ÷ height, when the browser could read it. */
  aspect: number | null;
}

/** The tools whose placement needs words, and the words each is holding. */
export type Worded = "text" | "textBox" | "note" | "link" | "stamp";

export type PlacementContent = Record<Worded, string> & { image: PickedImage | null };

/** Nothing typed yet, and the commonest stamp, in the language in use. */
export const emptyContent = (): PlacementContent => ({ text: "", textBox: "", note: "", link: "", stamp: t("APPROVED"), image: null });

/** A worded tool's field. Its label and placeholder are English, shown through `t()`. */
export interface WordedField {
  label: string;
  placeholder: string;
  multiline: boolean;
  /**
   * Whether the words stay for the next one. A stamp's label is reused:
   * "PAID" down a column of invoices, but a note's words belong to the one
   * note they were written for.
   */
  keep: boolean;
}

export const wordedFields: Record<Worded, WordedField> = {
  text: {
    label: msg("Text"),
    placeholder: msg("Your text"),
    multiline: true,
    keep: false,
  },
  textBox: {
    label: msg("Comment"),
    placeholder: msg("Your comment"),
    multiline: true,
    keep: false,
  },
  note: {
    label: msg("Note"),
    placeholder: msg("Your note"),
    multiline: true,
    keep: false,
  },
  link: {
    label: msg("Link to"),
    placeholder: msg("https://… or page number"),
    multiline: false,
    keep: false,
  },
  stamp: {
    label: msg("Stamp"),
    placeholder: msg("APPROVED"),
    multiline: false,
    keep: true,
  },
};

/** Labels a stamp is most often given, offered as one-click choices. */
export const stampLabels = [msg("APPROVED"), msg("PAID"), msg("DRAFT"), msg("CONFIDENTIAL"), msg("REVIEWED"), msg("VOID")];

export const isWorded = (tool: Tool): tool is Worded => tool in wordedFields;

/** Ask the browser for an image file. */
export async function pickImage(): Promise<PickedImage | null> {
  const file = await new Promise<File | null>((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "image/png,image/jpeg";
    input.onchange = () => resolve(input.files?.[0] ?? null);
    input.oncancel = () => resolve(null);
    input.click();
  });
  if (!file) return null;
  const bytes = new Uint8Array(await file.arrayBuffer());
  return { bytes, name: file.name, aspect: await imageShape(bytes) };
}

/**
 * A picture's width ÷ height, read from the bytes.
 *
 * Null when the browser cannot read them: in which case the engine is handed
 * the box as drawn and refuses the bytes itself, which is the refusal worth
 * showing.
 */
export async function imageShape(bytes: Uint8Array): Promise<number | null> {
  const blob = new Blob([bytes as BlobPart]);
  try {
    // `createImageBitmap` reads the header and decodes off the main thread;
    // only its width and height are wanted here.
    const bitmap = await createImageBitmap(blob);
    const { width, height } = bitmap;
    bitmap.close();
    return width > 0 && height > 0 ? width / height : null;
  } catch {
    return null;
  }
}
