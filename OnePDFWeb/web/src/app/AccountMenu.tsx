import { useEffect, useId, useRef, useState } from "react";

import { formatNumber, t } from "../i18n";
import { ACCOUNT_PAGE, dismissProblem, signIn, signOut, useAccount, type Account } from "./account";
import { API } from "./api";
import { Icon } from "./icons";
import { deleteAllAccountFiles } from "./library";

/** OnePDF's share of the account's storage, as the server reports it from Base. */
interface Usage {
  used: number;
  allowance: number | null;
}

/**
 * Bytes as Base counts them, in thousands rather than 1024s: the free tier's
 * 50 MB is 50,000,000 bytes, and should read as 50 MB, not 47.7.
 */
export function decimalSize(bytes: number): string {
  const units: [number, string][] = [
    [1e9, "GB"],
    [1e6, "MB"],
    [1e3, "KB"],
  ];
  for (const [size, unit] of units) {
    if (bytes >= size) {
      const value = bytes / size;
      // Up to two decimals, trailing zeros dropped: 1.25 GB, 3.7 KB, 250 MB.
      return `${value < 10 ? formatNumber(value, { maximumFractionDigits: 2 }) : formatNumber(Math.round(value))} ${unit}`;
    }
  }
  return `${bytes} B`;
}

/** The first letter of a name, for the round badge: a whole letter, not half of an emoji or an accent. */
function initialOf(account: Account): string {
  const source = account.givenName || account.name || account.email;
  const [first] = Array.from(new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(source), (part) => part.segment);
  return (first ?? "").toLocaleUpperCase();
}

/**
 * The TensorActivity account, across from the name at the top of the library:
 * "Sign in" when nobody is, a round badge with their initial when somebody is,
 * which opens who it is, a way to their account, and signing out.
 *
 * The page as published knows nobody, so it holds the place empty until the
 * browser has looked: a signed-in visitor never sees "Sign in" flash first.
 */
export function AccountMenu() {
  const account = useAccount();
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const panelId = useId();
  const [usage, setUsage] = useState<Usage | null>(null);

  // Read when the menu opens, so it is current rather than as of page load.
  useEffect(() => {
    if (!open || account.kind !== "signedIn") return;
    let live = true;
    fetch(`${API}usage`, { credentials: "same-origin", cache: "no-store" })
      .then((response) => (response.ok ? (response.json() as Promise<Usage>) : null))
      .then((answer) => live && setUsage(answer))
      .catch(() => live && setUsage(null));
    return () => {
      live = false;
    };
  }, [open, account.kind]);

  // Put away by a click anywhere else, or Escape.
  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      if (box.current && !box.current.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  if (account.kind === "unknown") return <div className="account account-pending" aria-hidden="true" />;

  if (account.kind !== "signedIn") {
    const problem = account.kind === "signedOut" ? account.problem : null;
    return (
      <div className="account" ref={box}>
        <button
          type="button"
          className="btn btn-secondary account-sign-in"
          onClick={() => signIn()}
          disabled={account.kind === "signingIn"}
          aria-busy={account.kind === "signingIn" || undefined}
          title={t("Sign in with your TensorActivity account")}
        >
          {t("Sign in")}
        </button>
        {problem && (
          <div className="account-panel account-problem" role="alert">
            <p>{problem}</p>
            <button type="button" className="icon-button" aria-label={t("Dismiss")} onClick={dismissProblem}>
              <Icon name="close" size={16} />
            </button>
          </div>
        )}
      </div>
    );
  }

  const { name, email } = account.account;
  return (
    <div className="account" ref={box}>
      <button
        type="button"
        className="account-badge"
        aria-expanded={open}
        aria-controls={panelId}
        aria-label={t("Your TensorActivity account: {name}", { name: name || email })}
        title={name && email ? `${name}\n${email}` : name || email}
        onClick={() => setOpen(!open)}
      >
        {initialOf(account.account) || <Icon name="user" size={16} />}
      </button>
      {open && (
        <div className="account-panel" id={panelId}>
          <div className="account-who">
            <span className="account-badge account-badge-large" aria-hidden="true">
              {initialOf(account.account) || <Icon name="user" size={20} />}
            </span>
            <div>
              {name && <p className="account-name">{name}</p>}
              {email && email !== name && <p className="account-email">{email}</p>}
            </div>
          </div>
          {usage && (
            <div className="account-usage">
              <p>
                {usage.allowance === null
                  ? t("{used} used", { used: decimalSize(usage.used) })
                  : t("{used} of {allowance} used", { used: decimalSize(usage.used), allowance: decimalSize(usage.allowance) })}
              </p>
              {usage.allowance !== null && usage.allowance > 0 && (
                <meter min={0} max={usage.allowance} value={Math.min(usage.used, usage.allowance)} high={usage.allowance * 0.9} />
              )}
            </div>
          )}
          {usage && usage.used > 0 && (
            <button
              type="button"
              className="link account-delete-all"
              onClick={() => {
                // A plain confirm: rare, final, and worth the browser's own
                // unmistakable dialog.
                if (!window.confirm(t("Delete all your files from OnePDF? They are deleted from your account on every device. This can’t be undone."))) return;
                void deleteAllAccountFiles().then((done) => {
                  if (done) setUsage({ used: 0, allowance: usage.allowance });
                  else window.alert(t("Your files couldn’t be deleted right now. Nothing was deleted. Please try again."));
                });
              }}
            >
              {t("Delete all my OnePDF files")}
            </button>
          )}
          <a className="btn btn-secondary account-action" href={ACCOUNT_PAGE} target="_blank" rel="noopener">
            <Icon name="external" size={16} />
            {t("Manage your account")}
          </a>
          <button
            type="button"
            className="btn btn-ghost account-action"
            onClick={() => {
              setOpen(false);
              void signOut();
            }}
          >
            <Icon name="signOut" size={16} />
            {t("Sign out")}
          </button>
        </div>
      )}
    </div>
  );
}
