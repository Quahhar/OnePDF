/**
 * The public site's facts, in one place: where it lives, what it is called,
 * and whether its pages may call it free.
 */

export const site = {
  name: "OnePDF",
  /** The canonical origin every page, link and sitemap entry is built on. */
  origin: "https://onepdf.tensoractivity.com",
  /**
   * Whether the pages say "free". It goes into titles, descriptions and the
   * structured data search engines show, so it is a promise: switch it off
   * the day any tool on this site costs money, and every page follows.
   */
  free: true,
  language: "en",
  locale: "en_US",
  /** The browser chrome and the install icon's background. */
  themeColor: "#b0522a",
  backgroundColor: "#faf6ef",
  /** One sentence about the whole product, for the home page and the manifest. */
  summary:
    "Edit, convert, merge, compress, sign and protect PDFs in your browser. Your files are opened on your own device and never uploaded.",
  /** Who makes OnePDF, named and linked in every page's footer. */
  company: {
    name: "TensorActivity",
    url: "https://tensoractivity.com",
    linkedIn: "https://www.linkedin.com/company/tensoractivity",
  },
} as const;

/**
 * Text with price wording that follows {@link site.free}: `[[…]]` is kept
 * when the site is free and dropped when it is not, and any spacing or
 * punctuation left doubled by the drop is tidied.
 *
 * `"Merge PDF Files[[ Free]] | OnePDF"` → `"Merge PDF Files Free | OnePDF"`,
 * or `"Merge PDF Files | OnePDF"`.
 */
export function priced(text: string): string {
  const out = text.replace(/\[\[(.*?)\]\]/g, (_, inner: string) => (site.free ? inner : ""));
  return out
    .replace(/\s{2,}/g, " ")
    .replace(/\s+([,.;:!?|–—])/g, (match, mark: string) => (mark === "|" || mark === "–" || mark === "—" ? match : mark))
    .replace(/([–—|])\s*([–—|])/g, "$2")
    .trim();
}

/** An absolute URL on this site. */
export function absolute(path: string): string {
  return path === "/" ? `${site.origin}/` : `${site.origin}${path}`;
}
