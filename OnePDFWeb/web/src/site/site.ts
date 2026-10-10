/**
 * The public site's facts, in one place: where it lives, what it is called,
 * and whether its pages may call it free.
 */

export const site = {
  name: "OnePDF",
  /**
   * The canonical origin every page, link and sitemap entry is built on. Set
   * when building for somewhere else: `ONEPDF_ORIGIN=https://tensoractivity.com`
   * with `ONEPDF_BASE=/onepdf/` publishes it in that site's folder.
   */
  origin: (import.meta.env.ONEPDF_ORIGIN as string | undefined) || "https://onepdf.tensoractivity.com",
  /**
   * Whether each page's picture for link previews is published, in og/
   * (`npm run share-images` draws them into public/og/). Without them, a
   * shared link shows the app's icon rather than a picture that is not there.
   */
  shareImages: true,
  /**
   * Whether a tool's page shows, below its button and steps, what the page
   * data holds besides: how the tool works, its features, its questions and
   * answers, and the tools to try next. These are the words search engines
   * rank a page by. The owner asked for short pages on 2026-10-01 and for
   * these on 2026-10-08, kept below the button so the tool still comes
   * first. `ONEPDF_SEO_TOOL_EXTRAS=0` builds the short pages. The questions
   * stay marked up as an FAQ on /faq only, where they all are.
   */
  toolPageExtras: import.meta.env.ONEPDF_SEO_TOOL_EXTRAS !== "0",
  /**
   * The IndexNow key (indexnow.org): the build publishes it as `<key>.txt`
   * beside the pages, which proves to Bing, Yandex and the others that a
   * list of changed pages sent by `npm run indexnow` comes from this site.
   * Not a secret: anyone can read the file.
   */
  indexNowKey: "9bcaaed698e80a37952e547dcd133d3b",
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
