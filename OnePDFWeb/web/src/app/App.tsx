import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent, type FormEvent } from "react";

import { EngineError } from "../engine/errors";
import { chooseRecognizers, scriptsOf } from "../ocr/languages";
import { recognizeScannedPages, type ScanProgress } from "../ocr/scan";
import { Article, NotFound } from "../site/Article";
import { Landing } from "../site/Landing";
import { accepts, type Input, type SitePage } from "../site/pages";
import { catalog, type Target } from "./catalog";
import { CommandPalette, type PaletteItem } from "./CommandPalette";
import { Dialog } from "./Dialog";
import { Home } from "./Home";
import { filterInAddress } from "./LibraryNav";
import { Icon } from "./icons";
import { isTyping } from "./keys";
import {
  forget,
  libraryBytes,
  listLibrary,
  remember,
  sizeOf,
  updateEntry,
  whenOpened,
  type LibraryEntry,
  type LibraryFilter,
} from "./library";
import { getEngine, getRecognizer, loadModelsManifest, modelsManifestUrl, ocrBackend, RECOGNITION_DPI } from "./services";
import { setTheme, useTheme } from "./theme";
import type { OpenDocument } from "./Workspace";

/**
 * The editor loads when a file opens, not with the page: a visitor reading a
 * tool's page downloads the page, and the editor only once they use it.
 */
const Workspace = lazy(() => import("./Workspace").then((module) => ({ default: module.Workspace })));

/** A file that would not open, kept so a password can be tried. */
interface Locked {
  name: string;
  bytes: Uint8Array;
  message: string;
  libraryId: string | null;
  target: Target | null;
}

interface Notice {
  text: string;
  tone: "done" | "error" | "info";
}

/** A step that would lose unsaved work, waiting for a yes. */
interface Confirm {
  title: string;
  body: string;
  proceed: string;
  run: () => void;
}

interface Opening {
  password?: string | null;
  /** A rewrite of the open file (compressed, merged, signed…), not another file. */
  replace?: boolean;
  libraryId?: string | null;
  /** A tool to open once the file is. */
  target?: Target | null;
  /** The bytes exist nowhere else yet: made here from pictures or text. */
  made?: boolean;
}

/** How wide the library's page pictures are drawn, in pixels: twice the card, for sharp screens. */
const THUMBNAIL_WIDTH = 340;

/** The long side of an A4 sheet, in inches: pictures made into pages are sized to it. */
const A4_LONG_SIDE = 11.69;

const isPdf = (file: File) => file.type === "application/pdf" || /\.pdf$/i.test(file.name);
const isPicture = (file: File) => /^image\/(png|jpeg)$/.test(file.type) || /\.(png|jpe?g)$/i.test(file.name);
const isText = (file: File) => /^text\/(plain|markdown)$/.test(file.type) || /\.(txt|md|markdown)$/i.test(file.name);

/** What the open-a-file picker takes when no tool narrows it. */
const ANY_FILE = [
  accepts.pdf.accept,
  accepts.images.accept,
  accepts.text.accept,
  accepts.word.accept,
  accepts.excel.accept,
  accepts.powerpoint.accept,
].join(",");

/** The title a page had before a file opened over it. */
const pageTitle = typeof document === "undefined" ? "" : document.title;

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Pixels on each picture's long side, where the browser can read them. */
async function longSides(files: File[]): Promise<number[]> {
  const sides: number[] = [];
  for (const file of files) {
    try {
      const bitmap = await createImageBitmap(file);
      sides.push(Math.max(bitmap.width, bitmap.height));
      bitmap.close();
    } catch {
      // The engine reads it, or refuses it with its own reason.
    }
  }
  return sides;
}

interface AppProps {
  /** The page of the site this is: the home screen, a tool's page, or another. */
  page: SitePage;
}

