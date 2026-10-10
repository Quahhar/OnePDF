/**
 * The guides: each answers one question people search for, using OnePDF's
 * tools, and links to them. Listed at /guides, linked from the page of every
 * tool they use, and marked up as articles (head.ts).
 *
 * The same rule as the tool pages: every claim about OnePDF is something the
 * engine does. A claim about another company's service says where it comes
 * from, and is that company's own published word, dated.
 */

import type { ArticlePage, Guide, Section } from "./pages";
import { priced, site } from "./site";

const guide = (page: {
  slug: string;
  aliases?: readonly string[];
  name: string;
  title: string;
  description: string;
  h1: string;
  guide: Guide;
  sections: readonly Section[];
}): ArticlePage => ({
  kind: "article",
  aliases: [],
  ...page,
  title: priced(page.title),
  description: priced(page.description),
});

export const redactGuide = guide({
  slug: "how-to-redact-a-pdf",
  aliases: ["redact-pdf-properly", "how-to-redact-pdf"],
  name: "Redacting a PDF",
  title: "How to Redact a PDF So the Text Is Really Gone | OnePDF",
  description:
    "A black box over text often leaves the words in the file. How real redaction works, how to check a redacted PDF, and how to redact one[[ free]].",
  h1: "How to redact a PDF so the words are really gone",
  guide: {
    published: "2026-10-08",
    summary: "Why a black box over text is not a redaction, where removed words still hide, and how to redact a PDF and check it.",
    tools: ["redact-pdf", "pdf-to-text", "protect-pdf"],
  },
  sections: [
    {
      heading: "Why a black box is not enough",
      paragraphs: [
        "A PDF page is a list of drawing instructions: put these letters here in this font, fill this rectangle there, draw this picture at this size. Drawing a black rectangle over a name adds one more instruction to the end of the list. The instructions that draw the name are still there underneath it, so the name is still in the file.",
        "Anyone who receives that file can select the hidden words and copy them, search for them, or open it in an editor and move the box out of the way. Court filings, government reports and company documents have been published like this, their blacked-out passages readable by anyone who tried.",
        "Real redaction removes what is under the box, and only then draws the box.",
      ],
    },
    {
      heading: "Where else removed words can hide",
      paragraphs: [
        "Covering the text is the best-known way a redaction fails, but not the only one:",
        {
          list: [
            "**Earlier revisions.** Many editors save a change by adding it to the end of the file and leaving the original version intact before it. A redaction saved that way can be undone by reading the earlier revision.",
            "**Pictures.** A scanned page is one image. A box drawn over part of it leaves the whole image underneath.",
            "**Recognised text.** After OCR, a scanned page carries a layer of invisible text over the image. Covering the image does not remove the layer.",
            "**Comments, bookmarks, form fields and the document's properties.** They are stored apart from the page, and can repeat a name or a number you removed from it.",
          ],
        },
      ],
    },
    {
      heading: "How to redact a PDF with OnePDF",
      paragraphs: [
        {
          ordered: true,
          list: [
            "Open [Redact PDF](redact-pdf) and choose your file. It opens in your browser, on your own device.",
            "Drag a box over each name, number, signature or picture you want gone. Every box is listed in the side panel.",
            "Go through the list and take off any box you drew by mistake.",
            "Apply. The text, pictures and drawings under each box are deleted from the page, cut exactly at the box's edge when the box covers only part of them, along with any comment inside it. A black box is drawn where they were.",
            "Save. The file is rebuilt rather than added to, so no earlier revision still holds what you removed.",
          ],
        },
        "A digitally signed PDF changes when it is redacted, so its signature will no longer match. OnePDF asks before redacting a signed file.",
      ],
    },
    {
      heading: "How to check a redacted PDF",
      paragraphs: [
        "Do not trust how it looks. Before you send it, open the saved copy and:",
        {
          list: [
            "Select the area around each redaction, copy it and paste it into a text editor. Nothing you removed should paste.",
            "Search the file for a word you removed, such as a name or an account number. It should not be found.",
            "Convert it with [PDF to Text](pdf-to-text). The text file holds every word the PDF still has as text, in reading order, with no boxes in the way.",
            "Check the comments, bookmarks and the document's properties in your PDF reader for anything you removed from the page.",
          ],
        },
      ],
    },
    {
      heading: "Redact private documents privately",
      paragraphs: [
        "The documents that need redacting are the ones that should not be uploaded anywhere: medical records, legal papers, statements with account numbers. OnePDF redacts in your browser, so signed out the file never leaves your device.",
        "Signed in with a TensorActivity account, a file you open is saved to your account as it is, unredacted, until you save the redacted copy over it. To keep an original out of your account, redact signed out, or choose Keep on this device only for that file.",
        "If the redacted copy should be locked as well, [add a password](protect-pdf) after redacting.",
      ],
    },
  ],
});

