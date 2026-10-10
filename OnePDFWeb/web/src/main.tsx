import { StrictMode } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";

import { settle } from "./app/account";
import { App } from "./app/App";
import { loadLocale, localeOfPath, setLocale } from "./i18n";
import { loadSiteText, pageForPath, siteBase } from "./site/pages";
import "./app/styles.css";
import "./site/site.css";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");

// Who is signed in: the account remembered here at once, the server's answer
// straight after (src/app/account.ts). Nothing waits for it.
void settle().catch((error: unknown) => console.warn("OnePDF: could not tell who is signed in:", error));

async function start(container: HTMLElement) {
  // The page's language comes from its address (/onepdf/es/… is Spanish), as
  // it did when the page was published; its words are fetched before anything
  // is drawn, so the page is taken over in the words it arrived in. English
  // needs nothing fetched.
  const language = localeOfPath(window.location.pathname, siteBase);
  await Promise.all([loadLocale(language), loadSiteText(language)]);
  setLocale(language);

  // Which page of the site this is comes from the address too.
  const app = (
    <StrictMode>
      <App page={pageForPath(window.location.pathname)} />
    </StrictMode>
  );

  // A published page arrives already drawn: take it over rather than redraw it.
  // In development nothing is published, and the page is drawn here.
  if (container.firstElementChild) {
    hydrateRoot(container, app);
  } else {
    createRoot(container).render(app);
  }
}

void start(root);

// The app kept on the device (sw/sw.js), so it opens at once and offline.
// Only as published: in development it would hold on to files being edited.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register(`${import.meta.env.BASE_URL}sw.js`).catch((error: unknown) => {
      console.warn("OnePDF: works without being kept on this device:", error);
    });
  });
}
