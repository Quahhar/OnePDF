/**
 * OnePDF's server (OnePDFWeb/server), on this page's own origin: nginx
 * serves it at `/onepdf/api/` beside the app, and a development server
 * proxies `/api/` to it (vite.config.ts). Same-origin, so the session cookie
 * goes with every request and no CORS is involved.
 */
export const API = `${import.meta.env.BASE_URL}api/`;

/**
 * What every request that changes something carries. The server refuses
 * writes without it: a page on another site cannot send it without a CORS
 * preflight the server never answers, so it is how the server knows a write
 * came from OnePDF (server: routes.rs).
 */
export const WRITE_HEADERS = { "x-onepdf": "1" } as const;