export const uploadGuide = guide({
  slug: "is-it-safe-to-upload-pdfs-online",
  aliases: ["are-online-pdf-tools-safe", "pdf-privacy"],
  name: "Uploading PDFs safely",
  title: "Is It Safe to Upload a PDF to an Online Tool? | OnePDF",
  description:
    "What happens to a PDF you upload to an online converter, how long services keep it, and how to tell whether a PDF tool uploads your file at all.",
  h1: "Is it safe to upload a PDF to an online tool?",
  guide: {
    published: "2026-10-08",
    summary: "What happens to a file you upload to an online PDF service, how long the best-known ones say they keep it, and how to tell whether a tool uploads at all.",
    tools: ["edit-pdf", "merge-pdf", "compress-pdf", "pdf-to-word"],
  },
  sections: [
    {
      heading: "What happens when you upload a PDF",
      paragraphs: [
        "Most online PDF tools work the same way. Your browser sends the file to the company's servers, a program there merges, compresses or converts it, and you download the result. For a while, the company holds a copy of your document: the contract, the payslip, the passport scan.",
        "The reputable services say plainly how they look after it: encrypted connections, servers in a named jurisdiction, and copies deleted after a set time. Those promises are worth reading, because they are all you have to go on. Once a file is on someone else's server, you cannot check what happens to it.",
      ],
    },
    {
      heading: "How long the best-known services say they keep files",
      paragraphs: [
        "In their own words, as published in October 2026:",
        {
          list: [
            "Smallpdf says files are removed from its servers an hour after processing, and kept for 14 days when shared or sent for signature, or for as long as you like in its file storage ([Smallpdf](https://smallpdf.com/blog/is-smallpdf-safe)).",
            "iLovePDF says uploaded files are deleted automatically within two hours, with an exception for its signing tool, and that a Delete it now button removes them sooner ([iLovePDF](https://www.ilovepdf.com/blog/delete-file-from-ilovepdf)).",
            "Adobe says files uploaded to Acrobat's online tools are deleted unless you sign in to save them, and that you can delete a file from its servers after downloading it ([Adobe](https://www.adobe.com/acrobat/online/delete-pdf-pages.html)).",
          ],
        },
        "None of these is a reason to panic. They are reasons to think about which documents you upload, and where.",
      ],
    },
    {
      heading: "When not to upload",
      paragraphs: [
        "Some documents are worth keeping off other people's servers whatever the policy: anything with an identity number, bank or card details, medical or legal information, a client's confidential material, or anything your employer's rules say must stay inside the company. For those, use a tool that processes the file on your own device.",
      ],
    },
    {
      heading: "How to tell whether a PDF tool uploads your file",
      paragraphs: [
        "You can check this yourself rather than take anyone's word for it:",
        {
          list: [
            "**The offline test.** Load the tool's page, then turn off Wi-Fi and mobile data. If it still opens, edits and saves your file, the work is happening on your device.",
            "**The network test.** In a computer browser, open the developer tools (F12), choose the Network tab, then use the tool. An upload shows as a request about as large as your file.",
            "**The policy.** A tool that uploads has to say where files go and how long they stay. A tool that does not upload says that instead.",
          ],
        },
      ],
    },
    {
      heading: "How OnePDF handles your files",
      paragraphs: [
        "OnePDF's engine runs inside your browser, so opening, editing, converting, merging, compressing, signing, redacting and text recognition all happen on your device. Signed out, your file is not uploaded to any server, and once OnePDF has loaded, it passes the offline test.",
        "Signing in is optional. With a TensorActivity account, the files you open are also saved to your account, encrypted, so they are there on every device you sign in to; you can keep any file on your device only instead. The [privacy page](privacy-policy) says exactly what is kept, where, and for how long.",
      ],
    },
  ],
});

