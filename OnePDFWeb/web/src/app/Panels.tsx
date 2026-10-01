/**
 * The side panel's pages for the whole document: everything that is not
 * drawing on a page.
 *
 * Each page is a list of things the engine can already do, and each control is
 * one engine call. None of them carries PDF knowledge of its own, where a
 * page looks like it is making a decision, it is choosing between engine
 * calls, not deciding what a PDF is.
 *
 * They mirror the phone app's (`app/lib/src/ui/panels/`) deliberately. Two
 * front-ends over one engine should offer the same document editor, and a
 * capability reachable on one and not the other is a bug report waiting to
 * happen.
 *
 * Everything a page needs to ask is asked in the page itself. These used to
 * ask through browser prompts: a title, a password, a bookmark's name each
 * in a grey system box over the document.
 */

import { useCallback, useEffect, useState, type FormEvent } from "react";

import type {
  TitanCertificate,
  TitanPdfBookmark,
  TitanPdfCanvasElement,
  TitanPdfFormField,
  TitanPdfMetadata,
  TitanPdfMetadataEdit,
  TitanPdfSecurityInfo,
  TitanSignatureCheck,
} from "../engine/generated/api";
import type { PanelName } from "./catalog";
import { PageNumbersPanel, WatermarkPanel } from "./DecorationPanels";
import { CompressPanel, ConvertPanel, FindPanel, MergePanel, OcrPanel, SplitPanel } from "./FilePanels";
import { Icon } from "./icons";
import { download, Section, useGuard, useRun, type PanelProps } from "./panelKit";

/** The body of one whole-document page. */
export function PanelBody({ name, ...props }: PanelProps & { name: PanelName }) {
  switch (name) {
    case "pages":
      return <PagesPanel {...props} />;
    case "properties":
      return <PropertiesPanel {...props} />;
    case "comments":
      return <CommentsPanel {...props} />;
    case "forms":
      return <FormsPanel {...props} />;
    case "outline":
      return <OutlinePanel {...props} />;
    case "sign":
      return <SignPanel {...props} />;
    case "protect":
      return <ProtectPanel {...props} />;
    case "compress":
      return <CompressPanel {...props} />;
    case "merge":
      return <MergePanel {...props} />;
    case "split":
      return <SplitPanel {...props} />;
    case "convert":
      return <ConvertPanel {...props} />;
    case "ocr":
      return <OcrPanel {...props} />;
    case "find":
      return <FindPanel {...props} />;
    case "watermark":
      return <WatermarkPanel {...props} />;
    case "pageNumbers":
      return <PageNumbersPanel {...props} />;
    default: {
      // A page named in the catalog with no body here fails to compile, not
      // opens empty, as Watermark and Page numbers once did.
      const unhandled: never = name;
      return unhandled;
    }
  }
}

// ---------------------------------------------------------------------------

