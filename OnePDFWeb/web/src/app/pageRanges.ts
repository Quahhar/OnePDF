import { t, tn } from "../i18n";
/**
 * Pages written the way people write them, "1-3, 5, 8-", read into
 * zero-based page indices, in the order written, each once.
 *
 * An open end runs to the last page ("8-") or from the first ("-3"). A range
 * written backwards ("5-2") is read as the same pages forwards, since nobody
 * means an empty range by it. Anything else is refused with a sentence saying
 * what was wrong, because "invalid input" under a text box helps no one.
 */
export function parsePageRanges(written: string, pageCount: number): { pages: number[] } | { error: string } {
  const pages: number[] = [];
  const seen = new Set<number>();
  const add = (page: number) => {
    if (!seen.has(page)) {
      seen.add(page);
      pages.push(page);
    }
  };
  const parts = written
    .split(/[,;]/)
    .map((part) => part.trim())
    .filter((part) => part !== "");
  if (parts.length === 0) return { error: t("Type the pages to keep, for example 1-3, 5.") };
  for (const part of parts) {
    const range = /^(\d*)\s*[-–—]\s*(\d*)$/.exec(part);
    const single = /^\d+$/.exec(part);
    if (single) {
      const page = Number(part);
      if (page < 1 || page > pageCount) return { error: t("There is no page {page}: this file has {count}.", { page, count: pageCount }) };
      add(page - 1);
    } else if (range && (range[1] !== "" || range[2] !== "")) {
      let from = range[1] === "" ? 1 : Number(range[1]);
      let to = range[2] === "" ? pageCount : Number(range[2]);
      if (from > to) [from, to] = [to, from];
      if (from < 1 || to > pageCount) {
        return { error: tn("{part} reaches past the file's {n} page.", "{part} reaches past the file's {n} pages.", pageCount, { part }) };
      }
      for (let page = from; page <= to; page++) add(page - 1);
    } else {
      return { error: t("“{part}” is not a page or a range of pages.", { part }) };
    }
  }
  return { pages };
}