export const emailGuide = guide({
  slug: "how-to-make-a-pdf-smaller-for-email",
  aliases: ["compress-pdf-for-email", "pdf-too-large-to-email", "reduce-pdf-size-for-email"],
  name: "Making a PDF small enough to email",
  title: "How to Make a PDF Small Enough to Email | OnePDF",
  description:
    "Email services cap attachments at 10 to 25 MB. Why PDFs get large, how to compress one without blurring its text, and what to do when it is still too big.",
  h1: "How to make a PDF small enough to email",
  guide: {
    published: "2026-10-08",
    summary: "Why a PDF gets too large to attach, how to shrink one while keeping its text sharp, and what to do when it is still too big.",
    tools: ["compress-pdf", "split-pdf", "delete-pdf-pages", "jpg-to-pdf"],
  },
  sections: [
    {
      heading: "How large an attachment can be",
      paragraphs: [
        "Every email service has a limit. Gmail's is 25 MB per message. Microsoft's Outlook allows 20 MB for most personal accounts, and work accounts on Exchange often start at 10 MB, set by the company's administrator. The limit counts the whole message, and attachments grow by about a third on the way, so a file well under the limit is the safe aim.",
      ],
    },
    {
      heading: "Why PDFs get large",
      paragraphs: [
        "Text costs almost nothing: a hundred pages of it fit in a few hundred kilobytes. Size comes from pictures. A phone photo, a page scanned in colour at high resolution, or a screenshot pasted at full size can each add several megabytes, and a scanned document is nothing but pictures.",
        "Fonts are the other cost. A PDF often carries every font it uses, sometimes whole, and the same picture can be stored more than once.",
      ],
    },
    {
      heading: "Compress it",
      paragraphs: [
        {
          ordered: true,
          list: [
            "Open [Compress PDF](compress-pdf) and choose the file. Its current size is shown.",
            "Choose a level. Light keeps pictures at full size and only tidies the file. Balanced shrinks large pictures. Smallest is made for email and the web.",
            "Compress. You see how much smaller it got before you save it. If a level would not make the file smaller, it is left exactly as it was.",
          ],
        },
        "At every level, text and drawings are left untouched, so they stay perfectly sharp; only pictures are scaled and recompressed. Fonts are trimmed to the letters the document uses, and repeated pictures and unused objects are dropped.",
      ],
    },
    {
      heading: "If it is still too large",
      paragraphs: [
        {
          list: [
            "**Send fewer pages.** [Delete the pages](delete-pdf-pages) the reader does not need, such as blank pages from a scan or appendices.",
            "**Send it in parts.** [Split the PDF](split-pdf) into ranges and attach each to its own message.",
            "**Rescan smaller.** A document scanned in black and white or greyscale, at 150 to 200 dots per inch, is a fraction of the size of a colour scan at 600, and reads just as well.",
            "**Photos of documents:** take them at a normal size rather than the camera's largest, then [make the PDF](jpg-to-pdf) and compress it.",
            "**Share a link instead.** Every large mail service can put a file in cloud storage and send a link to it.",
          ],
        },
      ],
    },
    {
      heading: "Keep the original",
      paragraphs: [
        "Compressing pictures throws detail away for good. Save the compressed copy as a new file and keep the original, in case someone needs to print it or zoom in.",
      ],
    },
  ],
});

