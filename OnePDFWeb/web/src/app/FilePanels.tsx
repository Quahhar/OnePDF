/**
 * The side panel's pages that make a new file out of this one: smaller,
 * joined to others, cut apart, or converted to Word, Excel, PowerPoint, text
 * or pictures, plus finding words and recognising scanned ones.
 *
 * Each runs one or two engine calls, and offers only what the engine does.
 */

import { useEffect, useMemo, useRef, useState } from "react";

import type { TitanPdfExportFormat, TitanPdfOptimizeOptions, TitanPdfOptimizeReport, TitanPdfTextBlock } from "../engine/generated/api";
import { msg, t, tn } from "../i18n";
import type { ConvertFormat } from "./catalog";
import { findInBlocks, type Found } from "./find";
import { Icon, type IconName } from "./icons";
import { sizeOf } from "./library";
import { parsePageRanges } from "./pageRanges";
import { Choice, DoneCard, download, pickFiles, saveFiles, Section, stem, useGuard, useRun, type OutFile, type PanelProps } from "./panelKit";
import { editsLanded } from "./pendingEdits";

// ---------------------------------------------------------------------------

type Level = "light" | "balanced" | "smallest";

/**
 * How hard each level squeezes. Pictures are where the bytes are: fonts are
 * subset and duplicates dropped at every level, and the levels differ in how
 * far pictures are scaled down and how hard they are recompressed.
 */
const levels: Record<Level, { label: string; detail: string; options: Pick<TitanPdfOptimizeOptions, "maxImageDimension" | "jpegQuality"> }> = {
  light: { label: msg("Light"), detail: msg("Pictures stay full size"), options: { maxImageDimension: null, jpegQuality: 90 } },
  balanced: { label: msg("Balanced"), detail: msg("Text stays crisp, pictures shrink"), options: { maxImageDimension: 2400, jpegQuality: 80 } },
  smallest: { label: msg("Smallest"), detail: msg("For email and the web"), options: { maxImageDimension: 1400, jpegQuality: 60 } },
};

