/**
 * The colours a mark can be drawn in.
 *
 * The page used to draw every mark in a colour written into its tool: the
 * highlighter was always one yellow and every pen was always one red, with no
 * control anywhere to change either. This is the control's model.
 *
 * The shortlist is the same twelve the phone offers
 * (`app/lib/src/ui/common.dart`), so the two front-ends agree on what is one
 * tap away. The full shelf is generated rather than typed out: a palette
 * written by hand is a palette with gaps in it, and not enough colours to
 * choose from is the complaint that started this. It is generated from hue
 * and lightness here and from Flutter's own swatch table on the phone, so the
 * two offer the same spread rather than byte-identical swatches; the
 * shortlist, which is what anyone reaches for, is identical.
 */

/** The twelve offered without being asked, in the order the phone offers them. */
export const palette: string[] = [
  "#ffeb3b",
  "#ff9800",
  "#f44336",
  "#e91e63",
  "#9c27b0",
  "#3f51b5",
  "#2196f3",
  "#009688",
  "#4caf50",
  "#000000",
  "#757575",
  "#ffffff",
];

/** Hues around the wheel, evenly spaced, starting at red. */
const HUES = 12;

/** How light each step of a hue is, from a tint to a deep shade. */
const LIGHTNESS = [82, 68, 52, 38, 24];

function hex(value: number): string {
  return Math.round(Math.max(0, Math.min(255, value)))
    .toString(16)
    .padStart(2, "0");
}

/** One HSL colour as `#rrggbb`. Saturation is fixed: these are ink, not pastels. */
export function hsl(hue: number, saturation: number, lightness: number): string {
  const s = saturation / 100;
  const l = lightness / 100;
  const chroma = (1 - Math.abs(2 * l - 1)) * s;
  const section = (((hue % 360) + 360) % 360) / 60;
  const second = chroma * (1 - Math.abs((section % 2) - 1));
  const [r, g, b] =
    section < 1
      ? [chroma, second, 0]
      : section < 2
        ? [second, chroma, 0]
        : section < 3
          ? [0, chroma, second]
          : section < 4
            ? [0, second, chroma]
            : section < 5
              ? [second, 0, chroma]
              : [chroma, 0, second];
  const m = l - chroma / 2;
  return `#${hex((r + m) * 255)}${hex((g + m) * 255)}${hex((b + m) * 255)}`;
}

/**
 * Every hue at every lightness, then a row of greys from white to black.
 *
 * Rows are hues so that scanning down a column keeps the same weight of ink,
 * which is how anyone picks "the same colour but darker".
 */
export function colorShelf(): string[][] {
  const rows: string[][] = [];
  for (let index = 0; index < HUES; index++) {
    const hue = (index * 360) / HUES;
    rows.push(LIGHTNESS.map((lightness) => hsl(hue, 72, lightness)));
  }
  rows.push(["#ffffff", "#e0e0e0", "#9e9e9e", "#616161", "#000000"]);
  return rows;
}

/** `#rrggbb` as the engine's colour, whose channels run 0 to 1. */
export function colorOf(css: string): { red: number; green: number; blue: number } {
  const text = css.trim().replace(/^#/, "");
  const full =
    text.length === 3
      ? text
          .split("")
          .map((digit) => digit + digit)
          .join("")
      : text;
  const value = Number.parseInt(full, 16);
  if (full.length !== 6 || Number.isNaN(value)) {
    // Not a colour this can read. Black is the PDF default and the one colour
    // that is never a surprise; inventing a hue would be worse.
    return { red: 0, green: 0, blue: 0 };
  }
  return {
    red: ((value >> 16) & 0xff) / 255,
    green: ((value >> 8) & 0xff) / 255,
    blue: (value & 0xff) / 255,
  };
}