function PagesPanel({ engine, documentId, bytes, password, pageCount, pageIndex, onGoToPage, onEdited, onReplaceBytes, onError }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);

  return (
    <>
      <Section title={`Page ${pageIndex + 1} of ${pageCount}`}>
        <div className="action-grid">
          <button type="button" className="action" onClick={() => void run(() => engine.rotatePdfCanvasPage(documentId, pageIndex, -90), onEdited)}>
            <Icon name="rotateLeft" size={18} />
            Rotate left
          </button>
          <button type="button" className="action" onClick={() => void run(() => engine.rotatePdfCanvasPage(documentId, pageIndex, 90), onEdited)}>
            <Icon name="rotate" size={18} />
            Rotate right
          </button>
          <button
            type="button"
            className="action"
            disabled={pageIndex === 0}
            onClick={() =>
              void run(() => engine.reorderPdfCanvasPage(documentId, pageIndex, pageIndex - 1), () => {
                onGoToPage(pageIndex - 1);
                onEdited();
              })
            }
          >
            <Icon name="up" size={18} />
            Move earlier
          </button>
          <button
            type="button"
            className="action"
            disabled={pageIndex + 1 >= pageCount}
            onClick={() =>
              void run(() => engine.reorderPdfCanvasPage(documentId, pageIndex, pageIndex + 1), () => {
                onGoToPage(pageIndex + 1);
                onEdited();
              })
            }
          >
            <Icon name="down" size={18} />
            Move later
          </button>
          <button
            type="button"
            className="action"
            // The new page is the size of the one it follows. Zero was a guess
            // that the engine would read as "same again"; it does not: it
            // refuses anything under a point, so this never inserted a page.
            onClick={guard(async () => {
              const current = await engine.pdfCanvasPage(documentId, pageIndex);
              await run(() => engine.addPdfCanvasPage(documentId, pageIndex + 1, current.width, current.height), onEdited);
            })}
          >
            <Icon name="filePlus" size={18} />
            Blank page after
          </button>
          <button
            type="button"
            className="action"
            onClick={guard(async () => {
              // Bytes-to-bytes: duplication rewrites the whole file, so the
              // document that comes back replaces the open one.
              const source = await bytes();
              const copy = await run(() => engine.duplicatePdfPage(source, pageIndex, pageIndex + 1, password));
              if (copy) await onReplaceBytes(copy, "Page duplicated");
            })}
          >
            <Icon name="copy" size={18} />
            Duplicate
          </button>
          <button
            type="button"
            className="action"
            onClick={guard(async () => {
              const source = await bytes();
              const extracted = await run(() => engine.extractPdfPages(source, [pageIndex]));
              if (extracted) download({ name: `page-${pageIndex + 1}.pdf`, data: extracted, type: "application/pdf" });
            })}
          >
            <Icon name="download" size={18} />
            Save as a file
          </button>
          <button
            type="button"
            className="action action-danger"
            disabled={pageCount <= 1}
            onClick={() => {
              void run(() => engine.deletePdfCanvasPage(documentId, pageIndex), () => {
                if (pageIndex >= pageCount - 1) onGoToPage(Math.max(0, pageCount - 2));
                onEdited();
              });
            }}
          >
            <Icon name="trash" size={18} />
            Delete page
          </button>
        </div>
      </Section>

      <Section title="Whole file">
        <p className="side-note">
          Flattening makes comments and form fields part of the page itself: they look the same, but can no longer be
          edited or filled in. It rewrites the file, so undo starts again after it.
        </p>
        <button
          type="button"
          className="btn btn-secondary btn-block"
          onClick={guard(async () => {
            const source = await bytes();
            const flat = await run(() => engine.flattenPdfDocument(source, password));
            if (flat) await onReplaceBytes(flat.bytes, "Comments and fields flattened into the pages");
          })}
        >
          <Icon name="layers" size={16} />
          Flatten comments and fields
        </button>
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------

const detailFields = [
  ["Title", "title"],
  ["Author", "author"],
  ["Subject", "subject"],
  ["Keywords", "keywords"],
] as const;

function PropertiesPanel({ engine, documentId, bytes, password, version, onEdited, onError }: PanelProps) {
  const run = useRun(onError);
  const [metadata, setMetadata] = useState<TitanPdfMetadata | null>(null);
  const [saved, setSaved] = useState(false);

  const load = useCallback(async () => {
    await run(async () => engine.pdfDocumentMetadata(await bytes(), password), setMetadata);
  }, [engine, bytes, password, run]);

  useEffect(() => {
    void load();
    // Read again after any change, undo included.
  }, [load, version]);

  if (!metadata) return <p className="side-note">Reading…</p>;

  // Only the fields changed are sent; everything else stays absent in the
  // edit, which is what tells the engine to leave it alone.
  //
  // It is an edit of the open document, like any other: it can be undone, the
  // document shows as unsaved, and the next save writes it. Rewriting the
  // file's bytes and reopening them lost the undo history, the unsaved mark
  // and the save location, and turned the person's drawings into page content.
  const save = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const change: TitanPdfMetadataEdit = {
      title: null,
      author: null,
      subject: null,
      keywords: null,
      creator: null,
      producer: null,
      custom: [],
      touchModified: true,
    };
    let any = false;
    for (const [, field] of detailFields) {
      const typed = String(form.get(field) ?? "").trim();
      if (typed !== (metadata[field] ?? "")) {
        change[field] = typed;
        any = true;
      }
    }
    if (!any) return;
    const done = await run(() => engine.setPdfCanvasMetadata(documentId, change));
    if (done !== null) {
      setSaved(true);
      onEdited();
    }
  };

  return (
    <>
      <form className="stack side-section" onSubmit={(event) => void save(event)} onChange={() => setSaved(false)}>
        {detailFields.map(([label, field]) => (
          <label key={`${field}-${metadata[field] ?? ""}`} className="field-block">
            <span className="control-label">{label}</span>
            <input className="field" name={field} defaultValue={metadata[field] ?? ""} placeholder="Not set" />
          </label>
        ))}
        <button type="submit" className="btn btn-primary btn-block">
          {saved ? "Details changed" : "Change details"}
        </button>
      </form>
      <Section title="Recorded in the file">
        <dl className="facts">
          <div>
            <dt>Created</dt>
            <dd>{metadata.created ?? "Not recorded"}</dd>
          </div>
          <div>
            <dt>Modified</dt>
            <dd>{metadata.modified ?? "Not recorded"}</dd>
          </div>
          <div>
            <dt>Produced by</dt>
            <dd>{metadata.producer ?? "Not recorded"}</dd>
          </div>
          {metadata.custom.map((entry) => (
            <div key={entry.key}>
              <dt>{entry.key}</dt>
              <dd>{entry.value}</dd>
            </div>
          ))}
        </dl>
        {metadata.hasXmp && (
          <p className="side-note">
            This document also carries XMP metadata. Readers prefer it, so it is what is shown here, and a change is made
            to both.
          </p>
        )}
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------

function CommentsPanel({ engine, documentId, pageCount, version, onGoToPage, onError, onFound }: PanelProps) {
  const run = useRun(onError);
  // `null` is "still reading", which is not the same as "none". Showing "no
  // comments yet" while the pages are still being walked tells the user
  // something untrue, and on a long document it is what they see for seconds.
  const [marks, setMarks] = useState<{ element: TitanPdfCanvasElement; page: number }[] | null>(null);

  useEffect(() => {
    let current = true;
    void (async () => {
      const found: { element: TitanPdfCanvasElement; page: number }[] = [];
      for (let page = 0; page < pageCount; page += 1) {
        const info = await run(() => engine.pdfCanvasPage(documentId, page));
        if (!info) continue;
        for (const element of info.elements) {
          // Annotations, and drawings.
          //
          // A drawing is not an annotation in a PDF: it goes into the page's
          // own content, but to whoever drew it, it is a mark they made and
          // expect to find here. Listing only annotations meant a page could
          // be covered in pen and the panel still said "no comments yet".
          const drawn = element.kind === "vectorPath" && element.origin === "user";
          if (element.annotationKind !== null || drawn) found.push({ element, page });
        }
      }
      if (current) setMarks(found);
    })();
    return () => {
      current = false;
    };
  }, [engine, documentId, pageCount, run, version]);

  if (marks === null) return <p className="side-note">Reading…</p>;
  if (marks.length === 0) {
    return <p className="side-note">No comments yet. Highlight, Note and the drawing tools add them.</p>;
  }
  return (
    <ul className="list side-section">
      {marks.map(({ element, page }) => (
        <li key={element.id}>
          <button
            type="button"
            className="list-row"
            onClick={() => {
              onGoToPage(page);
              onFound({ pageIndex: page, bounds: element.bounds });
            }}
          >
            <strong>{element.annotationKind ?? "Drawing"}</strong>
            <span>
              {element.text && element.text.length > 0 ? element.text : "No text"} · page {page + 1}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

// ---------------------------------------------------------------------------

function FormsPanel({ engine, documentId, onEdited, onError }: PanelProps) {
  const run = useRun(onError);
  const [fields, setFields] = useState<TitanPdfFormField[] | null>(null);
  const [hasXfa, setHasXfa] = useState(false);

  const load = useCallback(async () => {
    await run(() => engine.pdfFormFields(documentId), setFields);
    await run(() => engine.pdfFormHasXfa(documentId), setHasXfa);
  }, [engine, documentId, run]);

  useEffect(() => {
    void load();
  }, [load]);

  if (!fields) return <p className="side-note">Reading…</p>;
  if (fields.length === 0) return <p className="side-note">This document has no form fields.</p>;

  return (
    <>
      {hasXfa && (
        <p className="callout">
          This form also carries an XFA copy of its fields, as tax and government forms often do. Your answers go in
          the fields every reader shows, and saving drops that older copy so no reader shows the old answers instead.
        </p>
      )}
      <ul className="list form-list side-section">
        {fields.map((field) => (
          <li key={field.id} className="form-field">
            {field.kind === "checkbox" || field.kind === "radio" ? (
              <label className="check">
                <input
                  type="checkbox"
                  checked={(field.value.text ?? "Off") !== "Off"}
                  onChange={(event) => {
                    void run(() => engine.setPdfFormChecked(documentId, field.id, event.target.checked), () => {
                      onEdited();
                      void load();
                    });
                  }}
                />
                <span>{field.alternateName ?? field.name}</span>
              </label>
            ) : (
              <label className="field-block">
                <span className="control-label">{field.alternateName ?? field.name}</span>
                <input
                  className="field"
                  type="text"
                  defaultValue={field.value.text ?? ""}
                  onBlur={(event) => {
                    if (event.target.value === (field.value.text ?? "")) return;
                    void run(() => engine.setPdfFormText(documentId, field.id, event.target.value), () => {
                      onEdited();
                      void load();
                    });
                  }}
                />
              </label>
            )}
          </li>
        ))}
      </ul>
      <button
        type="button"
        className="btn btn-secondary btn-block"
        onClick={() =>
          void run(() => engine.flattenPdfForm(documentId), () => {
            onEdited();
            void load();
          })
        }
      >
        Flatten the form
      </button>
    </>
  );
}

// ---------------------------------------------------------------------------

function OutlinePanel({ engine, documentId, pageIndex, onGoToPage, onEdited, onError }: PanelProps) {
  const run = useRun(onError);
  const [bookmarks, setBookmarks] = useState<TitanPdfBookmark[] | null>(null);
  const [title, setTitle] = useState("");

  const load = useCallback(async () => {
    await run(() => engine.pdfBookmarks(documentId), setBookmarks);
  }, [engine, documentId, run]);

  useEffect(() => {
    void load();
  }, [load]);

  const add = (event: FormEvent) => {
    event.preventDefault();
    const name = title.trim() || `Page ${pageIndex + 1}`;
    void run(
      () =>
        engine.addPdfBookmark(
          documentId,
          null,
          // Last among the top-level bookmarks, which is where one made from
          // the page you are on belongs.
          //
          // This counts them. `Number.MAX_SAFE_INTEGER` was the obvious
          // spelling of "last" and is not one: the engine takes a `u32`, so it
          // never fitted and the call always failed before it reached the
          // document.
          (bookmarks ?? []).filter((entry) => entry.parentId === null).length,
          name,
          { url: null, pageIndex, namedDestination: null },
          false,
        ),
      () => {
        setTitle("");
        onEdited();
        void load();
      },
    );
  };

  return (
    <>
      <form className="stack side-section" onSubmit={add}>
        <label className="field-block">
          <span className="control-label">Bookmark page {pageIndex + 1} as</span>
          <input className="field" value={title} onChange={(event) => setTitle(event.target.value)} placeholder={`Page ${pageIndex + 1}`} />
        </label>
        <button type="submit" className="btn btn-primary btn-block">
          <Icon name="bookmark" size={16} />
          Add bookmark
        </button>
      </form>
      {/* What these are, because they read like the page's own headings and
          are not. Deleting one here takes the entry out of the contents, and
          leaves every word of the document where it was, which is exactly
          what someone who deleted "ABOUT ME" and watched the heading stay
          needs told. */}
      <Section title="In this document">
        <p className="side-note">
          Bookmarks are a table of contents: each one jumps to a place in the document. Deleting one removes the entry, not
          the text it points at. To change the words, click them on the page.
        </p>
        {!bookmarks ? (
          <p className="side-note">Reading…</p>
        ) : bookmarks.length === 0 ? (
          <p className="side-note">This document has no bookmarks.</p>
        ) : (
          <ul className="list">
            {bookmarks.map((bookmark) => (
              <li key={bookmark.id} className="list-item">
                <button
                  type="button"
                  className="list-row"
                  onClick={() => {
                    const page = bookmark.target?.pageIndex;
                    if (page !== undefined && page !== null) onGoToPage(page);
                  }}
                >
                  <strong>{bookmark.title}</strong>
                  {bookmark.target?.pageIndex != null && <span>Page {bookmark.target.pageIndex + 1}</span>}
                </button>
                <button
                  type="button"
                  className="icon-button"
                  aria-label={`Delete ${bookmark.title}`}
                  onClick={() =>
                    void run(() => engine.deletePdfBookmark(documentId, bookmark.id), () => {
                      onEdited();
                      void load();
                    })
                  }
                >
                  <Icon name="close" size={16} />
                </button>
              </li>
            ))}
          </ul>
        )}
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------

interface Identity {
  pkcs12: Uint8Array;
  password: string;
  certificate: TitanCertificate;
}

function SignPanel({ engine, bytes, password, version, onReplaceBytes, onError, onOpen }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [checks, setChecks] = useState<TitanSignatureCheck[] | null>(null);
  const [identity, setIdentity] = useState<Identity | null>(null);
  const [certificateFile, setCertificateFile] = useState<File | null>(null);
  const [reason, setReason] = useState("");

  const load = useCallback(async () => {
    await run(async () => engine.verifyPdfDocumentSignatures(await bytes(), password), setChecks);
  }, [engine, bytes, password, run]);

  useEffect(() => {
    void load();
  }, [load, version]);

  const openIdentity = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!certificateFile) return;
    const passphrase = String(new FormData(event.currentTarget).get("passphrase") ?? "");
    const pkcs12 = new Uint8Array(await certificateFile.arrayBuffer());
    const certificate = await run(() => engine.readPdfSigningIdentity(pkcs12, passphrase));
    if (certificate) setIdentity({ pkcs12, password: passphrase, certificate });
  };

  const createIdentity = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const name = String(form.get("name") ?? "").trim();
    const passphrase = String(form.get("passphrase") ?? "");
    if (name === "" || passphrase === "") return;
    const made = await run(() =>
      engine.generatePdfSigningIdentity(
        { commonName: name, organization: null, organizationalUnit: null, country: null, email: null },
        3650,
        passphrase,
      ),
    );
    if (!made) return;
    setIdentity({ pkcs12: made.pkcs12, password: passphrase, certificate: made.certificate });
    // The private key exists nowhere else: hand the file over immediately.
    download({ name: `${name.replace(/[^A-Za-z0-9 ]/g, "") || "identity"}.p12`, data: made.pkcs12, type: "application/x-pkcs12" });
  };

  const sign = async (certify: boolean) => {
    if (!identity) return;
    const why = reason.trim();
    const signed = await run(async () =>
      engine.signPdfDocument(await bytes(), password, identity.pkcs12, identity.password, {
        reason: why === "" ? null : why,
        location: null,
        contactInfo: null,
        name: null,
        signingTime: null,
        fieldName: null,
        appearance: null,
        certification: certify ? "formFillingAndSignatures" : null,
      } as never),
    );
    if (signed) {
      await onReplaceBytes(signed, certify ? "Document certified" : "Document signed");
      await load();
    }
  };

  return (
    <>
      <div className="callout callout-row">
        <Icon name="pen" size={18} />
        <p>
          Signing by hand? Draw your signature with{" "}
          <button type="button" className="link" onClick={() => onOpen({ kind: "tool", tool: "ink" })}>
            Freehand
          </button>{" "}
          or place a picture of it with{" "}
          <button type="button" className="link" onClick={() => onOpen({ kind: "tool", tool: "image" })}>
            Image
          </button>
          . This page signs with a certificate, which readers can check.
        </p>
      </div>

      <Section title="Signatures on this document">
        {!checks ? (
          <p className="side-note">Checking…</p>
        ) : checks.length === 0 ? (
          <p className="side-note">Not signed.</p>
        ) : (
          <ul className="list signatures">
            {checks.map((check, index) => (
              <li key={check.fieldName ?? index}>
                <strong>{check.name ?? check.fieldName ?? "Signature"}</strong>
                <span>{check.summary}</span>
                {/* Three separate findings, because they are three separate claims. */}
                <ul>
                  <li>{check.digestMatches ? "✓" : "✗"} The signed bytes are unchanged</li>
                  <li>{check.signatureValid ? "✓" : "✗"} The signature matches its certificate</li>
                  <li>{check.coversWholeDocument ? "✓" : "✗"} It covers the whole document as it is now</li>
                </ul>
                {check.chain[0] && (
                  <span className="fingerprint">
                    {check.chain[0].subject}
                    <br />
                    {check.chain[0].fingerprint.replace(/(..)(?=.)/g, "$1:")}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section title="Sign with">
        {!identity ? (
          <>
            <form className="stack sub-card" onSubmit={(event) => guard(() => openIdentity(event))()}>
              <strong>A certificate you have</strong>
              <label className="file-field">
                <input type="file" accept=".p12,.pfx" onChange={(event) => setCertificateFile(event.target.files?.[0] ?? null)} />
                <span className="btn btn-secondary">
                  <Icon name="upload" size={16} />
                  {certificateFile ? certificateFile.name : "Choose .p12 or .pfx"}
                </span>
              </label>
              <label className="field-block">
                <span className="control-label">Its password</span>
                <input className="field" name="passphrase" type="password" autoComplete="off" />
              </label>
              <button type="submit" className="btn btn-primary btn-block" disabled={!certificateFile}>
                Use this certificate
              </button>
            </form>
            <form className="stack sub-card" onSubmit={(event) => guard(() => createIdentity(event))()}>
              <strong>A new identity</strong>
              <label className="field-block">
                <span className="control-label">Your name, as the signature should show it</span>
                <input className="field" name="name" autoComplete="name" required />
              </label>
              <label className="field-block">
                <span className="control-label">A password to protect it</span>
                <input className="field" name="passphrase" type="password" autoComplete="new-password" required />
              </label>
              <button type="submit" className="btn btn-secondary btn-block">
                Create and download it
              </button>
            </form>
          </>
        ) : (
          <div className="stack">
            <p className="picked identity">
              <Icon name="signature" size={18} />
              <span>
                {identity.certificate.subject}
                <br />
                {identity.certificate.selfSigned
                  ? "Self-signed: readers will not confirm who signed."
                  : `Issued by ${identity.certificate.issuer}`}
              </span>
            </p>
            <label className="field-block">
              <span className="control-label">Reason (optional)</span>
              <input className="field" value={reason} onChange={(event) => setReason(event.target.value)} placeholder="I approve this document" />
            </label>
            <button type="button" className="btn btn-primary btn-block" onClick={() => void sign(false)}>
              Sign
            </button>
            <div className="button-grid">
              <button type="button" className="btn btn-secondary" disabled={(checks?.length ?? 0) > 0} onClick={() => void sign(true)}>
                Certify
              </button>
              <button type="button" className="btn btn-secondary" onClick={() => setIdentity(null)}>
                Use another
              </button>
            </div>
          </div>
        )}
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------

/**
 * Every permission granted: the password is for opening the file, not for
 * limiting what a reader may do. That is also what lets one password both open
 * the file and take its protection off again (`src/codec/pdf/security.rs`).
 */
const EVERYTHING_ALLOWED = {
  printLowQuality: true,
  modify: true,
  copy: true,
  annotate: true,
  fillForms: true,
  accessibility: true,
  assemble: true,
  printHighQuality: true,
};

/**
 * One password, typed twice so a slip of the finger cannot lock the file for
 * good. It opens the file, and it is what changes or removes the protection
 * later.
 */
function ProtectPanel({ engine, bytes, password, version, onReplaceBytes, onError }: PanelProps) {
  const run = useRun(onError);
  const guard = useGuard(onError);
  const [security, setSecurity] = useState<TitanPdfSecurityInfo | null>(null);
  const [chosen, setChosen] = useState("");
  const [again, setAgain] = useState("");
  /**
   * A file locked elsewhere can have two passwords: one that only opens it,
   * and one that controls it. Opened with the first, the second is needed to
   * change anything.
   */
  const [controlling, setControlling] = useState("");

  useEffect(() => {
    void run(async () => engine.pdfSecurityInfo(await bytes(), password), setSecurity);
  }, [engine, bytes, password, run, version]);

  const encrypted = security?.encrypted ?? false;
  const needsControlling = encrypted && security?.authentication === "user";
  const current = needsControlling ? controlling : password;

  const write = (next: string | null) =>
    guard(async () => {
      const written = await run(async () => engine.setPdfSecurity(await bytes(), current, next, null, EVERYTHING_ALLOWED, false));
      if (!written) return;
      setChosen("");
      setAgain("");
      setControlling("");
      await onReplaceBytes(written, next === null ? "Password removed" : "Password set", next);
    });

  const mismatch = again !== "" && again !== chosen;
  const ready = chosen !== "" && chosen === again && (!needsControlling || controlling !== "");
  return (
    <>
      <p className={encrypted ? "callout callout-row callout-good" : "callout callout-row"}>
        <Icon name={encrypted ? "lock" : "unlock"} size={18} />
        <span>
          {security === null
            ? "Checking…"
            : encrypted
              ? "This document is password protected."
              : "This document is not protected: anyone with the file can open it."}
        </span>
      </p>
      {needsControlling && (
        <label className="field-block">
          <span className="control-label">Its owner password</span>
          <input
            className="field"
            type="password"
            autoComplete="current-password"
            value={controlling}
            onChange={(event) => setControlling(event.target.value)}
          />
          <span className="side-note">
            This file was locked with two passwords, and opened with the one that only opens it. Changing or removing
            the protection needs the other.
          </span>
        </label>
      )}
      <form
        className="stack side-section"
        onSubmit={(event) => {
          event.preventDefault();
          if (ready) write(chosen)();
        }}
      >
        <label className="field-block">
          <span className="control-label">{encrypted ? "New password" : "Password"}</span>
          <input className="field" type="password" autoComplete="new-password" value={chosen} onChange={(event) => setChosen(event.target.value)} />
        </label>
        <label className="field-block">
          <span className="control-label">The same again</span>
          <input
            className="field"
            type="password"
            autoComplete="new-password"
            value={again}
            aria-invalid={mismatch}
            onChange={(event) => setAgain(event.target.value)}
          />
        </label>
        {mismatch && <p className="field-error">The two passwords are not the same.</p>}
        <button type="submit" className="btn btn-primary btn-block" disabled={!ready}>
          <Icon name="lock" size={16} />
          {encrypted ? "Change the password" : "Set the password"}
        </button>
      </form>
      {encrypted && (
        <button type="button" className="btn btn-secondary btn-block" disabled={needsControlling && controlling === ""} onClick={write(null)}>
          <Icon name="unlock" size={16} />
          Remove the password
        </button>
      )}
      <p className="side-note">
        The password applies to the file once it is saved. Keep it somewhere safe: there is no way back into the file
        without it.
      </p>
    </>
  );
}
