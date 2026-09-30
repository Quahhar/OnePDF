/**
 * Which recognizers a reader needs, from the languages their browser says
 * they read and the scripts each recognizer's characters belong to.
 */

/**
 * ISO 15924 codes that stand for several scripts written together. Recognizer
 * character sets are counted by single scripts, so these are taken apart.
 */
const COMBINED_SCRIPTS: Readonly<Record<string, readonly string[]>> = {
  Hanb: ["Hani", "Bopo"],
  Hans: ["Hani"],
  Hant: ["Hani"],
  Hrkt: ["Hira", "Kana"],
  Jpan: ["Hani", "Hira", "Kana"],
  Kore: ["Hang", "Hani"],
};

/** The single scripts `languages` (BCP 47 tags) are written in, in order. */
export function scriptsOf(languages: readonly string[]): string[] {
  const scripts: string[] = [];
  for (const tag of languages) {
    let script: string | undefined;
    try {
      script = new Intl.Locale(tag).maximize().script;
    } catch {
      continue;
    }
    if (!script) continue;
    for (const single of COMBINED_SCRIPTS[script] ?? [script]) {
      if (!scripts.includes(single)) scripts.push(single);
    }
  }
  return scripts;
}

export interface RecognizerScripts {
  id: string;
  scripts: Record<string, number>;
}

/**
 * The recognizers to read with: `primary` first, then, for each script in
 * `needed` that `primary` has no characters of: the available recognizer
 * that has the most.
 */
export function chooseRecognizers(available: readonly RecognizerScripts[], primary: string, needed: readonly string[]): string[] {
  const chosen = [primary];
  const covers = (id: string, script: string) => (available.find((entry) => entry.id === id)?.scripts[script] ?? 0) > 0;
  for (const script of needed) {
    if (chosen.some((id) => covers(id, script))) continue;
    let best: RecognizerScripts | undefined;
    for (const entry of available) {
      const count = entry.scripts[script] ?? 0;
      if (count > 0 && count > (best?.scripts[script] ?? 0)) best = entry;
    }
    if (best && !chosen.includes(best.id)) chosen.push(best.id);
  }
  return chosen;
}
