/**
 * What every side-panel page shares: how an engine call is run so a refusal
 * is reported rather than lost, how files are handed to the person, and the
 * card that says a job is done.
 */

import { useCallback, type ReactNode } from "react";

import type { Engine } from "../engine/client";
import type { TitanPdfCanvasBounds } from "../engine/generated/api";
import { t } from "../i18n";
import type { Preset, Target } from "./catalog";
import { asFiles, downloadFiles, handsOver, offer } from "./Handover";

export interface PanelProps {
  engine: Engine;
  documentId: number;
  documentName: string;
  /** Bumped whenever the document may have changed. */
  version: number;
  /** The document's bytes, for the calls that work on a file rather than a session. */
  bytes: () => Promise<Uint8Array>;
  password: string | null;
  pageCount: number;
  pageIndex: number;
  onGoToPage: (index: number) => void;
  /** Something changed in the open session: re-render the page. */
  onEdited: () => void;
  /** A whole new document came back from a bytes-to-bytes operation. */
  /** `password` is what the new bytes open with, when it is not the old one. */
  onReplaceBytes: (bytes: Uint8Array, reason: string, password?: string | null) => Promise<void>;
  onError: (message: string) => void;
  /** Pages the engine says are pictures of text, and why recognition cannot run, if it cannot. */
  scannedPages: number;
  recognitionBlocked: string | null;
  onRecognize: () => Promise<void>;
  /** Something is already running, and a second job would race it. */
  busy: boolean;
  /** Point at a stretch of a page, or stop pointing. */
  onFound: (found: { pageIndex: number; bounds: TitanPdfCanvasBounds } | null) => void;
  /** Open another tool's page. */
  onOpen: (target: Target) => void;
  /** What the page was opened already set up to do: Convert's format, Merge's other files. */
  preset: Preset | null;
}

/** Run an engine call, reporting a refusal rather than letting it vanish. */
export function useRun(onError: (message: string) => void) {
  return useCallback(
    async <T,>(call: () => Promise<T>, after?: (value: T) => void): Promise<T | null> => {
      try {
        const value = await call();
        after?.(value);
        return value;
      } catch (error) {
        onError(error instanceof Error ? error.message : String(error));
        return null;
      }
    },
    [onError],
  );
}

/**
 * Wrap a whole async click handler, so nothing it awaits can reject into the
 * void.
 *
 * `useRun` guards one engine call. A handler that fetches the document's bytes
 * first has a second await outside it, and when that one threw, which it does
 * the moment a bytes-to-bytes operation has replaced the document under it:
 * the rejection reached nothing and surfaced only as "Uncaught (in promise)"
 * in the console.
 */
export function useGuard(onError: (message: string) => void) {
  return useCallback(
    (action: () => Promise<void>) => () => {
      void action().catch((error: unknown) => {
        onError(error instanceof Error ? error.message : String(error));
      });
    },
    [onError],
  );
}

/** Ask for files of the kinds `accept` names; none if the person cancels. */
export async function pickFiles(accept: string, multiple = true): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = accept;
    input.multiple = multiple;
    input.onchange = () => resolve([...(input.files ?? [])]);
    input.oncancel = () => resolve([]);
    input.click();
  });
}

/** The file name without its extension, to name what is made from it. */
export const stem = (name: string): string => name.replace(/\.[^.]+$/, "") || "document";

export interface OutFile {
  name: string;
  data: Uint8Array;
  type: string;
}

/**
 * Hand the person a file: on a phone through the share sheet, from a tap of
 * their own (Handover); elsewhere as a download.
 *
 * An object URL rather than a data one: a PDF is megabytes, and a data URL of
 * that size is a string the browser has to keep whole.
 */
export function download(file: OutFile) {
  const files = asFiles([file]);
  if (handsOver(files)) void offer(files);
  else downloadFiles(files);
}

type DirectoryPicker = (options?: { mode?: "readwrite" }) => Promise<FileSystemDirectoryHandle>;

/**
 * Hand over several files at once.
 *
 * Into a folder the person chooses, where the browser can write one: a
 * dozen separate downloads is a dozen prompts, or a browser that stops after
 * the first. Elsewhere, one download each. A name already in the folder gets
 * a number rather than being written over. Returns where they went, in words.
 */
export async function saveFiles(files: OutFile[]): Promise<string> {
  const handed = asFiles(files);
  if (handsOver(handed)) return (await offer(handed)) ? t("Saved") : t("Not saved");
  if (files.length === 1) {
    download(files[0]!);
    return t("Downloaded");
  }
  const picker = (window as Window & { showDirectoryPicker?: DirectoryPicker }).showDirectoryPicker;
  if (picker) {
    const folder = await picker({ mode: "readwrite" });
    for (const file of files) {
      const name = await freeName(folder, file.name);
      const handle = await folder.getFileHandle(name, { create: true });
      const writable = await handle.createWritable();
      await writable.write(file.data as Uint8Array<ArrayBuffer>);
      await writable.close();
    }
    return t("Saved to the folder “{name}”", { name: folder.name });
  }
  for (const file of files) {
    download(file);
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  return t("Downloaded");
}

async function freeName(folder: FileSystemDirectoryHandle, name: string): Promise<string> {
  const dot = name.lastIndexOf(".");
  const base = dot > 0 ? name.slice(0, dot) : name;
  const extension = dot > 0 ? name.slice(dot) : "";
  for (let copy = 1; ; copy++) {
    const candidate = copy === 1 ? name : `${base} (${copy})${extension}`;
    try {
      await folder.getFileHandle(candidate);
    } catch {
      return candidate;
    }
  }
}

/** A job finished: what came of it, and what can be done with the result. */
export function DoneCard({ title, children, actions }: { title: string; children?: ReactNode; actions?: ReactNode }) {
  return (
    <div className="done-card" role="status">
      <span className="done-title">{title}</span>
      {children && <div className="done-body">{children}</div>}
      {actions && <div className="done-actions">{actions}</div>}
    </div>
  );
}

/**
 * A titled group of a panel page's controls.
 *
 * Every page is built of these, so each reads the same way: what the group is
 * about, then its controls, with a rule between one group and the next.
 */
export function Section({ title, children, className }: { title?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <section className={className ? `side-section ${className}` : "side-section"}>
      {title && <h5 className="side-heading">{title}</h5>}
      {children}
    </section>
  );
}

/**
 * One of several choices: a row with a radio mark, lit when chosen. In a
 * container marked `options-tiles` the same rows lay out as a grid of tiles.
 * The label is all it shows; `detail` is there on hover.
 */
export function Choice({
  label,
  detail,
  icon,
  chosen,
  onChoose,
  disabled = false,
}: {
  label: string;
  detail?: string;
  icon?: ReactNode;
  chosen: boolean;
  onChoose: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      className={chosen ? "option option-on" : "option"}
      title={detail}
      aria-pressed={chosen}
      onClick={onChoose}
      disabled={disabled}
    >
      {icon && <span className="option-icon">{icon}</span>}
      <span className="option-text">
        <span className="option-label">{label}</span>
      </span>
    </button>
  );
}
