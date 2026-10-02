import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Engine } from "../engine/client";
import { EngineError } from "../engine/errors";
import type { TitanPdfCanvasBounds, TitanPdfRedactionRegion } from "../engine/generated/api";
import { catalog, pageFor, type Preset, type SidePage, type Target } from "./catalog";
import { CommandPalette, type PaletteItem } from "./CommandPalette";
import { Dialog } from "./Dialog";
import { Icon } from "./icons";
import { isTyping, modifierKey } from "./keys";
import { sizeOf, whenOpened, type LibraryEntry } from "./library";
import { PageView, type Placer } from "./PageView";
import { download } from "./panelKit";
import { emptyContent, isWorded, wordedFields, type PlacementContent } from "./placement";
import { BackLink, FamilyPage, PanelPage, ToolsHome } from "./SidePanel";
import { setTheme, ThemeToggle, useTheme } from "./theme";
import { specOf, type Tool } from "./tools";

export interface OpenDocument {
  id: number;
  name: string;
  pageCount: number;
  /**
   * Bumped whenever what the page shows may have changed: an edit, an undo,
   * or recognition, which adds words without being an edit.
   */
  version: number;
  dirty: boolean;
  /**
   * The open bytes are not what is on disk: the file was rewritten here
   * (compressed, merged, signed…) or made here from pictures or text. The
   * engine counts none of that as an edit, so it is kept apart and makes the
   * document unsaved until it is written.
   */
  rewritten: boolean;
  canUndo: boolean;
  canRedo: boolean;
  /** Pages the engine says are pictures of text, not yet recognised. */
  scannedPages: number;
  /**
   * Why recognition cannot run now, in the engine's words: it reads only
   * the document exactly as opened, so an edit stops it until a save and
   * reopen.
   */
  recognitionBlocked: string | null;
  /** What it was opened with, for the calls that re-read the file. */
  password: string | null;
  /** Its entry in the file library, when it has one. */
  libraryId: string | null;
}

interface Props {
  engine: Engine;
  doc: OpenDocument;
  pageIndex: number;
  onPage: (index: number) => void;
  busy: string | null;
  /** A tool chosen before the file was open: from the home screen's command bar. */
  initialTarget: Target | null;
  onInitialTargetUsed: () => void;
  onClose: () => void;
  onSave: () => void;
  onRename: (name: string) => void;
  onHistory: (direction: "undo" | "redo") => void;
  onRecognize: () => Promise<void>;
  onEdited: () => void;
  /** `password` is what the new bytes open with, when it is not the old one. */
  onReplaceBytes: (bytes: Uint8Array, reason: string, password?: string | null) => Promise<void>;
  bytes: () => Promise<Uint8Array>;
  onError: (message: string) => void;
  onOpenFile: () => void;
  library: LibraryEntry[];
  onOpenEntry: (entry: LibraryEntry) => void;
}

/** What the command bar offers before anything is typed. */
const SUGGESTED = ["tool:select", "tool:highlight", "tool:ink", "panel:compress", "panel:merge", "panel:sign", "panel:find"];

/**
 * The file's name across the top. A click makes it a field to rename the file
 * in, with the name before ".pdf" selected; Enter or clicking away keeps what
 * was typed, Escape the name it had.
 */
function DocName({ name, onRename }: { name: string; onRename: (name: string) => void }) {
  const [editing, setEditing] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const cancelled = useRef(false);

  useEffect(() => {
    const input = field.current;
    if (!editing || !input) return;
    cancelled.current = false;
    input.focus();
    input.setSelectionRange(0, input.value.replace(/\.pdf$/i, "").length);
  }, [editing]);

  if (!editing) {
    return (
      <button type="button" className="doc-name" title="Rename" onClick={() => setEditing(true)}>
        {name}
      </button>
    );
  }

  const finish = () => {
    setEditing(false);
    const typed = field.current?.value.trim() ?? "";
    if (cancelled.current || typed === "") return;
    onRename(/\.pdf$/i.test(typed) ? typed : `${typed}.pdf`);
  };

  return (
    <input
      ref={field}
      className="doc-name doc-name-field"
      aria-label="File name"
      defaultValue={name}
      spellCheck={false}
      autoComplete="off"
      onBlur={finish}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          event.currentTarget.blur();
        } else if (event.key === "Escape") {
          event.preventDefault();
          cancelled.current = true;
          event.currentTarget.blur();
        }
      }}
    />
  );
}

