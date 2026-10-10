/**
 * The writer: a PDF made from nothing.
 *
 * A page to type on, the size and margins of the paper chosen, with what a
 * word processor has for formatting down the side: styles, faces, sizes,
 * colours, alignment, lists, links, pictures, tables and page breaks.
 * "Create PDF" turns it into a Word file (docx.ts) and hands that to the
 * engine's own Word-to-PDF converter, the one Word to PDF uses, and the PDF it
 * makes opens in the editor, where every other tool works on it. The same
 * Word file is offered as a download, to keep editing elsewhere.
 *
 * "Blank pages" is the other way to start: as many empty pages as asked for,
 * in the paper set here, opened on Add text.
 *
 * The page is a `contenteditable`, and the formatting is the browser's own
 * editing commands. What is written is kept in this browser as it is
 * written (draft.ts), and is never sent anywhere.
 */

import { useCallback, useEffect, useRef, useState, type ChangeEvent, type CSSProperties, type MouseEvent } from "react";

import type { Engine } from "../../engine/client";
import { EngineError } from "../../engine/errors";
import { msg, t, tn } from "../../i18n";
import type { Target } from "../catalog";
import { Icon } from "../icons";
import { saveFiles, Section } from "../panelKit";
import { ThemeToggle } from "../theme";
import { blankDocument, buildDocx, pageTwips, PAPER, type PageSize, type WriterDocument } from "./docx";
import { clearDraft, loadDraft, saveDraft } from "./draft";
import { documentFromEditor, PAGE_BREAK_ATTRIBUTE, type WriterSettings } from "./fromHtml";

interface Props {
  engine: Engine;
  /** Open what was made: a PDF's name and bytes, the tool to open it on, and anything the converter noted. */
  onCreated: (name: string, bytes: Uint8Array, target: Target | null, notes: readonly string[]) => Promise<unknown>;
  onClose: () => void;
  onError: (message: string) => void;
  busy: boolean;
}

const FACES: { label: string; family: string; css: string }[] = [
  { label: msg("Sans serif"), family: "Arial", css: "Arial, Helvetica, 'Liberation Sans', sans-serif" },
  { label: msg("Serif"), family: "Times New Roman", css: "'Times New Roman', Times, 'Liberation Serif', serif" },
  { label: msg("Monospace"), family: "Courier New", css: "'Courier New', Courier, 'Liberation Mono', monospace" },
];

const SIZES = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 72];

const STYLES: { label: string; tag: string }[] = [
  { label: msg("Paragraph"), tag: "P" },
  { label: msg("Heading 1"), tag: "H1" },
  { label: msg("Heading 2"), tag: "H2" },
  { label: msg("Heading 3"), tag: "H3" },
  { label: msg("Quote"), tag: "BLOCKQUOTE" },
];

const MARGINS: { label: string; mm: number }[] = [
  { label: msg("Narrow"), mm: 12.7 },
  { label: msg("Normal"), mm: 25.4 },
  { label: msg("Wide"), mm: 38.1 },
];

/** Pixels the editor shows a millimetre as: the page at 96 to the inch, as a browser prints. */
const PX_PER_MM = 96 / 25.4;

/** A new document's settings. Its title is in the language in use. */
const defaultSettings = (): WriterSettings => ({
  title: t("Untitled document"),
  font: "Arial",
  sizePt: 11,
  page: { size: "a4", landscape: false, marginMm: 25.4 },
});

const STARTING_HTML = "<h1><br></h1><p><br></p>";

/** A file name from the document's title: what the PDF and the Word file are called. */
export function fileStem(title: string): string {
  const clean = title
    .replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 80);
  return clean || t("Untitled document");
}

/** An address as typed, made into one a reader can follow, or null. */
export function linkAddress(typed: string): string | null {
  const text = typed.trim();
  if (!text) return null;
  if (/^(https?:|mailto:|tel:)/i.test(text)) return text;
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(text)) return `mailto:${text}`;
  if (/^\+?[\d\s()-]{6,}$/.test(text)) return `tel:${text.replace(/[\s()-]/g, "")}`;
  if (/^[^\s]+\.[a-z]{2,}(\/\S*)?$/i.test(text)) return `https://${text}`;
  return null;
}

