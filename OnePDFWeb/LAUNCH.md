# Getting OnePDF found: the steps only the owner can take

Written 2026-10-08, with the SEO round (`deploy-20261008-seo.sh`). Everything
on the site itself is done in code; what is left here needs your accounts.
Every fact in the drafts below is one the site already states; keep it that
way when you edit them.

## 1. Tell the search engines (once, about 20 minutes)

1. **Google Search Console** (search.google.com/search-console): add a
   *Domain* property for `tensoractivity.com`. It asks for a TXT record in
   the domain's DNS; add it at your DNS provider and press Verify. A Domain
   property covers every address on the domain, including `/onepdf/`.
2. In Search Console, **Sitemaps** → submit
   `https://tensoractivity.com/onepdf/sitemap.xml`.
3. **URL inspection** → paste `https://tensoractivity.com/onepdf/` → Request
   indexing. Do the same for `/onepdf/edit-pdf`, `/onepdf/merge-pdf`,
   `/onepdf/pdf-to-word`, `/onepdf/compress-pdf` and `/onepdf/guides`.
4. **Bing Webmaster Tools** (bing.com/webmasters): choose *Import from Google
   Search Console*; it copies the site and the sitemap. Bing's index also
   feeds DuckDuckGo, Yahoo, Ecosia and ChatGPT's search.
5. After every deploy: `cd OnePDFWeb/web && npm run indexnow` (the first time,
   `npm run indexnow -- --all`). It tells Bing, Yandex and the others which
   pages changed that day.

Check back in Search Console after a week: *Pages* shows what is indexed and
why anything is not; *Performance* shows the searches people found you by.

## 2. Links from other sites

Rankings for "merge pdf" or "pdf to word" are decided mostly by how many
sites link to you. These are the places worth a link, roughly in order.

| Where | What to do |
|---|---|
| Hacker News | "Show HN" post, below. Weekday morning, US Eastern time. Answer every comment. |
| Product Hunt | Launch page, below. Schedule it for a Tuesday–Thursday, 00:01 Pacific. |
| AlternativeTo | Add OnePDF, then suggest it as an alternative on the iLovePDF, Smallpdf, Adobe Acrobat, PDF24 and Sejda pages. Tags: privacy, offline, no-upload. |
| r/rust | The engineering story (link to `/onepdf/how-onepdf-works`). Read the sub's self-promotion rules first. |
| r/privacy, r/degoogle | "A PDF editor that does not upload your files": link to `/onepdf/is-it-safe-to-upload-pdfs-online`, and say plainly you made it. |
| GitHub "awesome" lists | Pull requests to awesome-privacy and awesome-selfhosted-alternatives-style lists that have a PDF section. |
| SaaSHub, Slant, G2, Capterra | Free listings; each is a link and shows up in "alternatives to" searches. |
| The phone app's store listings | Put `https://tensoractivity.com/onepdf/` in the Google Play and App Store listings' website field. |
| tensoractivity.com | The homepage already links to OnePDF; make its link text say what it is ("OnePDF: PDF editor that never uploads your files"). |

## 3. Drafts

### Show HN

**Title:** Show HN: OnePDF – a PDF editor that runs entirely in your browser (Rust + WASM)

**Text:**

> Hi HN. OnePDF is a PDF editor and converter whose engine runs in your
> browser: open a file and it is read, edited and saved on your machine.
> Signed out, nothing is uploaded; load the page, go offline, and it still
> works.
>
> The engine is a Rust library (the same code as our Android app) compiled to
> WebAssembly and run in a worker. A few things I'm happy with:
>
> - It edits the text that's already in a PDF: click a paragraph and retype it
>   in the document's own embedded font. Letters the font lacks fall back to
>   one matching face, downloaded only when needed.
> - Saving appends an incremental update instead of regenerating the file, so
>   things the engine doesn't model (signatures, colour profiles) survive.
>   Redaction is the exception: it rebuilds the file so no earlier revision
>   keeps what you removed.
> - OCR is PaddleOCR's PP-OCRv6 via ONNX Runtime Web (WebGPU on desktop
>   Chrome/Edge, multithreaded WASM elsewhere), with the pre/post-processing
>   in Rust.
> - PDF ↔ Word, Excel and PowerPoint conversion, merge/split/compress, forms,
>   drawn and certificate signatures.
>
> Known gaps: Word headers/footers and Office charts aren't carried into PDFs
> yet, and CJK fallback fonts aren't served. Write-up of how it works:
> https://tensoractivity.com/onepdf/how-onepdf-works
>
> https://tensoractivity.com/onepdf/

### Product Hunt

- **Name:** OnePDF
- **Tagline (60 chars):** Edit, convert and sign PDFs without uploading them
- **Description:** Every everyday PDF tool, running on your own device:
  edit the text already in a PDF, convert to and from Word, Excel and
  PowerPoint, merge, compress, sign, redact and OCR scans in about 50
  languages. Free, no sign-up, works offline once loaded.
- **First comment:** why it was built (the About page's "Why we built it"),
  and the offline test as a challenge to try.
- **Pictures:** `web/public/og/home.jpg`, `edit-pdf.jpg`, `redact-pdf.jpg`,
  plus two screenshots of the editor with a real document.

### Reddit (r/privacy)

**Title:** I made a PDF editor that doesn't upload your files (you can check: it works offline)

> Most "free online PDF" sites upload your file to their servers and delete
> it after an hour or two, by their own policies. For payslips, IDs and
> medical letters I didn't like that, so I built OnePDF, which does the
> work in your browser instead: edit, convert to Word, merge, compress, sign,
> redact. Load it, turn off Wi-Fi, and it still works.
> https://tensoractivity.com/onepdf/
> (Disclosure: I made it. Optional sign-in keeps files in an encrypted
> account; signed out, nothing leaves your device.)
