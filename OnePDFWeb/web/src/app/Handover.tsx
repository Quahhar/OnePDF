import { useEffect, useState } from "react";

import { t } from "../i18n";
import { Dialog } from "./Dialog";
import { Icon } from "./icons";
import { sizeOf } from "./library";

/** A file to hand over: its name, its bytes, and its type. */
export interface Offered {
  name: string;
  data: Uint8Array | ArrayBuffer;
  type: string;
}

interface Request {
  files: File[];
  settle: (kept: boolean) => void;
}

let host: ((request: Request) => void) | null = null;

/**
 * Whether files go to the person through the share sheet, from a tap of their
 * own, rather than as a download started by the code.
 *
 * On a phone, a download or the share sheet has to come straight from a tap.
 * The tap on Save is spent by the time the file has been written, so iOS
 * drops the download without a word, and the file is never saved. The share
 * sheet is also how a phone saves a file anywhere: to Files, Drive, Mail.
 */
export function handsOver(files: File[]): boolean {
  return (
    host !== null &&
    window.matchMedia("(hover: none) and (pointer: coarse)").matches &&
    typeof navigator.share === "function" &&
    (navigator.canShare?.({ files }) ?? false)
  );
}

export const asFiles = (offered: Offered[]): File[] =>
  offered.map((file) => new File([file.data as BlobPart], file.name, { type: file.type }));

/**
 * Ask the person to take the files, with a button of their own to tap.
 * Resolves true once they were shared or downloaded, false if put aside.
 */
export function offer(files: File[]): Promise<boolean> {
  return new Promise((settle) => {
    if (!host) settle(false);
    else host({ files, settle });
  });
}

/** Start a download of each file: what a computer does with a file it is handed. */
export function downloadFiles(files: File[]) {
  for (const file of files) {
    const url = URL.createObjectURL(file);
    const anchor = Object.assign(document.createElement("a"), { href: url, download: file.name });
    anchor.click();
    // Revoked later, not at once: the download reads the URL after this returns.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
}

/** The one place files are handed over on a phone; mounted once, by the app. */
export function HandoverHost() {
  const [request, setRequest] = useState<Request | null>(null);
  useEffect(() => {
    host = (next) => setRequest(next);
    return () => {
      host = null;
    };
  }, []);
  if (!request) return null;

  const settle = (kept: boolean) => {
    request.settle(kept);
    setRequest(null);
  };
  const share = async () => {
    try {
      await navigator.share({ files: request.files });
      settle(true);
    } catch (error) {
      // Closing the share sheet is not an answer: the files are still here.
      if (error instanceof DOMException && error.name === "AbortError") return;
      downloadFiles(request.files);
      settle(true);
    }
  };
  const many = request.files.length > 1;
  return (
    <Dialog
      title={many ? t("{n} files are ready", { n: request.files.length }) : t("Your file is ready")}
      onDismiss={() => settle(false)}
      actions={
        <>
          <button type="button" className="btn btn-secondary" onClick={() => (downloadFiles(request.files), settle(true))}>
            <Icon name="download" size={16} />
            {t("Download")}
          </button>
          <button type="button" className="btn btn-primary" onClick={() => void share()}>
            <Icon name="upload" size={16} />
            {t("Save or share")}
          </button>
        </>
      }
    >
      <ul className="handover-files">
        {request.files.map((file) => (
          <li key={file.name}>
            <Icon name="file" size={16} />
            <span className="handover-name">{file.name}</span>
            <span className="handover-size">{sizeOf(file.size)}</span>
          </li>
        ))}
      </ul>
      <p className="dialog-note">Save {many ? "them" : "it"} to Files, or send {many ? "them" : "it"} to an app.</p>
    </Dialog>
  );
}