export const scanToWordGuide = guide({
  slug: "convert-scanned-pdf-to-word",
  aliases: ["scanned-pdf-to-word", "scan-to-word", "ocr-pdf-to-word"],
  name: "Converting a scanned PDF to Word",
  title: "How to Convert a Scanned PDF to Editable Word | OnePDF",
  description:
    "A scanned PDF is pictures of pages, so converting it to Word gives you pictures. Recognise the text with OCR first, then convert[[, free]] and on your device.",
  h1: "How to convert a scanned PDF to an editable Word document",
  guide: {
    published: "2026-10-08",
    summary: "Why a scan converts to Word as pictures, and how OCR turns it into text you can edit.",
    tools: ["ocr-pdf", "pdf-to-word", "edit-pdf", "pdf-to-text"],
  },
  sections: [
    {
      heading: "Why a scan converts to pictures",
      paragraphs: [
        "A PDF made by a word processor holds text: letters in fonts, at positions on the page. A PDF made by a scanner or a phone camera holds a picture of each page. It may look the same, but there is no text in it to select, search or convert, so a converter can only put the pictures into the Word file.",
        "The way round is optical character recognition, OCR: reading the letters in the picture and adding them to the page as real text.",
      ],
    },
    {
      heading: "Convert a scan to Word in two steps",
      paragraphs: [
        {
          ordered: true,
          list: [
            "Open the scan in [OCR PDF](ocr-pdf) and run recognition. The words on every page are found and added to the PDF as text, placed over the picture where they were. This runs in your browser, on your device, in about 50 languages.",
            "Convert it with [PDF to Word](pdf-to-word). The recognised words become real Word paragraphs you can retype, restyle and reflow.",
          ],
        },
        "If all you need is the words, [PDF to Text](pdf-to-text) saves them as plain text or Markdown instead. If you only need to change a few words, there is no need to convert at all: after OCR, [edit the text](edit-pdf) on the page itself.",
      ],
    },
    {
      heading: "Getting the best recognition",
      paragraphs: [
        {
          list: [
            "Scan at 300 dots per inch for small print; 200 is enough for ordinary text.",
            "Keep the page flat and straight, and evenly lit if you photograph it. Shadows and curved pages are the commonest cause of misread words.",
            "Check numbers, names and symbols after converting. Recognition is very good at ordinary words and makes its mistakes on unusual characters; currency signs such as ₦ are a known weak spot.",
          ],
        },
      ],
    },
    {
      heading: "Private by design",
      paragraphs: [
        "Scans are often the documents people most want to keep to themselves: IDs, contracts, medical letters. OnePDF's recognition models run in your browser, so the pages are never sent to a server to be read, signed in or not.",
      ],
    },
  ],
});

export const chromebookGuide = guide({
  slug: "edit-pdf-on-chromebook",
  aliases: ["chromebook-pdf-editor", "pdf-editor-chromebook"],
  name: "Editing a PDF on a Chromebook",
  title: "How to Edit a PDF on a Chromebook[[, Free]] | OnePDF",
  description:
    "Chromebooks cannot run Windows or Mac PDF editors, but OnePDF runs in Chrome: edit the text, sign, fill forms, merge and convert PDFs with nothing to install.",
  h1: "How to edit a PDF on a Chromebook",
  guide: {
    published: "2026-10-08",
    summary: "Windows and Mac PDF editors do not run on ChromeOS. How to edit, sign, fill, merge and convert PDFs in Chrome instead.",
    tools: ["edit-pdf", "fill-pdf-form", "sign-pdf", "merge-pdf"],
  },
  sections: [
    {
      heading: "What a Chromebook can do with a PDF by itself",
      paragraphs: [
        "ChromeOS opens PDFs in its own viewer, where you can read, print, highlight and draw on them and fill in some forms. To change the words that are already there, rearrange pages, convert a PDF to Word or merge several, you need an editor, and the desktop editors people use on Windows and Mac do not install on ChromeOS.",
        "OnePDF runs in Chrome itself, so it works on a Chromebook exactly as it does on any computer, including school and work Chromebooks where installing software is not allowed.",
      ],
    },
    {
      heading: "Edit a PDF in Chrome",
      paragraphs: [
        {
          ordered: true,
          list: [
            "Open [Edit PDF](edit-pdf) in Chrome and choose the file from your Downloads, Google Drive or a USB stick. It opens on the Chromebook; signed out, it is not uploaded.",
            "Click a paragraph and retype it. The new words are set in the document's own font, size and colour. Drag a paragraph to move it.",
            "Save. The edited PDF is saved where you choose.",
          ],
        },
      ],
    },
    {
      heading: "Everything else, the same way",
      paragraphs: [
        {
          list: [
            "[Fill in a form](fill-pdf-form) and [sign it](sign-pdf), with a drawn signature or a digital one.",
            "[Merge PDFs](merge-pdf), [split one](split-pdf) or [reorder its pages](organize-pdf).",
            "Convert a PDF [to Word](pdf-to-word), [to Excel](pdf-to-excel) or [to PowerPoint](pdf-to-powerpoint), and documents back [to PDF](word-to-pdf).",
            "[Compress a PDF](compress-pdf) to email it, or [recognise the text in a scan](ocr-pdf).",
          ],
        },
      ],
    },
    {
      heading: "Keep it in the shelf",
      paragraphs: [
        "Chrome can install OnePDF as an app: open the menu and choose to install it, and it gets its own window and a place in the launcher and the shelf. Once it has loaded, it opens again without a connection, which helps on a train or a school network that comes and goes.",
      ],
    },
  ],
});

