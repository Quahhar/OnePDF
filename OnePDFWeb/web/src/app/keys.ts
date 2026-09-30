import { useEffect, useState } from "react";

const isApple = () => typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.userAgent);

/** The shortcut key's name on this machine: ⌘ on Apple's, Ctrl elsewhere. */
export const modifierKey = isApple() ? "⌘" : "Ctrl";

/**
 * The same, for what a page shows. A published page is written before any
 * machine is known, so it starts as "Ctrl" and becomes ⌘ once the page is
 * running on an Apple device, rather than disagreeing with the HTML it was
 * published as.
 */
export function useModifierKey(): string {
  const [key, setKey] = useState("Ctrl");
  useEffect(() => setKey(modifierKey), []);
  return key;
}

/**
 * Whether a key press belongs to whatever has focus rather than to the app:
 * a field, a menu, or the paragraph being typed in. A shortcut that fired
 * there would take Ctrl+Z from the text it was meant to undo.
 */
export function isTyping(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  return target.closest("input, textarea, select, [contenteditable='true']") !== null;
}
