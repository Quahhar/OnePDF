/**
 * The side panel's pages that put something on every page: a watermark, page
 * numbers, a header and a footer. Each is one engine edit on the open
 * document, undone like any other.
 */

import { useState } from "react";

import type { TitanPdfPageTextPosition } from "../engine/generated/api";
import { colorOf } from "./palette";
import { Choice, DoneCard, pickFiles, useGuard, useRun, type PanelProps } from "./panelKit";

const every = (pageCount: number) => Array.from({ length: pageCount }, (_, index) => index);

const pages = (count: number) => `${count} page${count === 1 ? "" : "s"}`;

// ---------------------------------------------------------------------------

const strengths = {
  faint: { label: "Faint", detail: "Barely there behind the text", opacity: 0.12 },
  light: { label: "Light", detail: "Easy to read through", opacity: 0.25 },
  strong: { label: "Strong", detail: "Hard to miss", opacity: 0.5 },
} as const;
type Strength = keyof typeof strengths;

const angles = {
  diagonal: { label: "Across", detail: "Corner to corner", degrees: 45 },
  flat: { label: "Level", detail: "Straight across the middle", degrees: 0 },
} as const;
type Angle = keyof typeof angles;

/** The colour words are set in: a grey that reads on white and on colour. */
const WATERMARK_COLOR = "#8a8a8a";

/** Words big enough to cross an A4 page's width at 45°. */
const WATERMARK_SIZE = 72;

/** A picture watermark's width, as a share of the page's. */
const PICTURE_WIDTH = 0.5;

export function WatermarkPanel({ engine, documentId, pageCount, onEdited, onError }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [kind, setKind] = useState<"words" | "picture">("words");
  const [words, setWords] = useState("");
  const [picture, setPicture] = useState<{ name: string; bytes: Uint8Array } | null>(null);
  const [strength, setStrength] = useState<Strength>("light");
  const [angle, setAngle] = useState<Angle>("diagonal");
  const [done, setDone] = useState<string | null>(null);

  const choosePicture = guard(async () => {
    const [file] = await pickFiles("image/png,image/jpeg,.png,.jpg,.jpeg", false);
    if (file) setPicture({ name: file.name, bytes: new Uint8Array(await file.arrayBuffer()) });
  });

  const apply = guard(async () => {
    const shared = { pageIndices: every(pageCount), opacity: strengths[strength].opacity, rotationDegrees: angles[angle].degrees };
    const added =
      kind === "words"
        ? await run(() =>
            engine.addPdfTextWatermark(documentId, {
              ...shared,
              text: words.trim(),
              fontName: null,
              fontSize: WATERMARK_SIZE,
              color: colorOf(WATERMARK_COLOR),
            }),
          )
        : picture && (await run(() => engine.addPdfImageWatermark(documentId, { ...shared, bytes: picture.bytes, widthFraction: PICTURE_WIDTH })));
    if (!added) return;
    onEdited();
    setDone(kind === "words" ? `“${words.trim()}” is across ${pages(pageCount)}.` : `${picture?.name} is across ${pages(pageCount)}.`);
  });

  if (done) {
    return (
      <DoneCard
        title="Watermark added"
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            Add another
          </button>
        }
      >
        {done} Undo takes it off. Save to keep it.
      </DoneCard>
    );
  }

  const ready = kind === "words" ? words.trim() !== "" : picture !== null;
  return (
    <>
      <div className="options" role="group" aria-label="Watermark of">
        <Choice label="Words" detail="CONFIDENTIAL, DRAFT, your name" chosen={kind === "words"} onChoose={() => setKind("words")} />
        <Choice label="Picture" detail="A logo, a PNG or JPEG" chosen={kind === "picture"} onChoose={() => setKind("picture")} />
      </div>
      {kind === "words" ? (
        <label className="field-block">
          <span className="control-label">Words</span>
          <input className="field" value={words} placeholder="CONFIDENTIAL" onChange={(event) => setWords(event.target.value)} />
        </label>
      ) : (
        <button type="button" className="btn btn-secondary btn-block" onClick={choosePicture}>
          {picture ? `Picture: ${picture.name}` : "Choose a picture…"}
        </button>
      )}
      <div className="options" role="group" aria-label="How strong">
        {(Object.keys(strengths) as Strength[]).map((key) => (
          <Choice key={key} label={strengths[key].label} detail={strengths[key].detail} chosen={strength === key} onChoose={() => setStrength(key)} />
        ))}
      </div>
      <div className="options" role="group" aria-label="Which way">
        {(Object.keys(angles) as Angle[]).map((key) => (
          <Choice key={key} label={angles[key].label} detail={angles[key].detail} chosen={angle === key} onChoose={() => setAngle(key)} />
        ))}
      </div>
      <button type="button" className="btn btn-primary btn-block" disabled={!ready} onClick={apply}>
        Put it on {pageCount === 1 ? "the page" : `all ${pageCount} pages`}
      </button>
    </>
  );
}

