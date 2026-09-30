import { useEffect, useRef, type ReactNode } from "react";

/**
 * A question that has to be answered before anything else: leaving unsaved
 * work, or a file that needs its password. Everything else happens in the
 * side panel: this is kept for the few moments that truly stop the work.
 */
export function Dialog({
  title,
  children,
  actions,
  onDismiss,
}: {
  title: string;
  children: ReactNode;
  actions: ReactNode;
  onDismiss: () => void;
}) {
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // The first field, else the first button, so the keyboard starts inside.
    const first = card.current?.querySelector<HTMLElement>("input, button.btn-primary, button");
    first?.focus();
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") onDismiss();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onDismiss]);
  return (
    <div className="scrim dialog-scrim" onMouseDown={onDismiss}>
      <div
        ref={card}
        className="dialog"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="dialog-title"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <h3 className="dialog-title" id="dialog-title">
          {title}
        </h3>
        <div className="dialog-body">{children}</div>
        <div className="dialog-actions">{actions}</div>
      </div>
    </div>
  );
}