/** A picture a person chose, as a `data:` address the page and the Word file can both hold. */
async function pictureData(file: File): Promise<{ src: string; width: number; height: number }> {
  const bitmap = await createImageBitmap(file);
  // Large photos are drawn smaller first: a phone's 12-megapixel picture would
  // make a Word file, and a PDF, of tens of megabytes for no visible gain.
  const longest = 2000;
  const scale = Math.min(1, longest / Math.max(bitmap.width, bitmap.height));
  const width = Math.max(1, Math.round(bitmap.width * scale));
  const height = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  const photo = /jpe?g/i.test(file.type) || /\.jpe?g$/i.test(file.name);
  return { src: canvas.toDataURL(photo ? "image/jpeg" : "image/png", 0.9), width, height };
}

function escapeHtml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

export function Writer({ engine, onCreated, onClose, onError, busy }: Props) {
  const editor = useRef<HTMLDivElement>(null);
  const savedRange = useRef<Range | null>(null);
  const saveTimer = useRef(0);
  const [settings, setSettings] = useState<WriterSettings>(defaultSettings);
  const [ready, setReady] = useState(false);
  const [working, setWorking] = useState<string | null>(null);
  const [panelShown, setPanelShown] = useState(true);
  const [state, setState] = useState({ bold: false, italic: false, underline: false, strike: false, block: "P", bullets: false, numbers: false });
  const [linkText, setLinkText] = useState("");
  const [rows, setRows] = useState(3);
  const [columns, setColumns] = useState(3);
  const [headerRow, setHeaderRow] = useState(true);
  const [blankCount, setBlankCount] = useState(1);
  const [picture, setPicture] = useState<HTMLImageElement | null>(null);
  const [empty, setEmpty] = useState(true);
  const pictureInput = useRef<HTMLInputElement>(null);

  // ------------------------------------------------------------- the draft

  useEffect(() => {
    let current = true;
    void loadDraft().then((draft) => {
      if (!current || !editor.current) return;
      editor.current.innerHTML = draft?.html || STARTING_HTML;
      if (draft?.settings) {
        const defaults = defaultSettings();
        setSettings({ ...defaults, ...draft.settings, page: { ...defaults.page, ...draft.settings.page } });
      }
      setReady(true);
      setEmpty(isEmpty(editor.current));
    });
    return () => {
      current = false;
    };
  }, []);

  // The latest of each, for a save that runs after this render has gone.
  const latest = useRef<{ html: string; settings: WriterSettings }>({ html: "", settings: defaultSettings() });
  latest.current.settings = settings;

  const flush = useCallback(() => {
    window.clearTimeout(saveTimer.current);
    if (editor.current) latest.current.html = editor.current.innerHTML;
    if (latest.current.html) void saveDraft({ html: latest.current.html, settings: latest.current.settings, savedAt: Date.now() });
  }, []);

  const keep = useCallback(
    (next: WriterSettings = settings) => {
      latest.current.settings = next;
      if (editor.current) latest.current.html = editor.current.innerHTML;
      window.clearTimeout(saveTimer.current);
      saveTimer.current = window.setTimeout(flush, 500);
    },
    [settings, flush],
  );

  // Closing the writer, or leaving the page, keeps what was last typed: the
  // half-second wait for the next keystroke is not allowed to lose it.
  useEffect(() => {
    const leaving = () => flush();
    window.addEventListener("pagehide", leaving);
    return () => {
      window.removeEventListener("pagehide", leaving);
      flush();
    };
  }, [flush]);

  const changeSettings = (change: (now: WriterSettings) => WriterSettings) => {
    setSettings((now) => {
      const next = change(now);
      keep(next);
      return next;
    });
  };

  // ----------------------------------------------------------- the selection

  // The panel's fields take the focus, and with it the selection: it is kept
  // whenever it is in the page, and put back before a command runs.
  useEffect(() => {
    const remember = () => {
      const selection = document.getSelection();
      const root = editor.current;
      if (!selection || selection.rangeCount === 0 || !root) return;
      const range = selection.getRangeAt(0);
      if (!root.contains(range.commonAncestorContainer)) return;
      savedRange.current = range.cloneRange();
      setState({
        bold: document.queryCommandState("bold"),
        italic: document.queryCommandState("italic"),
        underline: document.queryCommandState("underline"),
        strike: document.queryCommandState("strikeThrough"),
        block: String(document.queryCommandValue("formatBlock") || "P").toUpperCase(),
        bullets: document.queryCommandState("insertUnorderedList"),
        numbers: document.queryCommandState("insertOrderedList"),
      });
      const anchor = range.startContainer.nodeType === Node.ELEMENT_NODE ? (range.startContainer as Element) : range.startContainer.parentElement;
      const link = anchor?.closest("a");
      if (link && root.contains(link)) setLinkText(link.getAttribute("href") ?? "");
    };
    document.addEventListener("selectionchange", remember);
    return () => document.removeEventListener("selectionchange", remember);
  }, []);

  /** The page's own selection, if it is in the page. */
  const liveRange = (): Range | null => {
    const selection = document.getSelection();
    const root = editor.current;
    if (!selection || selection.rangeCount === 0 || !root) return null;
    const range = selection.getRangeAt(0);
    return root.contains(range.commonAncestorContainer) ? range : null;
  };

  /**
   * The selection back in the page before a command runs, but only when it
   * has left it, for the link field, say. A selection still in the page is
   * the latest one; the copy kept on `selectionchange` can be a keystroke
   * behind it, and putting that back after Enter sent the next words onto
   * the end of the paragraph before (2026-10-03).
   */
  const restore = () => {
    const root = editor.current;
    if (!root) return;
    const live = liveRange();
    root.focus({ preventScroll: true });
    const selection = document.getSelection();
    if (live) {
      savedRange.current = live.cloneRange();
    } else if (savedRange.current && selection) {
      selection.removeAllRanges();
      selection.addRange(savedRange.current);
    }
  };

  /** Keep the copy current after the keys and clicks that move the selection. */
  const noteSelection = () => {
    const live = liveRange();
    if (live) savedRange.current = live.cloneRange();
  };

  const changed = () => {
    if (editor.current) setEmpty(isEmpty(editor.current));
    keep();
  };

  /** One of the browser's editing commands, on what was selected in the page. */
  const exec = (command: string, value?: string, css = true) => {
    restore();
    document.execCommand("styleWithCSS", false, css ? "true" : "false");
    document.execCommand(command, false, value);
    changed();
  };

  /** Buttons keep the page's selection: pressing one must not move the focus. */
  const keepFocus = (event: MouseEvent) => event.preventDefault();

  const setSize = (pt: number) => {
    // `fontSize` knows seven sizes; the seventh, set as `<font>`, is then
    // swapped for a span of the size asked for.
    exec("fontSize", "7", false);
    for (const font of editor.current?.querySelectorAll('font[size="7"]') ?? []) {
      const span = document.createElement("span");
      span.style.fontSize = `${pt}pt`;
      span.append(...font.childNodes);
      font.replaceWith(span);
    }
    changed();
  };

  const insertHtml = (html: string) => exec("insertHTML", html);

  // -------------------------------------------------------------- pictures

  const choosePicture = () => pictureInput.current?.click();
  const onPicture = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      const made = await pictureData(file);
      // Shown at its own size where that fits, as wide as the text where not.
      const textWidth = textWidthPx(settings);
      const share = Math.min(100, Math.round((made.width / textWidth) * 100));
      insertHtml(`<img src="${made.src}" alt="" style="width: ${Math.max(10, share)}%">`);
    } catch {
      onError(t("{name} couldn’t be read as a picture. Try a PNG or JPEG.", { name: file.name }));
    }
  };

  const onPageClick = (event: MouseEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement;
    setPicture(target.tagName === "IMG" ? (target as HTMLImageElement) : null);
  };

  const sizePicture = (share: number) => {
    if (!picture) return;
    picture.style.width = `${share}%`;
    changed();
  };

  // ------------------------------------------------------------------ making

  const document_ = async (): Promise<WriterDocument | null> => {
    const root = editor.current;
    if (!root) return null;
    const made = await documentFromEditor(root, settings);
    const written = made.blocks.some((block) => block.kind !== "paragraph" || block.inlines.length > 0);
    if (!written) {
      onError(t("Write something first, or start with blank pages."));
      return null;
    }
    return made;
  };

  /** What the converter noted, less what the writer itself chose: the faces are the writer's. */
  const worthSaying = (notes: readonly string[]) => notes.filter((note) => !/is not on this device|are not on this device/.test(note));

  const create = async () => {
    flush();
    setWorking(msg("Creating the PDF…"));
    try {
      const made = await document_();
      if (!made) return;
      const converted = await engine.officeToPdfDocument(buildDocx(made));
      await onCreated(`${fileStem(settings.title)}.pdf`, converted.bytes, null, worthSaying(converted.notes));
    } catch (error) {
      onError(error instanceof EngineError ? error.message : t("The PDF couldn’t be made: {reason}", { reason: String(error instanceof Error ? error.message : error) }));
    } finally {
      setWorking(null);
    }
  };

  const downloadWord = async () => {
    setWorking(msg("Making the Word file…"));
    try {
      const made = await document_();
      if (!made) return;
      await saveFiles([
        {
          name: `${fileStem(settings.title)}.docx`,
          data: buildDocx(made),
          type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        },
      ]);
    } catch (error) {
      onError(t("The Word file couldn’t be made: {reason}", { reason: String(error instanceof Error ? error.message : error) }));
    } finally {
      setWorking(null);
    }
  };

  const createBlank = async () => {
    setWorking(msg("Making blank pages…"));
    try {
      const count = Math.max(1, Math.min(200, Math.round(blankCount) || 1));
      const converted = await engine.officeToPdfDocument(buildDocx(blankDocument(settings.page, count)));
      await onCreated(`${tn("Blank page", "{n} blank pages", count)}.pdf`, converted.bytes, { kind: "tool", tool: "text" }, []);
    } catch (error) {
      onError(error instanceof EngineError ? error.message : t("The pages couldn’t be made: {reason}", { reason: String(error instanceof Error ? error.message : error) }));
    } finally {
      setWorking(null);
    }
  };

  const startOver = () => {
    if (!editor.current) return;
    editor.current.innerHTML = STARTING_HTML;
    setPicture(null);
    void clearDraft();
    changed();
  };

  // ------------------------------------------------------------------ paper

  const paper = PAPER[settings.page.size];
  const twips = pageTwips(settings.page);
  const paperStyle = {
    "--paper-width": `${(twips.width / 1440) * 96}px`,
    "--paper-height": `${(twips.height / 1440) * 96}px`,
    "--paper-margin": `${settings.page.marginMm * PX_PER_MM}px`,
    "--paper-font": FACES.find((face) => face.family === settings.font)?.css ?? FACES[0]!.css,
    "--paper-size": `${settings.sizePt}pt`,
  } as CSSProperties;
  const disabled = busy || working !== null;

  return (
    <div className="workspace writer">
      <header className="topbar">
        <button type="button" className="btn btn-icon btn-secondary" aria-label={t("Close the writer")} title={t("Close")} onClick={onClose}>
          <Icon name="back" />
        </button>
        <div className="doc-title writer-title">
          <input
            className="doc-name doc-name-field"
            aria-label={t("Document name")}
            value={settings.title}
            onChange={(event) => changeSettings((now) => ({ ...now, title: event.target.value }))}
          />
        </div>
        <div className="history" role="group" aria-label={t("History")}>
          <button type="button" className="btn btn-icon btn-secondary" aria-label={t("Undo")} title={t("Undo")} onMouseDown={keepFocus} onClick={() => exec("undo")}>
            <Icon name="undo" />
          </button>
          <button type="button" className="btn btn-icon btn-secondary" aria-label={t("Redo")} title={t("Redo")} onMouseDown={keepFocus} onClick={() => exec("redo")}>
            <Icon name="redo" />
          </button>
        </div>
        <div className="topbar-spacer" />
        <ThemeToggle />
        <button type="button" className="btn btn-secondary writer-word" onClick={() => void downloadWord()} disabled={disabled}>
          <Icon name="word" size={16} />
          <span>{t("Word")}</span>
        </button>
        <button type="button" className="btn btn-primary" onClick={() => void create()} disabled={disabled || !ready}>
          {working === "Creating the PDF…" ? t("Creating…") : t("Create PDF")}
        </button>
      </header>

      <aside className={panelShown ? "side" : "side side-hidden"} aria-label={t("Formatting")}>
        <button type="button" className="sheet-handle" aria-label={panelShown ? t("Hide formatting") : t("Show formatting")} aria-expanded={panelShown} onClick={() => setPanelShown((shown) => !shown)}>
          <span className="sheet-handle-label">{t("Format")}</span>
        </button>
        <div className="side-page writer-panel">
          <Section title={t("Text")}>
            <div className="writer-row">
              <select
                className="field"
                aria-label={t("Style")}
                value={STYLES.some((style) => style.tag === state.block) ? state.block : "P"}
                onChange={(event) => exec("formatBlock", `<${event.target.value.toLowerCase()}>`)}
              >
                {STYLES.map((style) => (
                  <option key={style.tag} value={style.tag}>
                    {t(style.label)}
                  </option>
                ))}
              </select>
            </div>
            <div className="writer-row">
              <select className="field" aria-label={t("Face")} defaultValue="" onChange={(event) => event.target.value && exec("fontName", event.target.value)}>
                <option value="" disabled>
                  {t("Face")}
                </option>
                {FACES.map((face) => (
                  <option key={face.family} value={face.family}>
                    {t(face.label)}
                  </option>
                ))}
              </select>
              <select className="field writer-size" aria-label={t("Size")} defaultValue="" onChange={(event) => event.target.value && setSize(Number(event.target.value))}>
                <option value="" disabled>
                  {t("Size")}
                </option>
                {SIZES.map((size) => (
                  <option key={size} value={size}>
                    {size}
                  </option>
                ))}
              </select>
            </div>
            <div className="writer-toggles" role="group" aria-label={t("Character formatting")}>
              {(
                [
                  ["bold", "B", msg("Bold"), state.bold],
                  ["italic", "I", msg("Italic"), state.italic],
                  ["underline", "U", msg("Underline"), state.underline],
                  ["strikeThrough", "S", msg("Strikethrough"), state.strike],
                  ["superscript", "x²", msg("Superscript"), false],
                  ["subscript", "x₂", msg("Subscript"), false],
                ] as const
              ).map(([command, glyph, label, on]) => (
                <button
                  key={command}
                  type="button"
                  className={`writer-toggle writer-${command}`}
                  aria-label={t(label)}
                  title={t(label)}
                  aria-pressed={on}
                  onMouseDown={keepFocus}
                  onClick={() => exec(command)}
                >
                  {glyph}
                </button>
              ))}
            </div>
            <div className="writer-row writer-colours">
              <label className="writer-colour">
                <span>{t("Colour")}</span>
                <input type="color" defaultValue="#1f1b16" onChange={(event) => exec("foreColor", event.target.value)} />
              </label>
              <label className="writer-colour">
                <span>{t("Highlight")}</span>
                <input
                  type="color"
                  defaultValue="#fff3a3"
                  onChange={(event) => {
                    restore();
                    document.execCommand("styleWithCSS", false, "true");
                    if (!document.execCommand("hiliteColor", false, event.target.value)) document.execCommand("backColor", false, event.target.value);
                    changed();
                  }}
                />
              </label>
              <button type="button" className="btn btn-ghost btn-small" onMouseDown={keepFocus} onClick={() => exec("removeFormat")} title={t("Clear formatting")}>
                {t("Clear")}
              </button>
            </div>
          </Section>

          <Section title={t("Paragraph")}>
            <div className="writer-toggles" role="group" aria-label={t("Alignment and lists")}>
              {(
                [
                  ["justifyLeft", "alignLeft", msg("Align left")],
                  ["justifyCenter", "alignCenter", msg("Centre")],
                  ["justifyRight", "alignRight", msg("Align right")],
                  ["justifyFull", "alignJustify", msg("Justify")],
                  ["insertUnorderedList", "listBullet", msg("Bulleted list")],
                  ["insertOrderedList", "listNumber", msg("Numbered list")],
                  ["outdent", "outdent", msg("Decrease indent")],
                  ["indent", "indent", msg("Increase indent")],
                ] as const
              ).map(([command, icon, label]) => (
                <button
                  key={command}
                  type="button"
                  className="writer-toggle"
                  aria-label={t(label)}
                  title={t(label)}
                  aria-pressed={command === "insertUnorderedList" ? state.bullets : command === "insertOrderedList" ? state.numbers : undefined}
                  onMouseDown={keepFocus}
                  onClick={() => exec(command)}
                >
                  <Icon name={icon} size={17} />
                </button>
              ))}
            </div>
          </Section>

          <Section title={t("Insert")}>
            <form
              className="writer-row"
              onSubmit={(event) => {
                event.preventDefault();
                const address = linkAddress(linkText);
                if (!address) {
                  onError(t("That doesn’t look like a web address, an email address or a phone number."));
                  return;
                }
                const selection = savedRange.current;
                if (!selection || selection.collapsed) insertHtml(`<a href="${escapeHtml(address)}">${escapeHtml(linkText.trim())}</a>&nbsp;`);
                else exec("createLink", address);
              }}
            >
              <input className="field" aria-label={t("Link address")} placeholder={t("Link: web or email address")} value={linkText} onChange={(event) => setLinkText(event.target.value)} />
              <button type="submit" className="btn btn-secondary btn-small" aria-label={t("Add link")} title={t("Link the selected words")}>
                <Icon name="link" size={16} />
              </button>
              <button type="button" className="btn btn-ghost btn-small" onMouseDown={keepFocus} onClick={() => exec("unlink")} title={t("Remove the link")}>
                {t("Unlink")}
              </button>
            </form>
            <div className="writer-row">
              <button type="button" className="btn btn-secondary" onClick={choosePicture}>
                <Icon name="image" size={16} />
                {t("Picture")}
              </button>
              <button
                type="button"
                className="btn btn-secondary"
                onMouseDown={keepFocus}
                onClick={() => insertHtml(`<div ${PAGE_BREAK_ATTRIBUTE}="1" class="writer-page-break" contenteditable="false"></div><p><br></p>`)}
              >
                <Icon name="pageBreak" size={16} />
                {t("Page break")}
              </button>
              <input ref={pictureInput} type="file" accept="image/png,image/jpeg,image/webp,image/gif" hidden onChange={(event) => void onPicture(event)} />
            </div>
            {picture && (
              <div className="writer-row" role="group" aria-label={t("Picture size")}>
                <span className="control-label">{t("Picture")}</span>
                {[25, 50, 75, 100].map((share) => (
                  <button key={share} type="button" className="btn btn-ghost btn-small" onClick={() => sizePicture(share)}>
                    {share}%
                  </button>
                ))}
              </div>
            )}
            <div className="writer-row writer-table">
              <label>
                <span className="control-label">{t("Rows")}</span>
                <input className="field" type="number" min={1} max={50} value={rows} onChange={(event) => setRows(Number(event.target.value))} />
              </label>
              <label>
                <span className="control-label">{t("Columns")}</span>
                <input className="field" type="number" min={1} max={10} value={columns} onChange={(event) => setColumns(Number(event.target.value))} />
              </label>
              <label className="check">
                <input type="checkbox" checked={headerRow} onChange={(event) => setHeaderRow(event.target.checked)} />
                <span>{t("Header")}</span>
              </label>
              <button type="button" className="btn btn-secondary btn-small" onClick={() => insertHtml(tableHtml(rows, columns, headerRow))}>
                <Icon name="table" size={16} />
                {t("Table")}
              </button>
            </div>
          </Section>

          <Section title={t("Page")}>
            <div className="options options-tiles writer-paper-sizes" role="group" aria-label={t("Paper")}>
              {(Object.keys(PAPER) as PageSize[]).map((size) => (
                <button
                  key={size}
                  type="button"
                  className={settings.page.size === size ? "option option-on" : "option"}
                  aria-pressed={settings.page.size === size}
                  onClick={() => changeSettings((now) => ({ ...now, page: { ...now.page, size } }))}
                >
                  <span className="option-text">
                    <span className="option-label">{t(PAPER[size].label)}</span>
                  </span>
                </button>
              ))}
            </div>
            <div className="writer-row" role="group" aria-label={t("Orientation")}>
              {[false, true].map((landscape) => (
                <button
                  key={String(landscape)}
                  type="button"
                  className={settings.page.landscape === landscape ? "btn btn-secondary btn-small writer-on" : "btn btn-ghost btn-small"}
                  aria-pressed={settings.page.landscape === landscape}
                  onClick={() => changeSettings((now) => ({ ...now, page: { ...now.page, landscape } }))}
                >
                  {landscape ? t("Landscape") : t("Portrait")}
                </button>
              ))}
            </div>
            <div className="writer-row" role="group" aria-label={t("Margins")}>
              {MARGINS.map((margin) => (
                <button
                  key={margin.label}
                  type="button"
                  className={Math.abs(settings.page.marginMm - margin.mm) < 0.1 ? "btn btn-secondary btn-small writer-on" : "btn btn-ghost btn-small"}
                  aria-pressed={Math.abs(settings.page.marginMm - margin.mm) < 0.1}
                  onClick={() => changeSettings((now) => ({ ...now, page: { ...now.page, marginMm: margin.mm } }))}
                >
                  {t(margin.label)}
                </button>
              ))}
            </div>
            <div className="writer-row">
              <label className="writer-inline-label">
                <span className="control-label">{t("Document face")}</span>
                <select className="field" value={settings.font} onChange={(event) => changeSettings((now) => ({ ...now, font: event.target.value }))}>
                  {FACES.map((face) => (
                    <option key={face.family} value={face.family}>
                      {t(face.label)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="writer-inline-label">
                <span className="control-label">{t("Size")}</span>
                <select className="field writer-size" value={settings.sizePt} onChange={(event) => changeSettings((now) => ({ ...now, sizePt: Number(event.target.value) }))}>
                  {SIZES.filter((size) => size <= 24).map((size) => (
                    <option key={size} value={size}>
                      {size}
                    </option>
                  ))}
                </select>
              </label>
            </div>
            <p className="side-note">
              {t(paper.label)}, {settings.page.landscape ? t("landscape") : t("portrait")}
            </p>
          </Section>

          <Section title={t("Blank pages")}>
            <div className="writer-row">
              <label className="writer-inline-label">
                <span className="control-label">{t("Pages")}</span>
                <input className="field writer-count" type="number" min={1} max={200} value={blankCount} onChange={(event) => setBlankCount(Number(event.target.value))} />
              </label>
              <button type="button" className="btn btn-secondary" onClick={() => void createBlank()} disabled={disabled}>
                <Icon name="filePlus" size={16} />
                {working === "Making blank pages…" ? t("Making…") : t("Make blank PDF")}
              </button>
            </div>
          </Section>

          <Section>
            <button type="button" className="btn btn-ghost btn-small writer-start-over" onClick={startOver}>
              {t("Start over")}
            </button>
          </Section>
        </div>
      </aside>

      <main className="canvas writer-canvas">
        <div className="writer-paper" style={paperStyle} data-empty={empty ? "" : undefined}>
          <div
            ref={editor}
            className="writer-text"
            contentEditable={ready}
            suppressContentEditableWarning
            role="textbox"
            aria-multiline="true"
            aria-label={t("Your document")}
            spellCheck
            onInput={() => {
              noteSelection();
              changed();
            }}
            onKeyUp={noteSelection}
            onMouseUp={noteSelection}
            onClick={onPageClick}
            onKeyDown={(event) => {
              // Tab indents a list item or puts a tab in, rather than leaving the page.
              if (event.key === "Tab") {
                event.preventDefault();
                if (state.bullets || state.numbers) exec(event.shiftKey ? "outdent" : "indent");
                else if (!event.shiftKey) exec("insertText", "\t");
              }
              if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
                event.preventDefault();
                void create();
              }
            }}
          />
        </div>
        {working && (
          <p className="writer-working" role="status">
            <span className="spinner" aria-hidden="true" />
            {t(working)}
          </p>
        )}
      </main>
    </div>
  );
}

/** How wide the text is on the page, in CSS pixels. */
function textWidthPx(settings: WriterSettings): number {
  const twips = pageTwips(settings.page);
  return ((twips.width - 2 * twips.margin) / 1440) * 96;
}

function tableHtml(rows: number, columns: number, header: boolean): string {
  const r = Math.max(1, Math.min(50, Math.round(rows) || 1));
  const c = Math.max(1, Math.min(10, Math.round(columns) || 1));
  const row = (tag: "th" | "td") => `<tr>${Array.from({ length: c }, () => `<${tag}><br></${tag}>`).join("")}</tr>`;
  const body = Array.from({ length: r }, (_, index) => row(header && index === 0 ? "th" : "td")).join("");
  return `<table class="writer-table"><tbody>${body}</tbody></table><p><br></p>`;
}

/** Whether nothing has been written: only empty paragraphs and headings. */
function isEmpty(root: HTMLElement): boolean {
  if (root.querySelector("img, table, [data-page-break]")) return false;
  return (root.textContent ?? "").trim() === "";
}