/**
 * An open file: the page in the middle, the tools on the left, and a bar
 * across the top with the file's name, its pages, the command bar and Save.
 */
export function Workspace({
  engine,
  doc,
  pageIndex,
  onPage,
  busy,
  initialTarget,
  onInitialTargetUsed,
  onClose,
  onSave,
  onRename,
  onHistory,
  onRecognize,
  onEdited,
  onReplaceBytes,
  bytes,
  onError,
  onOpenFile,
  library,
  onOpenEntry,
}: Props) {
  // Which tool a drag on the page arms, and which page the panel shows.
  // `null` is reading: nothing on the page answers the pointer. A file opens
  // that way, and a whole-file page (Password, Compress…) keeps it that way:
  // the page is only editable once Edit text, or another tool, is chosen.
  const [tool, setTool] = useState<Tool | null>(null);
  const [page, setPage] = useState<SidePage>({ kind: "tools" });
  // Where the panel goes back to when a paragraph is closed.
  const beforeText = useRef<SidePage>({ kind: "tools" });
  const [textSlot, setTextSlot] = useState<HTMLElement | null>(null);
  /**
   * What each tool was last set to draw in.
   *
   * Per tool rather than one colour for all of them: a highlighter and the pen
   * beside it are different objects, and a highlighter that came back red
   * because the last thing drawn was a red arrow is the puzzle, not the other
   * way round. A tool nobody has chosen a colour for uses its own, or, having
   * none, the last colour chosen anywhere.
   */
  const [toolColors, setToolColors] = useState<Partial<Record<Tool, string>>>({});
  const [lastColor, setLastColor] = useState("#f44336");
  const [strokeWidth, setStrokeWidth] = useState(2);
  const [shelfOpen, setShelfOpen] = useState(false);
  const markColor = (tool && toolColors[tool]) ?? ((tool && specOf(tool).color) || lastColor);
  const [content, setContent] = useState<PlacementContent>(emptyContent);
  const [waiting, setWaiting] = useState<Tool | null>(null);
  const placer = useRef<Placer>(null);
  /**
   * Regions marked for redaction and not yet applied.
   *
   * Held here rather than in the document: nothing is removed until they are
   * applied, so a mark can be taken back.
   */
  const [redactions, setRedactions] = useState<TitanPdfRedactionRegion[]>([]);
  const [applying, setApplying] = useState(false);
  // A redaction of a signed file, waiting for a yes: whether it also rewrites
  // the file's history.
  const [signedRedaction, setSignedRedaction] = useState<{ rewrite: boolean } | null>(null);
  const [found, setFound] = useState<{ pageIndex: number; bounds: TitanPdfCanvasBounds } | null>(null);
  const [palette, setPalette] = useState(false);
  const theme = useTheme();
  // On a narrow window the panel is a sheet that can be put away.
  const [panelShown, setPanelShown] = useState(true);
  const side = useRef<HTMLElement>(null);
  // A page of the panel opens at its top, not wherever the last one was scrolled to.
  const pageKey = page.kind === "family" ? `family:${page.group}` : page.kind === "panel" ? `panel:${page.name}` : page.kind;
  useEffect(() => {
    side.current?.scrollTo({ top: 0 });
  }, [pageKey]);

  // What the panel page was opened set up to do, from a tool's page on the site.
  const [preset, setPreset] = useState<Preset | null>(null);

  const openTarget = useCallback((target: Target) => {
    setPage(pageFor(target));
    setPreset(target.kind === "panel" ? (target.preset ?? null) : null);
    // A whole-file page puts the pen down: the page goes back to reaching
    // the text already on it.
    setTool(target.kind === "tool" ? target.tool : null);
    setPanelShown(true);
  }, []);

  const toTools = useCallback(() => {
    setPage({ kind: "tools" });
    setPreset(null);
    setTool(null);
    setFound(null);
  }, []);

  useEffect(() => {
    if (!initialTarget) return;
    openTarget(initialTarget);
    onInitialTargetUsed();
  }, [initialTarget, onInitialTargetUsed, openTarget]);

  // A new document id is a rewritten file (compress, merge, sign…): marks and
  // results about the old one's pages no longer point anywhere.
  useEffect(() => {
    setRedactions([]);
    setFound(null);
  }, [doc.id]);

  const onEditingChange = useCallback((editing: boolean) => {
    setPage((current) => {
      if (editing) {
        if (current.kind !== "text") beforeText.current = current;
        return { kind: "text" };
      }
      return current.kind === "text" ? beforeText.current : current;
    });
    if (editing) setPanelShown(true);
  }, []);

  const onPlaced = useCallback((placed: Tool) => {
    if (isWorded(placed) && !wordedFields[placed].keep) setContent((current) => ({ ...current, [placed]: "" }));
  }, []);

  const chooseColor = (color: string) => {
    if (tool) setToolColors((current) => ({ ...current, [tool]: color }));
    setLastColor(color);
  };

  const applyRedactions = async (rewrite: boolean, signed = false) => {
    if (redactions.length === 0) return;
    setApplying(true);
    try {
      const source = await bytes();
      const result = await engine.redactPdfDocument(source, doc.password, redactions, {
        replacementColor: { red: 0, green: 0, blue: 0 },
        allowSignedDocumentChange: signed,
      });
      let output = result.bytes;
      // A redaction is appended, so the removed content survives in the
      // file's earlier revision until the file is rewritten without it.
      // Any signature left is one the person agreed to break, or a form's
      // usage rights, which the redaction has already ended.
      if (rewrite) {
        const rewritten = await engine.optimizePdfDocument(output, doc.password, {
          maxImageDimension: null,
          jpegQuality: 90,
          subsetFonts: true,
          deduplicateObjects: true,
          dropOrphans: true,
          allowSignatureInvalidation: true,
        });
        output = rewritten.bytes;
      }
      const { regionsApplied } = result.report;
      setRedactions([]);
      await onReplaceBytes(
        output,
        `Removed ${regionsApplied} region${regionsApplied === 1 ? "" : "s"}` + (rewrite ? "" : ". Still in the file's history"),
      );
    } catch (error) {
      if (!signed && error instanceof EngineError && error.message.includes("signature")) {
        setSignedRedaction({ rewrite });
        return;
      }
      onError(error instanceof EngineError ? error.message : `Not redacted: ${error instanceof Error ? error.message : String(error)}`);
    } finally {
      setApplying(false);
    }
  };

  const downloadCopy = useCallback(async () => {
    try {
      download({ name: doc.name, data: await bytes(), type: "application/pdf" });
    } catch (error) {
      onError(error instanceof Error ? error.message : String(error));
    }
  }, [bytes, doc.name, onError]);

  // Shortcuts. Anything typed into a field, a menu or the paragraph belongs
  // to it: Ctrl+Z there undoes typing, not the document.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // A question on screen, unsaved work, a password, has the keyboard.
      if (document.querySelector("[aria-modal='true'][role='alertdialog']")) return;
      const mod = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      if (mod && key === "k") {
        event.preventDefault();
        setPalette(true);
        return;
      }
      if (mod && key === "s") {
        event.preventDefault();
        // As the Save button is disabled: while a job is still putting its
        // result in place (a merge reopening as one file), a save would write
        // the file as it was before the job.
        if (busy !== null) return;
        // Leaving the paragraph keeps what was typed in it, and the engine
        // takes calls in order, so the save includes it.
        if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
        onSave();
        return;
      }
      if (palette || isTyping(event.target)) return;
      if (mod && (key === "z" || key === "y")) {
        event.preventDefault();
        onHistory(key === "y" || event.shiftKey ? "redo" : "undo");
      } else if (event.key === "Escape") {
        if (waiting) placer.current?.cancel();
        else if (page.kind === "family" || page.kind === "panel") toTools();
      } else if (event.key === "PageDown" || (event.key === "ArrowRight" && event.altKey)) {
        event.preventDefault();
        onPage(Math.min(doc.pageCount - 1, pageIndex + 1));
      } else if (event.key === "PageUp" || (event.key === "ArrowLeft" && event.altKey)) {
        event.preventDefault();
        onPage(Math.max(0, pageIndex - 1));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, doc.pageCount, onHistory, onPage, onSave, page.kind, pageIndex, palette, toTools, waiting]);

  const paletteItems = useMemo((): PaletteItem[] => {
    const tools = catalog.map((entry) => ({
      id: entry.id,
      title: entry.label,
      detail: entry.description,
      group: "Tools",
      keywords: entry.keywords,
      run: () => openTarget(entry.target),
    }));
    const actions: PaletteItem[] = [
      { id: "save", title: "Save", detail: `${modifierKey}+S`, group: "Actions", keywords: ["write", "keep"], run: onSave },
      { id: "download", title: "Download a copy", detail: "As it is now, edits included", group: "Actions", keywords: ["export", "copy"], run: () => void downloadCopy() },
      { id: "undo", title: "Undo", detail: `${modifierKey}+Z`, group: "Actions", keywords: [], run: () => onHistory("undo") },
      { id: "redo", title: "Redo", detail: `${modifierKey}+Shift+Z`, group: "Actions", keywords: [], run: () => onHistory("redo") },
      {
        id: "theme",
        title: theme === "dark" ? "Light mode" : "Dark mode",
        detail: "",
        group: "Actions",
        keywords: ["night", "theme", "invert", "dark reader"],
        run: () => setTheme(theme === "dark" ? "light" : "dark"),
      },
      { id: "open", title: "Open another file…", detail: "From this computer", group: "Actions", keywords: ["file", "browse"], run: onOpenFile },
      { id: "close", title: "Close this file", detail: "Back to the file list", group: "Actions", keywords: ["home", "exit"], run: onClose },
    ];
    const files = library
      .filter((entry) => entry.id !== doc.libraryId)
      .map((entry) => ({
        id: `file:${entry.id}`,
        title: entry.name,
        detail: `${entry.pages} page${entry.pages === 1 ? "" : "s"} · ${sizeOf(entry.size)} · ${whenOpened(entry.openedAt)}`,
        group: "Files",
        keywords: [],
        run: () => onOpenEntry(entry),
      }));
    return [...tools, ...actions, ...files];
  }, [doc.libraryId, downloadCopy, library, onClose, onHistory, onOpenEntry, onOpenFile, onSave, openTarget, theme]);

  // Before anything is typed: the tools most reached for, then the actions.
  const suggested = useMemo(
    () =>
      paletteItems.filter(
        (item) => SUGGESTED.includes(item.id) || item.group === "Actions",
      ),
    [paletteItems],
  );

  const goToPage = useCallback(
    (query: string): PaletteItem[] => {
      const wanted = /^(?:p(?:age)?\s*)?(\d+)$/i.exec(query);
      const number = wanted ? Number(wanted[1]) : NaN;
      if (!(number >= 1 && number <= doc.pageCount)) return [];
      return [{ id: `page:${number}`, title: `Go to page ${number}`, detail: `of ${doc.pageCount}`, group: "Pages", keywords: [], run: () => onPage(number - 1) }];
    },
    [doc.pageCount, onPage],
  );

  const panelProps = {
    engine,
    documentId: doc.id,
    documentName: doc.name,
    version: doc.version,
    bytes,
    password: doc.password,
    pageCount: doc.pageCount,
    pageIndex,
    onGoToPage: onPage,
    onEdited,
    onReplaceBytes,
    onError,
    scannedPages: doc.scannedPages,
    recognitionBlocked: doc.recognitionBlocked,
    onRecognize,
    busy: busy !== null,
    onFound: setFound,
    onOpen: openTarget,
    preset,
  };

  return (
    <div className="workspace">
      <header className="topbar">
        <button type="button" className="btn btn-icon btn-secondary" aria-label="Close file" title="Close file" onClick={onClose}>
          <Icon name="back" />
        </button>
        <button
          type="button"
          className="btn btn-icon btn-secondary panel-toggle"
          aria-label={panelShown ? "Hide tools" : "Show tools"}
          aria-pressed={panelShown}
          onClick={() => setPanelShown((shown) => !shown)}
        >
          <Icon name="panel" />
        </button>
        <div className="doc-title">
          <DocName name={doc.name} onRename={onRename} />
          {doc.dirty && (
            <span className="dirty-dot" role="img" aria-label="Unsaved changes" title="Unsaved changes">
              •
            </span>
          )}
        </div>
        <nav className="pager" aria-label="Pages">
          <button type="button" className="btn btn-icon btn-ghost" aria-label="Previous page" onClick={() => onPage(Math.max(0, pageIndex - 1))} disabled={pageIndex === 0}>
            <Icon name="back" size={16} />
          </button>
          <span className="pager-label">
            Page {pageIndex + 1} of {doc.pageCount}
          </span>
          <button
            type="button"
            className="btn btn-icon btn-ghost"
            aria-label="Next page"
            onClick={() => onPage(Math.min(doc.pageCount - 1, pageIndex + 1))}
            disabled={pageIndex + 1 >= doc.pageCount}
          >
            <Icon name="forward" size={16} />
          </button>
        </nav>
        <div className="topbar-spacer" />
        <button type="button" className="command-box" onClick={() => setPalette(true)} aria-label="Do something with this file">
          <Icon name="search" size={16} />
          <span className="command-box-text">Do something with this file…</span>
          <kbd className="tag">{modifierKey} K</kbd>
        </button>
        <div className="history" role="group" aria-label="History">
          <button type="button" className="btn btn-icon btn-secondary" aria-label="Undo" title={`Undo (${modifierKey}+Z)`} onClick={() => onHistory("undo")} disabled={!doc.canUndo || busy !== null}>
            <Icon name="undo" />
          </button>
          <button type="button" className="btn btn-icon btn-secondary" aria-label="Redo" title={`Redo (${modifierKey}+Shift+Z)`} onClick={() => onHistory("redo")} disabled={!doc.canRedo || busy !== null}>
            <Icon name="redo" />
          </button>
        </div>
        <ThemeToggle />
        <button type="button" className="btn btn-primary" onClick={onSave} disabled={busy !== null}>
          Save
        </button>
      </header>

      <aside ref={side} className={panelShown ? "side" : "side side-hidden"} aria-label="Tools panel">
        {page.kind === "tools" && (
          <ToolsHome
            scannedPages={doc.scannedPages}
            recognitionBlocked={doc.recognitionBlocked}
            busy={busy !== null}
            onRecognize={onRecognize}
            onOpen={openTarget}
          />
        )}
        {page.kind === "family" && tool !== null && (
          <FamilyPage
            group={page.group}
            tool={tool}
            onTool={setTool}
            onBack={toTools}
            markColor={markColor}
            onColor={chooseColor}
            strokeWidth={strokeWidth}
            onStrokeWidth={setStrokeWidth}
            shelfOpen={shelfOpen}
            onShelf={setShelfOpen}
            content={content}
            onContent={(change) => setContent((current) => ({ ...current, ...change }))}
            waiting={waiting}
            onPlace={() => void placer.current?.place()}
            onCancelWaiting={() => placer.current?.cancel()}
            redactions={redactions}
            onRemoveRedaction={(index) => setRedactions((current) => current.filter((_, at) => at !== index))}
            onApplyRedactions={(rewrite) => void applyRedactions(rewrite)}
            applying={applying}
            onOpen={openTarget}
          />
        )}
        {page.kind === "panel" && <PanelPage key={page.name} name={page.name} onBack={toTools} {...panelProps} />}
        {/* The paragraph editor puts its formatting here while a paragraph is
            open. The slot is always mounted so it is there the moment one is. */}
        <div className="side-page side-text" ref={setTextSlot} hidden={page.kind !== "text"} />
        {page.kind === "text" && textSlot === null && <BackLink onClick={toTools} />}
      </aside>

      <main className="canvas" data-scroller="">
        <PageView
          key={doc.id}
          engine={engine}
          documentId={doc.id}
          pageIndex={pageIndex}
          version={doc.version}
          tool={tool}
          markColor={markColor}
          strokeWidth={strokeWidth}
          redactions={redactions.filter((region) => region.pageIndex === pageIndex)}
          onRedact={(region) => {
            setRedactions((current) => [...current, region]);
            if (page.kind !== "family" || page.group !== "protect") setPage({ kind: "family", group: "protect" });
          }}
          onEdited={onEdited}
          onError={onError}
          content={content}
          onWaiting={setWaiting}
          placer={placer}
          onPlaced={onPlaced}
          textControls={textSlot}
          onEditingChange={onEditingChange}
          found={found && found.pageIndex === pageIndex ? found.bounds : null}
        />
      </main>

      {signedRedaction && (
        <Dialog
          title="This file is signed"
          onDismiss={() => setSignedRedaction(null)}
          actions={
            <>
              <button type="button" className="btn btn-secondary" onClick={() => setSignedRedaction(null)}>
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-danger"
                onClick={() => {
                  const { rewrite } = signedRedaction;
                  setSignedRedaction(null);
                  void applyRedactions(rewrite, true);
                }}
              >
                Redact anyway
              </button>
            </>
          }
        >
          <p className="dialog-note">Redacting breaks the signature.</p>
        </Dialog>
      )}

      {palette && (
        <CommandPalette
          items={paletteItems}
          initial={suggested}
          extra={goToPage}
          placeholder="Do something with this file…"
          onClose={() => setPalette(false)}
        />
      )}
    </div>
  );
}