export function CompressPanel({ engine, bytes, password, version, documentName, onReplaceBytes, onError, busy }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [level, setLevel] = useState<Level>("balanced");
  const [size, setSize] = useState<number | null>(null);
  // Someone's signature on the file, which compressing it ends: said before
  // the button is pressed, rather than refused after.
  const [signed, setSigned] = useState(false);
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<{ report: TitanPdfOptimizeReport; bytes: Uint8Array } | null>(null);

  useEffect(() => {
    let current = true;
    void bytes()
      .then(async (data) => {
        if (!current) return;
        setSize(data.length);
        const info = await engine.pdfSignatureInfo(data, password).catch(() => null);
        if (current) setSigned((info?.count ?? 0) > 0);
      })
      .catch(() => {});
    return () => {
      current = false;
    };
  }, [bytes, engine, password, version]);

  const compress = guard(async () => {
    setWorking(true);
    try {
      const source = await bytes();
      const result = await run(() =>
        engine.optimizePdfDocument(source, password, {
          ...levels[level].options,
          subsetFonts: true,
          deduplicateObjects: true,
          dropOrphans: true,
          // Rewriting a signed file makes readers report it changed: the panel
          // says so above the button, and pressing it is the consent.
          allowSignatureInvalidation: signed,
        }),
      );
      if (!result) return;
      setDone({ report: result.report, bytes: result.bytes });
      if (result.report.rewritten) {
        await onReplaceBytes(
          result.bytes,
          t("Compressed: {before} → {after}", { before: sizeOf(result.report.originalBytes), after: sizeOf(result.report.optimizedBytes) }),
        );
      }
    } finally {
      setWorking(false);
    }
  });

  if (done) {
    const { report } = done;
    const saved = report.originalBytes > 0 ? Math.round(100 * (1 - report.optimizedBytes / report.originalBytes)) : 0;
    return report.rewritten ? (
      <DoneCard
        title={`${sizeOf(report.originalBytes)} → ${sizeOf(report.optimizedBytes)}`}
        actions={
          <>
            <button type="button" className="btn btn-primary" onClick={() => download({ name: documentName, data: done.bytes, type: "application/pdf" })}>
              {t("Download")}
            </button>
            <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
              {t("Again")}
            </button>
          </>
        }
      >
        {saved}% smaller. Save to keep it.
      </DoneCard>
    ) : (
      <DoneCard
        title={t("Already as small as it gets")}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Try another level")}
          </button>
        }
      />
    );
  }

  return (
    <>
      <div className="stat">
        <span className="stat-value">{size === null ? "…" : sizeOf(size)}</span>
        <span className="stat-label">{t("Current size")}</span>
      </div>
      <Section title={t("How small")}>
        <div className="options" role="group" aria-label={t("How small")}>
          {(Object.keys(levels) as Level[]).map((key) => (
            <Choice key={key} label={t(levels[key].label)} detail={t(levels[key].detail)} chosen={level === key} onChoose={() => setLevel(key)} />
          ))}
        </div>
      </Section>
      {signed && <p className="side-note">{t("This file is signed. Compressing it rewrites it, so the signature will no longer verify.")}</p>}
      <div className="side-actions">
        <button type="button" className="btn btn-primary" disabled={working || busy} onClick={compress}>
          <Icon name="compress" size={16} />
          {working ? t("Compressing…") : t("Compress")}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------

interface Joining {
  key: string;
  name: string;
  bytes: Uint8Array;
  pages: number | null;
}

export function MergePanel({ engine, bytes, password, documentName, pageCount, onReplaceBytes, onError, busy, preset }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [others, setOthers] = useState<Joining[]>([]);
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<{ files: number; pages: number } | null>(null);

  const addFiles = async (files: readonly File[]) => {
    const read: Joining[] = [];
    for (const file of files) {
      const data = new Uint8Array(await file.arrayBuffer());
      // How many pages each brings, so the list can say what the result will
      // hold. A file the engine cannot open is caught here, before the merge.
      let pages: number | null = null;
      try {
        const id = await engine.openDocument(data, "pdf", null);
        pages = await engine.pdfCanvasPageCount(id);
        await engine.closeDocument(id);
      } catch (error) {
        onError(t("{name} cannot be merged: {reason}", { name: file.name, reason: error instanceof Error ? error.message : String(error) }));
        continue;
      }
      read.push({ key: crypto.randomUUID(), name: file.name, bytes: data, pages });
    }
    setOthers((current) => [...current, ...read]);
  };

  const add = guard(async () => addFiles(await pickFiles("application/pdf,.pdf")));

  // Files chosen together on the Merge page arrive already listed, once: the
  // ref holds across the second mount React's strict mode gives in development.
  const presetTaken = useRef(false);
  useEffect(() => {
    if (presetTaken.current || preset?.kind !== "merge" || preset.files.length === 0) return;
    presetTaken.current = true;
    guard(() => addFiles(preset.files))();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [preset]);

  const move = (index: number, by: number) =>
    setOthers((current) => {
      const next = [...current];
      const [item] = next.splice(index, 1);
      next.splice(Math.max(0, Math.min(next.length, index + by)), 0, item!);
      return next;
    });

  const merge = guard(async () => {
    setWorking(true);
    try {
      const source = await bytes();
      const merged = await run(() =>
        engine.mergePdfDocuments([{ bytes: source, password }, ...others.map((other) => ({ bytes: other.bytes, password: null }))]),
      );
      if (!merged) return;
      const pages = pageCount + others.reduce((sum, other) => sum + (other.pages ?? 0), 0);
      setDone({ files: others.length + 1, pages });
      setOthers([]);
      await onReplaceBytes(merged, tn("Merged {n} file", "Merged {n} files", others.length + 1));
    } finally {
      setWorking(false);
    }
  });

  if (done) {
    return (
      <DoneCard
        title={`${done.files} files, ${done.pages} pages`}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Merge more")}
          </button>
        }
      >
        {t("Save to keep it.")}
      </DoneCard>
    );
  }

  const total = pageCount + others.reduce((sum, other) => sum + (other.pages ?? 0), 0);
  return (
    <>
      <Section title={t("Files, in order")}>
        <ol className="list merge-list">
          <li className="list-item merge-first">
            <span className="list-row static">
              <strong>{documentName}</strong>
              <span>This file · {pageCount} page{pageCount === 1 ? "" : "s"}</span>
            </span>
          </li>
          {others.map((other, index) => (
            <li key={other.key} className="list-item">
              <span className="list-row static">
                <strong>{other.name}</strong>
                <span>{other.pages === null ? t("? pages") : tn("{n} page", "{n} pages", other.pages)}</span>
              </span>
              <button type="button" className="icon-button" aria-label={t("Move {name} up", { name: other.name })} disabled={index === 0} onClick={() => move(index, -1)}>
                <Icon name="up" size={16} />
              </button>
              <button
                type="button"
                className="icon-button"
                aria-label={t("Move {name} down", { name: other.name })}
                disabled={index === others.length - 1}
                onClick={() => move(index, 1)}
              >
                <Icon name="down" size={16} />
              </button>
              <button
                type="button"
                className="icon-button"
                aria-label={t("Take {name} out", { name: other.name })}
                onClick={() => setOthers((current) => current.filter((entry) => entry.key !== other.key))}
              >
                <Icon name="close" size={16} />
              </button>
            </li>
          ))}
        </ol>
        <button type="button" className="btn btn-secondary btn-block btn-dashed" onClick={add} disabled={working}>
          <Icon name="plus" size={16} />
          {t("Add PDFs…")}
        </button>
      </Section>
      <div className="side-actions">
        <button type="button" className="btn btn-primary" disabled={others.length === 0 || working || busy} onClick={merge}>
          <Icon name="merge" size={16} />
          {working
            ? t("Merging…")
            : others.length === 0
              ? t("Merge")
              : `${tn("Merge {n} file", "Merge {n} files", others.length + 1)} (${tn("{n} page", "{n} pages", total)})`}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------

export function SplitPanel({ engine, bytes, documentName, pageCount, onError, busy }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [mode, setMode] = useState<"every" | "pick">("pick");
  const [written, setWritten] = useState("");
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<string | null>(null);

  const picked = useMemo(() => parsePageRanges(written, pageCount), [written, pageCount]);
  const name = stem(documentName);

  const split = guard(async () => {
    setWorking(true);
    try {
      const source = await bytes();
      let files: OutFile[];
      if (mode === "every") {
        const pages = await run(() => engine.splitPdfPages(source));
        if (!pages) return;
        const width = String(pages.length).length;
        files = pages.map((data, index) => ({
          name: `${t("{name} - page {n}", { name, n: String(index + 1).padStart(width, "0") })}.pdf`,
          data,
          type: "application/pdf",
        }));
      } else {
        if ("error" in picked) return;
        const data = await run(() => engine.extractPdfPages(source, picked.pages));
        if (!data) return;
        files = [{ name: `${name} - pages ${written.replace(/\s+/g, "")}.pdf`, data, type: "application/pdf" }];
      }
      const where = await saveFiles(files);
      setDone(`${where}: ${files.length === 1 ? files[0]!.name : `${files.length} files`}.`);
    } finally {
      setWorking(false);
    }
  });

  if (done) {
    return (
      <DoneCard
        title={t("Split")}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Split again")}
          </button>
        }
      >
        {done}
      </DoneCard>
    );
  }

  return (
    <>
      <Section title={t("How to split")}>
        <div className="options" role="group" aria-label={t("How to split")}>
          <Choice label={t("Pick pages")} detail={t("Save the pages you name as one new file")} chosen={mode === "pick"} onChoose={() => setMode("pick")} />
          <Choice
            label={t("Every page")}
            detail={t("{n} files, one page each", { n: pageCount })}
            chosen={mode === "every"}
            onChoose={() => setMode("every")}
            disabled={pageCount < 2}
          />
        </div>
        {mode === "pick" && (
          <label className="field-block">
            <span className="control-label">{t("Pages")}</span>
            <input
              className="field"
              value={written}
              onChange={(event) => setWritten(event.target.value)}
              placeholder={pageCount > 2 ? `1-2, ${pageCount}` : "1"}
              aria-invalid={written !== "" && "error" in picked}
              inputMode="numeric"
            />
            {written !== "" && "error" in picked && <span className="field-error">{picked.error}</span>}
          </label>
        )}
      </Section>
      <div className="side-actions">
        <button
          type="button"
          className="btn btn-primary"
          disabled={working || busy || (mode === "pick" && "error" in picked)}
          onClick={split}
        >
          <Icon name="split" size={16} />
          {working
            ? t("Splitting…")
            : mode === "every"
              ? t("Split into {n} files", { n: pageCount })
              : "pages" in picked
                ? tn("Save {n} page as a file", "Save {n} pages as a file", picked.pages.length)
                : t("Save as a file")}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------

/** Pixels per point for page pictures: 2 is 144 dots per inch, sharp on screens and fine for print proofs. */
const PICTURE_SCALE = 2;

/** JPEG quality for page pictures: small files, with text still clean at 144 dots per inch. */
const JPEG_QUALITY = 88;

/**
 * What Convert makes, and how. A document is read from the open PDF by the
 * engine (`exportPdfDocument`), unsaved edits and recognised scans included;
 * a picture is drawn from the file's bytes, a page at a time.
 */
const outputs: Record<
  ConvertFormat,
  { label: string; detail: string; extension: string; type: string } & (
    | { kind: "document"; format: TitanPdfExportFormat }
    | { kind: "picture"; quality: number | null }
  )
> = {
  word: {
    label: msg("Word"),
    detail: msg(".docx you can edit, fonts and layout kept"),
    extension: "docx",
    type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    kind: "document",
    format: "word",
  },
  excel: {
    label: msg("Excel"),
    detail: msg(".xlsx, a sheet per page, numbers as numbers"),
    extension: "xlsx",
    type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    kind: "document",
    format: "excel",
  },
  powerpoint: {
    label: msg("PowerPoint"),
    detail: msg(".pptx, a slide per page"),
    extension: "pptx",
    type: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    kind: "document",
    format: "powerPoint",
  },
  jpg: { label: msg("JPG"), detail: msg("A picture of each page, small files"), extension: "jpg", type: "image/jpeg", kind: "picture", quality: JPEG_QUALITY },
  png: { label: msg("PNG"), detail: msg("A picture of each page, perfectly sharp"), extension: "png", type: "image/png", kind: "picture", quality: null },
  text: { label: msg("Text"), detail: msg(".txt, the words in reading order"), extension: "txt", type: "text/plain", kind: "document", format: "plainText" },
  markdown: {
    label: msg("Markdown"),
    detail: msg(".md, with headings, lists and tables"),
    extension: "md",
    type: "text/markdown",
    kind: "document",
    format: "markdown",
  },
};

const formats = Object.keys(outputs) as ConvertFormat[];

/** The picture each format goes by in the list. */
const formatIcons: Record<ConvertFormat, IconName> = {
  word: "word",
  excel: "sheet",
  powerpoint: "slides",
  jpg: "image",
  png: "image",
  text: "text",
  markdown: "hash",
};

export function ConvertPanel({ engine, documentId, bytes, documentName, pageIndex, pageCount, onError, busy, preset }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [format, setFormat] = useState<ConvertFormat>(preset?.kind === "convert" ? preset.format : "word");
  const [scope, setScope] = useState<"page" | "all">(pageCount > 1 ? "all" : "page");
  const [working, setWorking] = useState(false);
  const [done, setDone] = useState<{ said: string; notes: readonly string[] } | null>(null);
  const name = stem(documentName);
  const output = outputs[format];
  const pictures = output.kind === "picture" ? scope : null;

  const convert = guard(async () => {
    setWorking(true);
    try {
      const files: OutFile[] = [];
      let notes: readonly string[] = [];
      if (output.kind === "document") {
        // Unsaved edits are converted too, the one just committed included.
        await editsLanded(documentId);
        const converted = await run(() => engine.exportPdfDocument(documentId, output.format));
        if (!converted) return;
        files.push({ name: `${name}.${output.extension}`, data: converted.bytes, type: output.type });
        notes = converted.notes;
      } else {
        const source = await bytes();
        const drawOne = (index: number) =>
          output.quality === null
            ? engine.renderPdfPagePng(source, index, PICTURE_SCALE)
            : engine.renderPdfPageJpeg(source, index, PICTURE_SCALE, output.quality);
        const drawAll = () =>
          output.quality === null ? engine.pdfPagesToImages(source, PICTURE_SCALE) : engine.pdfPagesToJpeg(source, PICTURE_SCALE, output.quality);
        if (pictures === "page") {
          const picture = await run(() => drawOne(pageIndex));
          if (!picture) return;
          files.push({ name: `${t("{name} - page {n}", { name, n: pageIndex + 1 })}.${output.extension}`, data: picture, type: output.type });
        } else {
          const drawn = await run(drawAll);
          if (!drawn) return;
          const width = String(drawn.length).length;
          drawn.forEach((data, index) =>
            files.push({
              name: `${t("{name} - page {n}", { name, n: String(index + 1).padStart(width, "0") })}.${output.extension}`,
              data,
              type: output.type,
            }),
          );
        }
      }
      const where = await saveFiles(files);
      setDone({ said: `${where}: ${files.length === 1 ? files[0]!.name : tn("{n} picture", "{n} pictures", files.length)}.`, notes });
    } finally {
      setWorking(false);
    }
  });

  if (done) {
    return (
      <DoneCard
        title={output.kind === "picture" ? t("Pictures saved") : t("{format} file saved", { format: t(output.label) })}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Convert again")}
          </button>
        }
      >
        {done.said}
        {done.notes.length > 0 && <span className="done-detail">{done.notes.join(" ")}</span>}
      </DoneCard>
    );
  }

  return (
    <>
      <Section title={t("Convert to")}>
        <div className="options" role="group" aria-label={t("Convert to")}>
          {formats.map((key) => (
            <Choice
              key={key}
              label={t(outputs[key].label)}
              detail={t(outputs[key].detail)}
              icon={<Icon name={formatIcons[key]} size={18} />}
              chosen={format === key}
              onChoose={() => setFormat(key)}
            />
          ))}
        </div>
      </Section>
      {output.kind === "picture" && pageCount > 1 && (
        <Section title={t("Which pages")}>
          <div className="options" role="group" aria-label={t("Which pages")}>
            <Choice label={t("Every page")} detail={t("{n} pictures, into a folder you choose", { n: pageCount })} chosen={scope === "all"} onChoose={() => setScope("all")} />
            <Choice label={t("Page {n}", { n: pageIndex + 1 })} detail={t("The page on screen")} chosen={scope === "page"} onChoose={() => setScope("page")} />
          </div>
        </Section>
      )}
      <div className="side-actions">
        <button type="button" className="btn btn-primary" disabled={working || busy} onClick={convert}>
          <Icon name="convert" size={16} />
          {working
            ? output.kind === "picture"
              ? t("Drawing the pages…")
              : t("Making the {format} file…", { format: t(output.label) })
            : pictures === "all" && pageCount > 1
              ? t("Save {n} pictures", { n: pageCount })
              : pictures
                ? t("Save the picture")
                : t("Convert to {format}", { format: t(output.label) })}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------

export function OcrPanel({ scannedPages, recognitionBlocked, onRecognize, busy }: PanelProps) {
  return (
    <>
      <div className="stat">
        <span className="stat-value">{scannedPages}</span>
        <span className="stat-label">scanned page{scannedPages === 1 ? "" : "s"}</span>
      </div>
      {recognitionBlocked && <p className="callout">{recognitionBlocked}</p>}
      <div className="side-actions">
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy || scannedPages === 0 || recognitionBlocked !== null}
          onClick={() => void onRecognize()}
        >
          <Icon name="scan" size={16} />
          {t("Recognise text")}
        </button>
      </div>
    </>
  );
}

// ---------------------------------------------------------------------------

/** No more results than this are listed; a search for "e" is not a list anyone reads. */
const FIND_LIMIT = 300;

export function FindPanel({ engine, documentId, pageCount, version, onGoToPage, onFound, onError }: PanelProps) {
  const [query, setQuery] = useState("");
  const [matchCase, setMatchCase] = useState(false);
  const [results, setResults] = useState<Found[] | null>(null);
  const [chosen, setChosen] = useState<number | null>(null);
  // Each page's paragraphs, read once per version of the document.
  const blocks = useRef<{ version: number; pages: Map<number, TitanPdfTextBlock[]> }>({ version, pages: new Map() });
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => input.current?.focus(), []);
  useEffect(() => () => onFound(null), [onFound]);

  useEffect(() => {
    if (blocks.current.version !== version) blocks.current = { version, pages: new Map() };
    if (query.trim() === "") {
      setResults(null);
      return;
    }
    let current = true;
    // Typed letters arrive faster than pages can be read: wait for a pause.
    const timer = window.setTimeout(() => {
      void (async () => {
        const found: Found[] = [];
        for (let page = 0; page < pageCount && found.length < FIND_LIMIT; page++) {
          let onPage = blocks.current.pages.get(page);
          if (!onPage) {
            try {
              onPage = await engine.pdfCanvasTextBlocks(documentId, page);
            } catch (error) {
              onError(error instanceof Error ? error.message : String(error));
              return;
            }
            blocks.current.pages.set(page, onPage);
          }
          if (!current) return;
          found.push(...findInBlocks(onPage, query, matchCase));
        }
        if (current) {
          setResults(found.slice(0, FIND_LIMIT));
          setChosen(null);
        }
      })();
    }, 200);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [engine, documentId, pageCount, query, matchCase, version, onError]);

  const show = (index: number) => {
    const result = results?.[index];
    if (!result) return;
    setChosen(index);
    onGoToPage(result.pageIndex);
    onFound({ pageIndex: result.pageIndex, bounds: result.bounds });
  };

  return (
    <>
      <form
        className="stack"
        onSubmit={(event) => {
          event.preventDefault();
          if (results && results.length > 0) show(chosen === null ? 0 : (chosen + 1) % results.length);
        }}
      >
        <label className="field-block">
          <span className="control-label">{t("Find")}</span>
          <span className="field-icon">
            <Icon name="search" size={16} />
            <input
              ref={input}
              className="field"
              type="search"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder={t("Words on any page")}
              aria-describedby="find-summary"
            />
          </span>
        </label>
        <label className="check">
          <input type="checkbox" checked={matchCase} onChange={(event) => setMatchCase(event.target.checked)} />
          <span>{t("Match capitals")}</span>
        </label>
      </form>
      <p className="side-note find-summary" id="find-summary" aria-live="polite">
        {results === null
          ? ""
          : results.length === 0
            ? t("No matches.")
            : `${
                results.length === FIND_LIMIT ? t("The first {n} matches", { n: FIND_LIMIT }) : tn("{n} match", "{n} matches", results.length)
              }${chosen === null ? "" : ` · ${t("showing {n}", { n: chosen + 1 })}`}`}
      </p>
      {results && results.length > 0 && (
        <ul className="list find-list">
          {results.map((result, index) => (
            <li key={index}>
              <button type="button" className={chosen === index ? "list-row list-row-on" : "list-row"} onClick={() => show(index)}>
                <span className="find-snippet">
                  {result.before}
                  <mark>{result.match}</mark>
                  {result.after}
                </span>
                <span>Page {result.pageIndex + 1}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
