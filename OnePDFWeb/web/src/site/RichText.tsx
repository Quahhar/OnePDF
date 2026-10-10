/**
 * Running text from the site's words (pages.ts, `Block`): paragraphs and
 * lists, with `[words](slug)` drawn as links and `**words**` as strong.
 */

import type { ReactNode } from "react";

import { hrefOf, type Block } from "./pages";

/** A line of text with its links, and its `**strong**` words. */
export function Inline({ text }: { text: string }) {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const match of text.matchAll(/\[([^\]]+)\]\(([^)\s]+)\)|\*\*([^*]+)\*\*/g)) {
    const [whole, words, target, strong] = match;
    parts.push(text.slice(at, match.index));
    at = match.index + whole.length;
    if (strong !== undefined) {
      parts.push(<strong key={match.index}>{strong}</strong>);
      continue;
    }
    const href = hrefOf(target!);
    parts.push(
      /^https?:/.test(href) ? (
        <a key={match.index} href={href} target="_blank" rel="noopener">
          {words}
        </a>
      ) : (
        <a key={match.index} href={href}>
          {words}
        </a>
      ),
    );
  }
  parts.push(text.slice(at));
  return <>{parts}</>;
}

export function Blocks({ blocks }: { blocks: readonly Block[] }) {
  return (
    <>
      {blocks.map((block, index) => {
        if (typeof block === "string") {
          return (
            <p key={index}>
              <Inline text={block} />
            </p>
          );
        }
        const items = block.list.map((item) => (
          <li key={item}>
            <Inline text={item} />
          </li>
        ));
        return block.ordered ? <ol key={index}>{items}</ol> : <ul key={index}>{items}</ul>;
      })}
    </>
  );
}