export const engineGuide = guide({
  slug: "how-onepdf-works",
  aliases: ["how-it-works", "pdf-engine-in-the-browser"],
  name: "How OnePDF works",
  title: "How OnePDF Works: A PDF Engine in Your Browser | OnePDF",
  description:
    "OnePDF runs a full PDF engine, written in Rust and compiled to WebAssembly, inside your browser, with neural text recognition beside it. How, and why.",
  h1: "How OnePDF works: a PDF engine in your browser",
  guide: {
    published: "2026-10-08",
    summary: "The engine behind OnePDF: one Rust codebase for the phone and the web, compiled to WebAssembly, with text recognition that runs on your device.",
    tools: ["edit-pdf", "ocr-pdf", "redact-pdf"],
  },
  sections: [
    {
      heading: "Why not a server",
      paragraphs: [
        "The usual way to build a PDF website is to do the work on a server: receive the file, process it, send it back. It is simpler to build, and it means holding every user's documents, however briefly. OnePDF was built the other way round. The program that reads, edits and writes PDFs runs in your browser, so the documents never need to leave your device, and a tool keeps working once the page has loaded, connection or not.",
      ],
    },
    {
      heading: "One engine for the phone and the web",
      paragraphs: [
        "OnePDF's engine is a library written in Rust. It covers the format itself: reading files, including damaged ones; text extraction and layout; the editable canvas behind Edit PDF; annotations, forms, encryption, digital signatures, redaction, optimisation and page operations; and rendering pages to pixels.",
        "The phone app and the website run the same code. For the web it is compiled to WebAssembly, and the browser gets exactly the functions the phone does, generated from the same definitions, so a fix in the engine reaches both. It runs in a worker of its own, so drawing and saving never freeze the page.",
      ],
    },
    {
      heading: "Reading is not editing",
      paragraphs: [
        "A PDF can hold far more than any editor models: colour profiles, digital signatures, structures other programs added. Rewriting a file from the editor's understanding of it would quietly drop whatever the editor did not understand. So the engine keeps the original bytes beside its model: an unchanged file is handed back exactly as it arrived, and an edit is written as an addition to the file rather than a rebuild of it.",
        "Redaction is a deliberate exception. There, keeping the earlier version would keep what you removed, so the redacted file is rebuilt from scratch.",
      ],
    },
    {
      heading: "Editing text in the document's own fonts",
      paragraphs: [
        "A PDF has no paragraphs, only runs of letters drawn at positions. The engine groups them back into paragraphs, and when you retype one, sets the new words in the font the document embedded, with its weight, slant, spacing and underline.",
        "Embedded fonts usually hold only the letters the document used. When you type one they lack, such as an accented name or a currency sign, the engine sets it in one face that has every missing letter: the standard face resembling the document's own if it can, otherwise an open Noto face, which the browser downloads only when a letter first needs it.",
      ],
    },
    {
      heading: "Text recognition on your device",
      paragraphs: [
        "For scans, OnePDF uses PaddleOCR's PP-OCRv6 networks, which read about 50 languages, among them Chinese, English, Japanese and dozens of Latin-script languages, with one model, and are published as open ONNX files. They run in the browser with ONNX Runtime Web, on the graphics card in Chrome and Edge on a computer and on the processor's cores everywhere else.",
        "Everything around the networks, from finding lines of text to splitting them into words and putting right-to-left text in reading order, is Rust compiled to WebAssembly as well. The models are downloaded once, checked against known checksums and cached, and the recognised words are added to the page through the same engine that edits it.",
      ],
    },
    {
      heading: "Fast after the first visit",
      paragraphs: [
        "Every page of this site arrives already drawn, so it reads before any script has run, and the engine downloads only when you open a file. A service worker keeps the app on your device afterwards, so it opens at once, and opens with no network at all.",
      ],
    },
  ],
});

