/**
 * The side panel's pages that put something on every page: a watermark, page
 * numbers, a header and a footer. Each is one engine edit on the open
 * document, undone like any other.
 */

import { useState } from "react";

import type { TitanPdfPageTextPosition } from "../engine/generated/api";
import { msg, t, tn } from "../i18n";
import { Icon } from "./icons";
import { colorOf } from "./palette";
import { Choice, DoneCard, pickFiles, Section, useGuard, useRun, type PanelProps } from "./panelKit";

const every = (pageCount: number) => Array.from({ length: pageCount }, (_, index) => index);

const pages = (count: number) => tn("{n} page", "{n} pages", count);

// ---------------------------------------------------------------------------

const strengths = {
  faint: { label: msg("Faint"), detail: msg("Barely there behind the text"), opacity: 0.12 },
  light: { label: msg("Light"), detail: msg("Easy to read through"), opacity: 0.25 },
  strong: { label: msg("Strong"), detail: msg("Hard to miss"), opacity: 0.5 },
} as const;
type Strength = keyof typeof strengths;

const angles = {
  diagonal: { label: msg("Across"), detail: msg("Corner to corner"), degrees: 45 },
  flat: { label: msg("Level"), detail: msg("Straight across the middle"), degrees: 0 },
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
    setDone(t("{what} is across {pages}.", { what: kind === "words" ? `“${words.trim()}”` : (picture?.name ?? ""), pages: pages(pageCount) }));
  });

  if (done) {
    return (
      <DoneCard
        title={t("Watermark added")}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Add another")}
          </button>
        }
      >
        {t("Save to keep it.")}
      </DoneCard>
    );
  }

  const ready = kind === "words" ? words.trim() !== "" : picture !== null;
  return (
    <>
      <Section title={t("Watermark of")}>
        <div className="options options-tiles" role="group" aria-label={t("Watermark of")}>
          <Choice
            label={t("Words")}
            detail={t("CONFIDENTIAL, DRAFT, your name")}
            icon={<Icon name="text" size={20} />}
            chosen={kind === "words"}
            onChoose={() => setKind("words")}
          />
          <Choice
            label={t("Picture")}
            detail={t("A logo, a PNG or JPEG")}
            icon={<Icon name="image" size={20} />}
            chosen={kind === "picture"}
            onChoose={() => setKind("picture")}
          />
        </div>
        {kind === "words" ? (
          <label className="field-block">
            <span className="control-label">{t("Words")}</span>
            <input className="field" value={words} placeholder={t("CONFIDENTIAL")} onChange={(event) => setWords(event.target.value)} />
          </label>
        ) : (
          <button type="button" className="btn btn-secondary btn-block" onClick={choosePicture}>
            <Icon name="upload" size={16} />
            {picture ? t("Picture: {name}", { name: picture.name }) : t("Choose a picture…")}
          </button>
        )}
      </Section>
      <Section title={t("Strength")}>
        <div className="options" role="group" aria-label={t("How strong")}>
          {(Object.keys(strengths) as Strength[]).map((key) => (
            <Choice key={key} label={t(strengths[key].label)} detail={t(strengths[key].detail)} chosen={strength === key} onChoose={() => setStrength(key)} />
          ))}
        </div>
      </Section>
      <Section title={t("Direction")}>
        <div className="options options-tiles" role="group" aria-label={t("Which way")}>
          {(Object.keys(angles) as Angle[]).map((key) => (
            <Choice
              key={key}
              label={t(angles[key].label)}
              detail={t(angles[key].detail)}
              icon={<AngleGlyph degrees={angles[key].degrees} />}
              chosen={angle === key}
              onChoose={() => setAngle(key)}
            />
          ))}
        </div>
      </Section>
      <div className="side-actions">
        <button type="button" className="btn btn-primary" disabled={!ready} onClick={apply}>
          <Icon name="droplet" size={16} />
          {pageCount === 1 ? t("Put it on the page") : t("Put it on all {n} pages", { n: pageCount })}
        </button>
      </div>
    </>
  );
}

/** A page with a line of words across it at the angle the watermark takes. */
function AngleGlyph({ degrees }: { degrees: number }) {
  return (
    <svg width="22" height="26" viewBox="0 0 22 26" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
      <rect x="2" y="1.5" width="18" height="23" rx="2.5" />
      <line x1="6" y1="13" x2="16" y2="13" strokeWidth="2.6" transform={`rotate(${-degrees} 11 13)`} />
    </svg>
  );
}

// ---------------------------------------------------------------------------