export function App({ page }: AppProps) {
  const engine = getEngine();
  // A tool's page opens every file onto its tool, dropped or picked.
  const pageTarget = page.kind === "tool" ? page.target : null;
  const [doc, setDoc] = useState<OpenDocument | null>(null);
  // Bumped when a different file opens, so the workspace starts afresh; a
  // rewrite of the same file keeps the panel where it was.
  const [session, setSession] = useState(0);
  const [pageIndex, setPageIndex] = useState(0);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [locked, setLocked] = useState<Locked | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [dropping, setDropping] = useState(false);
  const [library, setLibrary] = useState<LibraryEntry[] | null>(null);
  const [filter, setFilter] = useState<LibraryFilter>("recent");
  const [palette, setPalette] = useState(false);
  const [initialTarget, setInitialTarget] = useState<Target | null>(null);
  const theme = useTheme();
  const fileInput = useRef<HTMLInputElement>(null);
  const saveHandle = useRef<FileSystemFileHandle | null>(null);
  // The open document as the latest render saw it, for handlers that outlive a render.
  const current = useRef<OpenDocument | null>(null);
  current.current = doc;
  // A tool chosen on the home screen before a file was picked for it.
  const afterPick = useRef<Target | null>(null);
  // Open documents whose scans were recognised here: their words are written
  // into the file when it is saved.
  const recognisedIn = useRef(new Set<number>());

  const notify = useCallback((text: string, tone: Notice["tone"] = "info") => setNotice({ text, tone }), []);
  const onError = useCallback((message: string) => notify(message, "error"), [notify]);

  const reloadLibrary = useCallback(async () => setLibrary(await listLibrary()), []);
  useEffect(() => {
    void reloadLibrary();
  }, [reloadLibrary]);

  // Starred, Scans or Signed chosen on another page arrive as `/?show=starred`.
  useEffect(() => {
    const asked = filterInAddress();
    if (asked) setFilter(asked);
  }, []);

  // A finished job's note goes by itself; a problem stays until it is read.
  useEffect(() => {
    if (!notice || notice.tone === "error") return;
    const timer = window.setTimeout(() => setNotice(null), 9000);
    return () => window.clearTimeout(timer);
  }, [notice]);

  useEffect(
    () =>
      engine.onCrash((error) => {
        setDoc(null);
        setBusy(null);
        notify(`OnePDF's engine stopped and was restarted; open the file again. (${error.message})`, "error");
      }),
    [engine, notify],
  );

  /** What the engine says about recognising this document now. */
  const recognitionState = useCallback(
    async (id: number): Promise<{ scannedPages: number | null; recognitionBlocked: string | null }> => {
      try {
        const plan = await engine.pdfOcrPlan(id);
        return { scannedPages: plan.pages.length, recognitionBlocked: null };
      } catch (error) {
        if (error instanceof EngineError) return { scannedPages: null, recognitionBlocked: error.message };
        throw error;
      }
    },
    [engine],
  );

  /** Re-read what the screen shows after anything that may change it. */
  const refresh = useCallback(
    async (id: number) => {
      // The page count is read again, not carried forward. Adding, deleting or
      // reordering a page changes it, and a pager that still shows the old
      // number offers a page that is not there and hides one that is.
      const [stats, recognition, pageCount] = await Promise.all([
        engine.documentStats(id),
        recognitionState(id),
        engine.pdfCanvasPageCount(id),
      ]);
      setDoc((open) =>
        open && open.id === id
          ? {
              ...open,
              pageCount,
              version: open.version + 1,
              dirty: stats.dirty || open.rewritten,
              canUndo: stats.canUndo,
              canRedo: stats.canRedo,
              // While recognition is blocked the page count it had stays shown.
              scannedPages: recognition.scannedPages ?? open.scannedPages,
              recognitionBlocked: recognition.recognitionBlocked,
            }
          : open,
      );
    },
    [engine, recognitionState],
  );

  /**
   * Keep a file in the library with a picture of its first page. Runs after
   * the file is on screen and never holds it up; a library that cannot be
   * written to changes nothing else.
   */
  const keep = useCallback(
    async (name: string, bytes: Uint8Array, id: number, facts: { pages: number; scanned: boolean; password: string | null }, reuse: string | null) => {
      let signed = false;
      try {
        signed = (await engine.pdfSignatureInfo(bytes, facts.password)).count > 0;
      } catch {
        // Unknown is not signed, for a filter.
      }
      const libraryId = await remember(name, bytes, { pages: facts.pages, scanned: facts.scanned, signed }, reuse);
      if (!libraryId) return;
      setDoc((open) => (open && open.id === id ? { ...open, libraryId } : open));
      // Renamed before it had a place in the library: listed as it is called now.
      const now = current.current;
      if (now?.id === id && now.name !== name) await updateEntry(libraryId, { name: now.name });
      try {
        const first = await engine.pdfCanvasPage(id, 0);
        const bitmap = await engine.renderPage(id, 0, THUMBNAIL_WIDTH / Math.max(1, first.width));
        const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
        canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
        bitmap.close();
        await updateEntry(libraryId, { thumbnail: await canvas.convertToBlob({ type: "image/webp", quality: 0.82 }) });
      } catch {
        // A card without a picture still opens the file.
      }
      await reloadLibrary();
    },
    [engine, reloadLibrary],
  );

  const openBytes = useCallback(
    async (name: string, bytes: Uint8Array, how: Opening = {}) => {
      const password = how.password ?? null;
      setBusy(`Opening ${name}…`);
      if (!how.replace) setNotice(null);
      try {
        // The engine gets a copy: the original is kept in case a password is needed.
        const id = await engine.openDocument(bytes, "pdf", password);
        // A document that is already closed is not a failure worth reporting:
        // without this, replacing the bytes twice in a row turned a document
        // that had just opened perfectly well into "could not be opened: it
        // may need a password".
        const previous = current.current;
        if (previous) await engine.closeDocument(previous.id).catch(() => {});
        const [pageCount, stats, recognition] = await Promise.all([
          engine.pdfCanvasPageCount(id),
          engine.documentStats(id),
          recognitionState(id),
        ]);
        // A rewrite is the same file, still to be saved over the original:
        // it keeps its save location and library entry, and it is unsaved
        // work until it is written. A file made here from pictures or text
        // exists nowhere yet.
        const rewritten = how.replace === true || how.made === true;
        const libraryId = how.replace ? (previous?.libraryId ?? null) : (how.libraryId ?? null);
        if (!how.replace) {
          saveHandle.current = null;
          setPageIndex(0);
          setSession((count) => count + 1);
        } else {
          setPageIndex((index) => Math.min(index, pageCount - 1));
        }
        setLocked(null);
        setDoc({
          id,
          name,
          pageCount,
          version: (previous?.version ?? 0) + 1,
          dirty: stats.dirty || rewritten,
          rewritten,
          canUndo: stats.canUndo,
          canRedo: stats.canRedo,
          scannedPages: recognition.scannedPages ?? 0,
          recognitionBlocked: recognition.recognitionBlocked,
          password,
          libraryId,
        });
        if (how.target) setInitialTarget(how.target);
        if (!how.replace) {
          void keep(name, bytes, id, { pages: pageCount, scanned: (recognition.scannedPages ?? 0) > 0, password }, libraryId);
        }
        return true;
      } catch (error) {
        if (how.replace) {
          // A rewrite the engine cannot reopen leaves the open file as it was.
          onError(`The result could not be opened: ${messageOf(error)}`);
          return false;
        }
        // Any refusal may be a protected file; the engine's words say which.
        setLocked({ name, bytes, message: messageOf(error), libraryId: how.libraryId ?? null, target: how.target ?? null });
        return false;
      } finally {
        setBusy(null);
      }
    },
    [engine, keep, onError, recognitionState],
  );

  /**
   * Open what was picked or dropped: a PDF as it is, pictures as a PDF of one
   * page each, a text or Markdown file set as a PDF. The engine makes the PDF
   * in each case.
   */
  const openFiles = useCallback(
    async (files: File[], target: Target | null = null) => {
      const pdf = files.find(isPdf);
      try {
        if (pdf) {
          // Several PDFs at once are there to be merged: the first opens, and
          // the rest wait in Merge's list in the order they came.
          const others = files.filter((file) => file !== pdf && isPdf(file));
          const opening: Target | null =
            others.length > 0 ? { kind: "panel", name: "merge", preset: { kind: "merge", files: others } } : target;
          await openBytes(pdf.name, new Uint8Array(await pdf.arrayBuffer()), { target: opening });
          return;
        }
        const pictures = files.filter(isPicture);
        if (pictures.length > 0) {
          setBusy(`Making a PDF of ${pictures.length === 1 ? pictures[0]!.name : `${pictures.length} pictures`}…`);
          const images = await Promise.all(pictures.map(async (file) => new Uint8Array(await file.arrayBuffer())));
          // Each picture keeps its own shape and way round; the largest is
          // sized so its long side is an A4 page's.
          const longest = Math.max(0, ...(await longSides(pictures)));
          const made = await engine.imagesToPdfDocument(images, {
            dpi: longest > 0 ? Math.max(72, longest / A4_LONG_SIDE) : 150,
            margin: 0,
            pageWidth: null,
            pageHeight: null,
          });
          await openBytes(`${pictures[0]!.name.replace(/\.[^.]+$/, "")}.pdf`, made.bytes, { target, made: true });
          return;
        }
        const text = files.find(isText);
        if (text) {
          setBusy(`Making a PDF of ${text.name}…`);
          const markdown = /\.(md|markdown)$/i.test(text.name) || text.type === "text/markdown";
          const made = await engine.convertDocumentToPdf(new Uint8Array(await text.arrayBuffer()), markdown ? "markdown" : "plainText", null);
          await openBytes(`${text.name.replace(/\.[^.]+$/, "")}.pdf`, made.bytes, { target, made: true });
          return;
        }
        // Word, Excel and PowerPoint, known by what the file says it is. A file
        // named like one but not readable as one is still handed over, so the
        // engine can say why: an Office 97 .doc, say.
        for (const file of files) {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const named = /\.(docx?|xlsx|xlsm|xlsb|xls|ods|pptx?)$/i.test(file.name);
          if (!named && (await engine.officeDocumentFormat(bytes)) === null) continue;
          setBusy(`Making a PDF of ${file.name}…`);
          const made = await engine.officeToPdfDocument(bytes);
          const opened = await openBytes(`${file.name.replace(/\.[^.]+$/, "")}.pdf`, made.bytes, { target, made: true });
          if (opened && made.notes.length > 0) notify(`Made a PDF of ${file.name}. ${made.notes.join(" ")}`);
          return;
        }
        onError(
          `${files.length === 1 ? files[0]!.name : "Those files"} cannot be opened here. OnePDF opens PDFs, Word, Excel and PowerPoint files, PNG and JPEG pictures, and text files.`,
        );
      } catch (error) {
        setBusy(null);
        onError(error instanceof EngineError ? error.message : `Not opened: ${messageOf(error)}`);
      }
    },
    [engine, notify, onError, openBytes],
  );

  /** Run `proceed` now, or, with unsaved work open, once the person says so. */
  const unlessUnsaved = useCallback((verb: string, proceed: () => void) => {
    const open = current.current;
    if (!open?.dirty) {
      proceed();
      return;
    }
    setConfirm({
      title: `${verb} without saving?`,
      body: `Your changes to ${open.name} have not been saved. ${verb === "Close" ? "Closing" : "Opening another file closes"} it and they are lost.`,
      proceed: "Discard changes",
      run: proceed,
    });
  }, []);

  /** Ask for a file: of the kinds `input` takes, when a tool's page asks. */
  const chooseFile = useCallback((target: Target | null = null, input: Input | null = null) => {
    afterPick.current = target;
    const element = fileInput.current;
    if (!element) return;
    element.accept = input ? accepts[input].accept : ANY_FILE;
    element.multiple = input ? accepts[input].multiple : true;
    element.click();
  }, []);

  const onPick = (event: ChangeEvent<HTMLInputElement>) => {
    const files = [...(event.target.files ?? [])];
    event.target.value = "";
    const target = afterPick.current;
    afterPick.current = null;
    if (files.length > 0) unlessUnsaved("Open another file", () => void openFiles(files, target));
  };

  useEffect(() => {
    const input = fileInput.current;
    if (!input) return;
    // Choosing nothing forgets the tool it was chosen for.
    const cancel = () => {
      afterPick.current = null;
    };
    input.addEventListener("cancel", cancel);
    return () => input.removeEventListener("cancel", cancel);
  }, []);

  const openEntry = useCallback(
    (entry: LibraryEntry, target: Target | null = null) =>
      unlessUnsaved("Open another file", () => {
        void (async () => {
          const bytes = await libraryBytes(entry.id);
          if (!bytes) {
            await forget(entry.id);
            await reloadLibrary();
            onError(`The copy of ${entry.name} kept in this browser is gone. Open it again from your computer.`);
            return;
          }
          await openBytes(entry.name, bytes, { libraryId: entry.id, target });
        })();
      }),
    [onError, openBytes, reloadLibrary, unlessUnsaved],
  );

  // A file dropped anywhere on the window is opened: there is no target to
  // aim for. The screen says so while one is being carried over it.
  const dropped = useRef<(files: File[]) => void>(() => {});
  dropped.current = (files) => unlessUnsaved("Open another file", () => void openFiles(files, current.current ? null : pageTarget));
  useEffect(() => {
    let depth = 0;
    const carriesFiles = (event: DragEvent) => event.dataTransfer?.types.includes("Files") ?? false;
    const enter = (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      event.preventDefault();
      depth += 1;
      setDropping(true);
    };
    const over = (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      event.preventDefault();
      if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
    };
    const leave = (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) setDropping(false);
    };
    const drop = (event: DragEvent) => {
      if (!carriesFiles(event)) return;
      event.preventDefault();
      depth = 0;
      setDropping(false);
      const files = [...(event.dataTransfer?.files ?? [])];
      if (files.length > 0) dropped.current(files);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, []);

  // The window says which file is open, and that it has unsaved work; with
  // none open it goes back to the page's own title.
  const openName = doc?.name ?? null;
  const openDirty = doc?.dirty ?? false;
  useEffect(() => {
    document.title = openName === null ? pageTitle : `${openDirty ? "• " : ""}${openName} – OnePDF`;
  }, [openName, openDirty]);

  // Leaving the page with unsaved work asks first, as any editor does.
  const dirty = doc?.dirty ?? false;
  useEffect(() => {
    if (!dirty) return;
    const hold = (event: BeforeUnloadEvent) => {
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", hold);
    return () => window.removeEventListener("beforeunload", hold);
  }, [dirty]);

  // The command bar on the home screen; the workspace has its own.
  useEffect(() => {
    if (doc) return;
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setPalette(true);
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "o" && !isTyping(event.target)) {
        event.preventDefault();
        chooseFile();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [chooseFile, doc]);

  const onPassword = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!locked) return;
    const password = new FormData(event.currentTarget).get("password");
    if (typeof password === "string" && password.length > 0) {
      void openBytes(locked.name, locked.bytes, { password, libraryId: locked.libraryId, target: locked.target });
    }
  };

  const onEdited = useCallback(() => {
    const open = current.current;
    if (open) void refresh(open.id).catch((error: unknown) => onError(messageOf(error)));
  }, [refresh, onError]);

  // Deleting the last page leaves the viewer pointing past the end of the
  // document. Nothing else moves it back, so it is clamped here rather than at
  // each of the places that can shorten the document.
  useEffect(() => {
    if (doc && pageIndex > doc.pageCount - 1) setPageIndex(Math.max(0, doc.pageCount - 1));
  }, [doc, pageIndex]);

  /// The open document as bytes, for the calls that take a file rather than a
  /// session id: optimising, signing, security, page extraction.
  const currentBytes = useCallback(async (): Promise<Uint8Array> => {
    const open = current.current;
    if (!open) return new Uint8Array();
    const { bytes } = await engine.encodeDocument(open.id);
    return bytes;
  }, [engine]);

  /**
   * Adopt a document a bytes-to-bytes operation produced.
   *
   * Those operations rewrite the whole file rather than appending to it, so
   * they hand back new bytes instead of editing the open session. Closing the
   * old session and opening the new bytes keeps the engine, not this
   * component: the authority on what the document now is.
   */
  const replaceBytes = useCallback(
    async (bytes: Uint8Array, reason: string, password?: string | null) => {
      const open = current.current;
      if (!open) return;
      const opened = await openBytes(open.name, bytes, { replace: true, password: password === undefined ? open.password : password });
      if (opened) notify(`${reason.replace(/[.\s]+$/, "")}. Save to keep it.`, "done");
    },
    [notify, openBytes],
  );

  const history = useCallback(
    async (direction: "undo" | "redo") => {
      const open = current.current;
      if (!open) return;
      if (direction === "undo" ? !open.canUndo : !open.canRedo) return;
      try {
        if (direction === "undo") await engine.undoPdfCanvas(open.id);
        else await engine.redoPdfCanvas(open.id);
        await refresh(open.id);
      } catch (error) {
        onError(messageOf(error));
      }
    },
    [engine, onError, refresh],
  );

  /** Write the file. Resolves to whether it was written. */
  /**
   * Recognised words become part of the file when it is saved: an invisible
   * text layer over each scan (`persistPdfOcrLayer`), so the saved file can be
   * searched and copied from in any reader. Written at the save rather than at
   * recognition, so the layer holds the words as they stand then: a word
   * retyped in between is real text already, and is not written twice.
   */
  const writeRecognisedText = useCallback(
    async (id: number) => {
      const count = await engine.pdfCanvasPageCount(id);
      const waiting: number[] = [];
      for (let index = 0; index < count; index++) {
        const page = await engine.pdfCanvasPage(id, index);
        const recognised = page.needsOcr && page.ocrComplete && page.mode === "original";
        if (recognised && !page.elements.some((element) => element.decorationKind === "ocrLayer")) waiting.push(index);
      }
      if (waiting.length > 0) await engine.persistPdfOcrLayer(id, waiting);
    },
    [engine],
  );

  const save = useCallback(async (): Promise<boolean> => {
    const open = current.current;
    if (!open) return false;
    setBusy("Saving…");
    try {
      if (recognisedIn.current.has(open.id)) await writeRecognisedText(open.id);
      const { bytes, revision } = await engine.encodeDocument(open.id);
      const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type: "application/pdf" });
      const picker = (window as Window & { showSaveFilePicker?: (options: object) => Promise<FileSystemFileHandle> })
        .showSaveFilePicker;
      if (picker) {
        saveHandle.current ??= await picker({
          suggestedName: open.name,
          types: [{ description: "PDF document", accept: { "application/pdf": [".pdf"] } }],
        });
        const writable = await saveHandle.current.createWritable();
        await writable.write(blob);
        await writable.close();
      } else {
        // Without the file system API the browser's download is the save; it
        // cannot report back whether the file was kept.
        const url = URL.createObjectURL(blob);
        const link = Object.assign(window.document.createElement("a"), { href: url, download: open.name });
        link.click();
        setTimeout(() => URL.revokeObjectURL(url), 60_000);
      }
      await engine.markSaved(open.id, revision);
      setDoc((now) => (now && now.id === open.id ? { ...now, rewritten: false } : now));
      await refresh(open.id);
      notify(`Saved ${open.name}.`, "done");
      // The library's copy becomes what was saved, so reopening it from the
      // home screen shows the edits.
      const pages = await engine.pdfCanvasPageCount(open.id);
      const signed = await engine
        .pdfSignatureInfo(bytes, open.password)
        .then((info) => info.count > 0)
        .catch(() => false);
      void remember(open.name, bytes, { pages, scanned: open.scannedPages > 0, signed }, open.libraryId).then(() => reloadLibrary());
      return true;
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) onError(`Not saved: ${messageOf(error)}`);
      return false;
    } finally {
      setBusy(null);
    }
  }, [engine, notify, onError, refresh, reloadLibrary, writeRecognisedText]);

  /**
   * A new name for the open file: what it is saved and downloaded as, and
   * what the library lists it as. The next save asks where again, so the file
   * is written under the new name rather than over the one it had.
   */
  const rename = useCallback(
    (name: string) => {
      const open = current.current;
      if (!open || name === open.name) return;
      // Ctrl+S in the name field renames and saves before the next render.
      current.current = { ...open, name };
      setDoc((now) => (now && now.id === open.id ? { ...now, name } : now));
      saveHandle.current = null;
      if (open.libraryId) void updateEntry(open.libraryId, { name }).then(reloadLibrary);
    },
    [reloadLibrary],
  );

  const close = useCallback(
    () =>
      unlessUnsaved("Close", () => {
        const open = current.current;
        if (open) void engine.closeDocument(open.id).catch(() => {});
        setDoc(null);
        setLocked(null);
        // What was said about that file is not about anything on screen now.
        setNotice(null);
        saveHandle.current = null;
        void reloadLibrary();
      }),
    [engine, reloadLibrary, unlessUnsaved],
  );

  const recognize = useCallback(async () => {
    const open = current.current;
    if (!open) return;
    const recognizer = getRecognizer();
    try {
      setBusy("Loading text recognition…");
      const manifest = await loadModelsManifest();
      const available = await recognizer.available(modelsManifestUrl());
      const recognizers = chooseRecognizers(available, manifest.defaults.recognition, scriptsOf(navigator.languages));
      const detection = manifest.models.find((model) => model.id === manifest.defaults.detection);
      if (detection?.kind !== "detection") throw new Error("this site serves no text detection model");
      const ready = await recognizer.prepare({ manifestUrl: modelsManifestUrl(), recognizers, backend: ocrBackend() }, (progress) => {
        if (progress.stage === "loading") {
          setBusy(`Loading ${progress.model}… ${Math.round((100 * progress.loaded) / progress.total)}%`);
        }
      });
      const describe = (progress: ScanProgress) => {
        const where = `page ${progress.page} of ${progress.of}`;
        switch (progress.stage) {
          case "drawing":
            return `Recognising ${where}: drawing…`;
          case "detecting":
            return `Recognising ${where}: finding text…`;
          case "reading":
            return `Recognising ${where}: reading ${progress.done} of ${progress.total}…`;
          case "loading":
            return `Loading ${progress.model}…`;
        }
      };
      recognisedIn.current.add(open.id);
      const outcome = await recognizeScannedPages(engine, recognizer, open.id, {
        dpi: RECOGNITION_DPI,
        longestSide: detection.detection.maxSideLimit,
        onProgress: (progress) => setBusy(describe(progress)),
      });
      await refresh(open.id);
      const where = ready.backend === "webgpu" ? "on the GPU" : "on the CPU";
      notify(
        outcome
          ? `Recognised ${outcome.wordsAdded} words (${where}).`
          : "No page needs recognition.",
        "done",
      );
    } catch (error) {
      onError(error instanceof EngineError ? error.message : `Recognition failed: ${messageOf(error)}`);
    } finally {
      setBusy(null);
    }
  }, [engine, notify, onError, refresh]);

  const homeItems = useMemo((): PaletteItem[] => {
    const files = (library ?? []).map((entry) => ({
      id: `file:${entry.id}`,
      title: entry.name,
      detail: `${entry.pages} page${entry.pages === 1 ? "" : "s"} · ${sizeOf(entry.size)} · ${whenOpened(entry.openedAt)}`,
      group: "Files",
      keywords: [],
      run: () => openEntry(entry),
    }));
    // A tool chosen with no file open asks for the file, then opens on it.
    const tools = catalog.map((entry) => ({
      id: entry.id,
      title: entry.label,
      detail: `${entry.description}. Choose a file`,
      group: "Tools",
      keywords: entry.keywords,
      run: () => chooseFile(entry.target),
    }));
    const open = { id: "open", title: "Open a file…", detail: "A PDF, a picture or a text file", group: "Actions", keywords: ["browse", "upload"], run: () => chooseFile() };
    const themeItem = {
      id: "theme",
      title: theme === "dark" ? "Light mode" : "Dark mode",
      detail: "",
      group: "Actions",
      keywords: ["night", "theme", "invert", "dark reader"],
      run: () => setTheme(theme === "dark" ? "light" : "dark"),
    };
    return [...files, ...tools, open, themeItem];
  }, [chooseFile, library, openEntry, theme]);

  const status = busy !== null ? { text: busy, tone: "busy" as const } : notice;

  return (
    <div className="app">
      <input
        ref={fileInput}
        type="file"
        accept={ANY_FILE}
        multiple
        hidden
        onChange={onPick}
      />

      {doc ? (
        <Suspense
          fallback={
            <div className="workspace-loading" role="status">
              <span className="spinner" aria-hidden="true" />
              Opening the editor…
            </div>
          }
        >
        <Workspace
          key={session}
          engine={engine}
          doc={doc}
          pageIndex={pageIndex}
          onPage={setPageIndex}
          busy={busy}
          initialTarget={initialTarget}
          onInitialTargetUsed={() => setInitialTarget(null)}
          onClose={close}
          onSave={() => void save()}
          onRename={rename}
          onHistory={(direction) => void history(direction)}
          onRecognize={recognize}
          onEdited={onEdited}
          onReplaceBytes={replaceBytes}
          bytes={currentBytes}
          onError={onError}
          onOpenFile={() => chooseFile()}
          library={library ?? []}
          onOpenEntry={(entry) => openEntry(entry)}
        />
        </Suspense>
      ) : page.kind === "tool" ? (
        <Landing
          page={page}
          onChoose={() => chooseFile(page.target, page.input)}
          entries={library}
          onOpen={() => chooseFile()}
          busy={busy !== null}
        />
      ) : page.kind === "article" ? (
        <Article page={page} entries={library} onOpen={() => chooseFile()} busy={busy !== null} />
      ) : page.kind === "notFound" ? (
        <NotFound entries={library} onOpen={() => chooseFile()} busy={busy !== null} />
      ) : (
        <Home
          entries={library}
          filter={filter}
          onFilter={setFilter}
          onOpen={() => chooseFile()}
          onOpenEntry={(entry) => openEntry(entry)}
          onStar={(entry) => void updateEntry(entry.id, { starred: !entry.starred }).then(reloadLibrary)}
          onForget={(entry) => void forget(entry.id).then(reloadLibrary)}
          onPalette={() => setPalette(true)}
          busy={busy !== null}
        />
      )}

      {palette && !doc && (
        <CommandPalette
          items={homeItems}
          initial={[...homeItems.filter((item) => item.group === "Files").slice(0, 5), ...homeItems.filter((item) => item.group !== "Files").slice(0, 8)]}
          placeholder="Search files or type a tool…"
          onClose={() => setPalette(false)}
        />
      )}

      {dropping && (
        <div className="drop-overlay" aria-hidden="true">
          <div className="drop-card">
            <Icon name="upload" size={32} />
            <strong>Drop to open</strong>
            <span>A PDF, pictures or a text file</span>
          </div>
        </div>
      )}

      {locked && (
        <Dialog
          title="This file needs its password"
          onDismiss={() => setLocked(null)}
          actions={
            <>
              <button type="button" className="btn btn-secondary" onClick={() => setLocked(null)}>
                Cancel
              </button>
              <button type="submit" form="password-form" className="btn btn-primary">
                Open
              </button>
            </>
          }
        >
          <form id="password-form" className="stack" onSubmit={onPassword}>
            <p className="dialog-note">
              <strong>{locked.name}</strong> did not open: {locked.message}
            </p>
            <label className="field-block">
              <span className="control-label">If it has a password, enter it</span>
              <input className="field" name="password" type="password" autoComplete="off" />
            </label>
          </form>
        </Dialog>
      )}

      {confirm && (
        <Dialog
          title={confirm.title}
          onDismiss={() => setConfirm(null)}
          actions={
            <>
              <button type="button" className="btn btn-secondary" onClick={() => setConfirm(null)}>
                Keep editing
              </button>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() => {
                  const run = confirm.run;
                  setConfirm(null);
                  run();
                }}
              >
                {confirm.proceed}
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => {
                  const run = confirm.run;
                  setConfirm(null);
                  void save().then((written) => written && run());
                }}
              >
                Save first
              </button>
            </>
          }
        >
          <p className="dialog-note">{confirm.body}</p>
        </Dialog>
      )}

      {status && (
        <div className={`status status-${status.tone}`} role="status" aria-live="polite">
          {status.tone === "busy" && <span className="spinner" aria-hidden="true" />}
          <span className="status-text">{status.text}</span>
          {status.tone !== "busy" && (
            <button type="button" className="icon-button" aria-label="Dismiss" onClick={() => setNotice(null)}>
              <Icon name="close" size={14} />
            </button>
          )}
        </div>
      )}
    </div>
  );
}