// ---------------------------------------------------------------------------

const positions: { position: TitanPdfPageTextPosition; label: string }[] = [
  { position: "bottomCenter", label: "Bottom, centre" },
  { position: "bottomRight", label: "Bottom, right" },
  { position: "bottomLeft", label: "Bottom, left" },
  { position: "topCenter", label: "Top, centre" },
  { position: "topRight", label: "Top, right" },
  { position: "topLeft", label: "Top, left" },
];

const styles = {
  plain: { label: "1", prefix: "", suffix: "" },
  page: { label: "Page 1", prefix: "Page ", suffix: "" },
  dashes: { label: "– 1 –", prefix: "– ", suffix: " –" },
} as const;
type Style = keyof typeof styles;

/** Small, dark and clear of the page's edge: where printed page numbers sit. */
const NUMBER_SIZE = 10;
const NUMBER_MARGIN = 28;
const NUMBER_COLOR = "#333333";

export function PageNumbersPanel({ engine, documentId, pageCount, onEdited, onError }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [position, setPosition] = useState<TitanPdfPageTextPosition>("bottomCenter");
  const [style, setStyle] = useState<Style>("plain");
  const [start, setStart] = useState("1");
  const [header, setHeader] = useState("");
  const [footer, setFooter] = useState("");
  const [done, setDone] = useState<string | null>(null);

  const first = Number.parseInt(start, 10);
  const startValid = Number.isInteger(first) && first >= 0 && String(first) === start.trim();
  const shared = { pageIndices: every(pageCount), fontName: null, fontSize: NUMBER_SIZE, color: colorOf(NUMBER_COLOR), opacity: 1, margin: NUMBER_MARGIN };

  const number = guard(async () => {
    const added = await run(() =>
      engine.addPdfPageNumbers(documentId, {
        ...shared,
        startNumber: first,
        prefix: styles[style].prefix,
        suffix: styles[style].suffix,
        zeroPad: 0,
        position,
      }),
    );
    if (!added) return;
    onEdited();
    setDone(`${pages(pageCount)} numbered from ${first}.`);
  });

  const addText = guard(async () => {
    const row = (text: string) => ({ left: null, center: text.trim() === "" ? null : text.trim(), right: null });
    const added = await run(() => engine.addPdfHeadersAndFooters(documentId, { ...shared, header: row(header), footer: row(footer) }));
    if (!added) return;
    onEdited();
    setDone(`The header and footer are on ${pages(pageCount)}.`);
  });

  if (done) {
    return (
      <DoneCard
        title="Added"
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            Add more
          </button>
        }
      >
        {done} Undo takes it off. Save to keep it.
      </DoneCard>
    );
  }

  return (
    <>
      <div className="options" role="group" aria-label="Where">
        {positions.map((entry) => (
          <Choice key={entry.position} label={entry.label} chosen={position === entry.position} onChoose={() => setPosition(entry.position)} />
        ))}
      </div>
      <div className="options" role="group" aria-label="How they read">
        {(Object.keys(styles) as Style[]).map((key) => (
          <Choice key={key} label={styles[key].label} chosen={style === key} onChoose={() => setStyle(key)} />
        ))}
      </div>
      <label className="field-block">
        <span className="control-label">Start at</span>
        <input className="field" inputMode="numeric" value={start} aria-invalid={!startValid} onChange={(event) => setStart(event.target.value)} />
        {!startValid && <span className="field-error">A whole number, such as 1.</span>}
      </label>
      <button type="button" className="btn btn-primary btn-block" disabled={!startValid} onClick={number}>
        Number {pageCount === 1 ? "the page" : `all ${pageCount} pages`}
      </button>

      <h6 className="eyebrow">Header and footer</h6>
      <p className="side-note">Centred on every page. {"{page}"} and {"{pages}"} become the page number and the count.</p>
      <label className="field-block">
        <span className="control-label">Header</span>
        <input className="field" value={header} placeholder="Company name" onChange={(event) => setHeader(event.target.value)} />
      </label>
      <label className="field-block">
        <span className="control-label">Footer</span>
        <input className="field" value={footer} placeholder="Page {page} of {pages}" onChange={(event) => setFooter(event.target.value)} />
      </label>
      <button type="button" className="btn btn-secondary btn-block" disabled={header.trim() === "" && footer.trim() === ""} onClick={addText}>
        Add the header and footer
      </button>
    </>
  );
}