/** Where the numbers go, in the order they sit on a page: the top row, then the bottom. */
const positions: { position: TitanPdfPageTextPosition; label: string }[] = [
  { position: "topLeft", label: msg("Top, left") },
  { position: "topCenter", label: msg("Top, centre") },
  { position: "topRight", label: msg("Top, right") },
  { position: "bottomLeft", label: msg("Bottom, left") },
  { position: "bottomCenter", label: msg("Bottom, centre") },
  { position: "bottomRight", label: msg("Bottom, right") },
];

/** A page with a mark where its number will go. */
function PositionGlyph({ position }: { position: TitanPdfPageTextPosition }) {
  const x = position.endsWith("Left") ? 6 : position.endsWith("Right") ? 12 : 9;
  const y = position.startsWith("top") ? 5 : 21;
  return (
    <svg width="22" height="26" viewBox="0 0 22 26" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
      <rect x="2" y="1.5" width="18" height="23" rx="2.5" />
      <line x1={x} y1={y} x2={x + 4} y2={y} strokeWidth="2.6" />
    </svg>
  );
}

type Style = "plain" | "page" | "dashes";

/**
 * How the numbers read, and the words written round each number: "Page 1"
 * in the language in use, which is the language the numbers are written in.
 */
const numberStyles = (): Record<Style, { label: string; prefix: string; suffix: string }> => {
  const [before = "", after = ""] = t("Page {n}").split("{n}");
  return {
    plain: { label: "1", prefix: "", suffix: "" },
    page: { label: `${before}1${after}`, prefix: before, suffix: after },
    dashes: { label: "– 1 –", prefix: "– ", suffix: " –" },
  };
};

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
  const styles = numberStyles();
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
    setDone(t("{pages} numbered from {first}.", { pages: pages(pageCount), first }));
  });

  const addText = guard(async () => {
    const row = (text: string) => ({ left: null, center: text.trim() === "" ? null : text.trim(), right: null });
    const added = await run(() => engine.addPdfHeadersAndFooters(documentId, { ...shared, header: row(header), footer: row(footer) }));
    if (!added) return;
    onEdited();
    setDone(t("The header and footer are on {pages}.", { pages: pages(pageCount) }));
  });

  if (done) {
    return (
      <DoneCard
        title={t("Added")}
        actions={
          <button type="button" className="btn btn-secondary" onClick={() => setDone(null)}>
            {t("Add more")}
          </button>
        }
      >
        {t("Save to keep it.")}
      </DoneCard>
    );
  }

  return (
    <>
      <Section>
        <span className="control-label">{t("Position")}</span>
        <div className="options options-tiles options-3" role="group" aria-label={t("Where")}>
          {positions.map((entry) => (
            <Choice
              key={entry.position}
              label={t(entry.label)}
              icon={<PositionGlyph position={entry.position} />}
              chosen={position === entry.position}
              onChoose={() => setPosition(entry.position)}
            />
          ))}
        </div>
        <span className="control-label">{t("Style")}</span>
        <div className="options options-tiles options-3" role="group" aria-label={t("How they read")}>
          {(Object.keys(styles) as Style[]).map((key) => (
            <Choice key={key} label={styles[key].label} chosen={style === key} onChoose={() => setStyle(key)} />
          ))}
        </div>
        <label className="field-block">
          <span className="control-label">{t("Start at")}</span>
          <input className="field" inputMode="numeric" value={start} aria-invalid={!startValid} onChange={(event) => setStart(event.target.value)} />
          {!startValid && <span className="field-error">{t("A whole number, such as 1.")}</span>}
        </label>
        <button type="button" className="btn btn-primary btn-block" disabled={!startValid} onClick={number}>
          <Icon name="hash" size={16} />
          {pageCount === 1 ? t("Number the page") : t("Number all {n} pages", { n: pageCount })}
        </button>
      </Section>

      <Section title={t("Header and footer")}>
        <label className="field-block">
          <span className="control-label">{t("Header")}</span>
          <input className="field" value={header} placeholder={t("Company name")} onChange={(event) => setHeader(event.target.value)} />
        </label>
        <label className="field-block">
          <span className="control-label">{t("Footer")}</span>
          <input
            className="field"
            value={footer}
            placeholder={t("Page {page} of {pages}")}
            title={t("{page} and {pages} become the page number and the count")}
            onChange={(event) => setFooter(event.target.value)}
          />
        </label>
        <button type="button" className="btn btn-secondary btn-block" disabled={header.trim() === "" && footer.trim() === ""} onClick={addText}>
          {t("Add the header and footer")}
        </button>
      </Section>
    </>
  );
}