export const comparisonGuide = guide({
  slug: "private-alternative-to-online-pdf-tools",
  aliases: ["smallpdf-alternative", "ilovepdf-alternative", "adobe-acrobat-online-alternative"],
  name: "A private alternative to online PDF tools",
  title: "A Private Alternative to Smallpdf and iLovePDF | OnePDF",
  description:
    "Smallpdf, iLovePDF and Acrobat online process files on their servers. OnePDF does the same jobs in your browser. What each does, and when to use which.",
  h1: "A private alternative to Smallpdf, iLovePDF and Acrobat online",
  guide: {
    published: "2026-10-08",
    summary: "How OnePDF compares with the best-known online PDF services, where it differs, and when another tool is the better choice.",
    tools: ["edit-pdf", "merge-pdf", "compress-pdf", "pdf-to-word"],
  },
  sections: [
    {
      heading: "The one real difference",
      paragraphs: [
        "The online tools of Smallpdf, iLovePDF and Adobe Acrobat are good, established services, and they work the same way: your file is uploaded to the company's servers, processed there, and kept for a time before it is deleted. They say so openly; the [upload guide](is-it-safe-to-upload-pdfs-online) quotes how long each says it keeps files.",
        "OnePDF does the same jobs inside your browser. Signed out, your file is not uploaded anywhere, and you can check that yourself: load the page, go offline, and every tool still works.",
      ],
    },
    {
      heading: "The same everyday tools",
      paragraphs: [
        "Everything people most often go to an online PDF site for is here, on your device:",
        {
          list: [
            "Edit the existing text of a PDF in its own fonts, add text and pictures, highlight and comment: [Edit PDF](edit-pdf), [Annotate PDF](annotate-pdf).",
            "Merge, split, compress, rotate, reorder and delete pages: [Merge PDF](merge-pdf), [Compress PDF](compress-pdf), [Organize PDF](organize-pdf).",
            "Convert PDF to and from Word, Excel, PowerPoint, JPG and PNG: [PDF to Word](pdf-to-word), [Word to PDF](word-to-pdf), [PDF to JPG](pdf-to-jpg).",
            "Fill forms, sign with a drawn or a digital signature, redact, password-protect and unlock: [Sign PDF](sign-pdf), [Redact PDF](redact-pdf), [Protect PDF](protect-pdf).",
            "Recognise the text in scans, in about 50 languages: [OCR PDF](ocr-pdf).",
          ],
        },
        ...(site.free ? ["Every tool is free to use, without an account."] : ["No tool needs an account."]),
      ],
    },
    {
      heading: "When another tool is the better choice",
      paragraphs: [
        "Being honest about it: if you need to send a document out for several people to sign and track who has, an e-signature service built for that does more than any editor. Some conversions have gaps here too. Word headers and footers, and Excel and PowerPoint charts, are not carried into the PDF yet, and OnePDF tells you when it leaves something out. And a very large file is limited by your own device's memory rather than a server's.",
        "For everything else, and especially for documents you would rather not upload, OnePDF is built to be the one you reach for.",
      ],
    },
  ],
});

/** Every guide, newest first: on /guides, in the footer's guides page, and from each tool they use. */
export const guides: readonly ArticlePage[] = [
  redactGuide,
  uploadGuide,
  emailGuide,
  scanToWordGuide,
  comparisonGuide,
  chromebookGuide,
  engineGuide,
];
