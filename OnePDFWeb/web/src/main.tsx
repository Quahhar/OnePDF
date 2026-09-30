import { StrictMode } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";

import { App } from "./app/App";
import { pageForPath } from "./site/pages";
import "./app/styles.css";
import "./site/site.css";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");

// Which page of the site this is comes from the address, as it did when the
// page was published, so the two render the same thing.
const app = (
  <StrictMode>
    <App page={pageForPath(window.location.pathname)} />
  </StrictMode>
);

// A published page arrives already drawn: take it over rather than redraw it.
// In development nothing is published, and the page is drawn here.
if (root.firstElementChild) {
  hydrateRoot(root, app);
} else {
  createRoot(root).render(app);
}
