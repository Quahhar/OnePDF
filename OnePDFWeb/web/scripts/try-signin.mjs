// Signing in with a TensorActivity account, driven in Chrome against the real
// provider (accounts.tensoractivity.com).
//
//   TA_TEST_LOGIN=<login> TA_TEST_PASSWORD=<password> node scripts/try-signin.mjs [--live] [--headed] [--keep <dir>]
//
// Without --live it checks the build in dist/ (scripts/build-site.mjs with
// ONEPDF_BASE=/onepdf/), served AS https://tensoractivity.com/onepdf/ by a
// local HTTPS server: Chrome's --host-resolver-rules sends that one host here,
// and accounts.tensoractivity.com stays the real one. It has to be that host,
// because the provider returns only to the address registered for the client.
// Playwright's request routing cannot stand in for the server: it intercepts
// only the first request of a redirect chain, so the provider's redirect back
// would reach the live site instead. With --live, the published site itself.
//
// It needs an account that can sign in with a password and nothing else, and
// it signs that account out of the provider at the end. Use a throwaway one.
//
//  1. signed out, a tool's page offers "Sign in";
//  2. a forged ?error= link shows none of its text, and is tidied away;
//  3. Sign in goes to the provider and returns to the page it started from;
//  4. the initial, the site's cookie and the kept account are right, and no
//     token is kept anywhere: any the provider gives this client, Base accepts;
//  5. a new tab is signed in at once, without asking the provider;
//  6. single sign-on both ways: the account page opens signed in, and OnePDF
//     signs in again without a password page;
//  7. signed out elsewhere (the site's cookie gone), OnePDF forgets the account;
//  8. "Sign out" ends the provider's session: the next sign-in asks for the
//     password.
//
// `--keep <dir>` writes screenshots there.

import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import { createServer } from "node:https";
import { tmpdir } from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const live = args.includes("--live");
const headed = args.includes("--headed");
const keepAt = args.indexOf("--keep");
const out = keepAt >= 0 ? args[keepAt + 1] : undefined;
if (out) await mkdir(out, { recursive: true });

const login = process.env.TA_TEST_LOGIN;
const password = process.env.TA_TEST_PASSWORD;
if (!login || !password) {
  console.error("Set TA_TEST_LOGIN and TA_TEST_PASSWORD to a throwaway account that signs in with a password alone.");
  process.exit(2);
}

const SITE = "tensoractivity.com";
const BASE = "/onepdf/";
const HOME = `https://${SITE}${BASE}`;
const ACCOUNTS = "https://accounts.tensoractivity.com";
/** The TensorActivity project: an ID token for it is one Base would accept. */
const PROJECT_ID = "389017373887168516";
const dist = path.join(paths.webRoot, "dist");

const failures = [];
const check = (ok, message, detail = "") => {
  console.log(`${ok ? "  ok  " : "  FAIL"} ${message}${detail ? `  (${detail})` : ""}`);
  if (!ok) failures.push(message);
};

// ------------------------------------------------ the build, as the site ---

const types = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".ttf": "font/ttf",
  ".webmanifest": "application/manifest+json",
};

/** The file nginx would answer a path with (README, "Hosting"). */
function fileFor(pathname) {
  const inside = decodeURIComponent(pathname.slice(BASE.length));
  for (const name of inside === "" ? ["index.html"] : [inside, `${inside}.html`]) {
    const file = path.join(dist, name);
    if (file.startsWith(dist) && existsSync(file) && statSync(file).isFile()) return file;
  }
  return null;
}

let server = null;
let certs = null;
if (!live) {
  if (!existsSync(path.join(dist, "index.html"))) {
    console.error("No build in dist/: run ONEPDF_BASE=/onepdf/ node scripts/build-site.mjs first.");
    process.exit(2);
  }
  // A certificate for this run only. Chrome is told to accept it below.
  certs = mkdtempSync(path.join(tmpdir(), "onepdf-signin-"));
  execFileSync("openssl", [
    "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", `/CN=${SITE}`,
    "-addext", `subjectAltName=DNS:${SITE}`,
    "-keyout", path.join(certs, "key.pem"), "-out", path.join(certs, "cert.pem"),
  ], { stdio: "ignore" });
  server = createServer({ key: readFileSync(path.join(certs, "key.pem")), cert: readFileSync(path.join(certs, "cert.pem")) }, (request, response) => {
    // What nginx sends for /onepdf/: cross-origin isolation, and revalidation.
    const headers = { "cross-origin-opener-policy": "same-origin", "cross-origin-embedder-policy": "require-corp", "cache-control": "no-cache" };
    const { pathname } = new URL(request.url, `https://${SITE}`);
    const file = pathname.startsWith(BASE) ? fileFor(pathname) : null;
    if (!file) {
      response.writeHead(404, { ...headers, "content-type": "text/html; charset=utf-8" });
      response.end(pathname.startsWith(BASE) ? readFileSync(path.join(dist, "404.html")) : "");
      return;
    }
    response.writeHead(200, { ...headers, "content-type": types[path.extname(file)] ?? "application/octet-stream" });
    response.end(readFileSync(file));
  });
  await new Promise((listening) => server.listen(0, "127.0.0.1", listening));
}

const browser = await chromium.launch({
  ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" }),
  headless: !headed,
  args: server ? [`--host-resolver-rules=MAP ${SITE} 127.0.0.1:${server.address().port}`] : [],
});

const problems = [];
const providerCalls = [];
try {
  // No service worker: a kept copy of the live site must not answer for the build.
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, serviceWorkers: "block", ignoreHTTPSErrors: !live });
  // The ID token the provider issues, to show why OnePDF must not keep it.
  let issued = null;
  context.on("response", async (response) => {
    if (response.request().method() !== "POST" || !response.url().startsWith(`${ACCOUNTS}/oauth/v2/token`)) return;
    try {
      issued = (await response.json()).id_token ?? issued;
    } catch {
      // A body the page has already taken: the check below says so.
    }
  });
  context.on("request", (request) => {
    const url = new URL(request.url());
    if (url.origin === ACCOUNTS && /^\/(oauth|oidc)\/|openid-configuration/.test(url.pathname)) providerCalls.push(`${request.method()} ${url.pathname}`);
  });
  const watch = (page) => {
    page.on("pageerror", (error) => problems.push(`script error: ${error.message}`));
    page.on("console", (message) => {
      if (message.type() === "error" && !/Failed to load resource/.test(message.text())) problems.push(`console: ${message.text()}`);
    });
    return page;
  };
  const page = watch(await context.newPage());
  const shot = (name) => (out ? page.screenshot({ path: path.join(out, `signin-${name}.png`) }) : null);
  const siteCookie = async () => (await context.cookies(`https://${SITE}/`)).find((cookie) => cookie.name === "ta_signed_in");
  const throughPassword = async () => {
    await page.waitForURL(/accounts\.tensoractivity\.com\/ui\/login\//, { timeout: 20000 });
    if (await page.isVisible("#loginName")) {
      await page.fill("#loginName", login);
      await page.click("#submit-button");
    }
    await page.waitForSelector("#password", { timeout: 20000 });
    await page.fill("#password", password);
    await page.click("#submit-button");
  };

  console.log(live ? `The published site, ${HOME}` : `dist/, served as ${HOME}`);

  // 1.
  await page.goto(`${HOME}merge-pdf`);
  await page.waitForSelector(".account-sign-in", { timeout: 20000 });
  check(true, "signed out: a tool's page offers Sign in");
  await shot("1-signed-out");

  // 2.
  await page.goto(`${HOME}?error=access_denied&error_description=CALL%20555-0100%20NOW&state=forged`);
  await page.waitForSelector(".account-sign-in");
  check(!(await page.textContent("body")).includes("555-0100"), "a forged ?error= link shows none of its text");
  check(page.url() === HOME, "…and is tidied out of the address", page.url());

  // 3.
  await page.goto(`${HOME}merge-pdf`);
  await page.click(".account-sign-in");
  await throughPassword();
  await page.waitForURL(`${HOME}merge-pdf`, { timeout: 30000 });
  await page.waitForSelector("button.account-badge", { timeout: 20000 });
  check(true, "Sign in goes to the provider and comes back to the page it started from");

  // 4.
  const kept = await page.evaluate(() => JSON.parse(localStorage.getItem("onepdf.account") || "null"));
  check(Boolean(kept?.id && kept?.name), "the account is kept: id and name", kept ? `${kept.name} <${kept.email}>` : "nothing kept");
  const [first] = Array.from(new Intl.Segmenter(undefined, { granularity: "grapheme" }).segment(kept?.givenName || kept?.name || ""), (part) => part.segment);
  check((await page.textContent("button.account-badge")).trim() === (first ?? "").toLocaleUpperCase(), "the badge shows the first letter, whole", first);
  const cookie = await siteCookie();
  check(
    cookie?.domain === `.${SITE}` && cookie.secure && decodeURIComponent(cookie.value) === (kept?.givenName || "-"),
    "the site's cookie ta_signed_in is set across tensoractivity.com, with the first name",
    cookie ? `${cookie.domain} ${decodeURIComponent(cookie.value)}` : "absent",
  );
  const tokens = await page.evaluate(() => {
    const stores = { local: localStorage, session: sessionStorage };
    return Object.entries(stores).flatMap(([where, store]) =>
      Object.entries(store)
        .filter(([, value]) => /eyJ[\w-]+\.[\w-]+\.[\w-]+/.test(value))
        .map(([key]) => `${where}:${key}`),
    );
  });
  // Why none may be: the provider names the TensorActivity project in the
  // audience of what it gives this client, so Base would take any of them.
  const audience = issued ? JSON.parse(Buffer.from(issued.split(".")[1], "base64url").toString("utf8")).aud : null;
  const forBase = [audience].flat().includes(PROJECT_ID);
  check(tokens.length === 0, "no token is kept anywhere", tokens.length ? tokens.join(", ") : forBase ? "and the one issued names the project, so Base would accept it" : "");
  await page.click("button.account-badge");
  await page.waitForSelector(".account-panel");
  check((await page.isVisible("text=Manage your account")) && (await page.isVisible("text=Sign out")), "the menu has the account, Manage your account and Sign out");
  await shot("2-signed-in");
  await page.keyboard.press("Escape");

  // 5.
  const before = providerCalls.length;
  const tab = watch(await context.newPage());
  await tab.goto(HOME);
  await tab.waitForSelector("button.account-badge", { timeout: 20000 });
  check(providerCalls.length === before, "a new tab is signed in at once, without asking the provider", `${providerCalls.length - before} calls`);

  // 6.
  await tab.goto(`${ACCOUNTS}/account/`);
  await tab.waitForFunction(() => !document.getElementById("screen-app")?.hidden || !document.getElementById("screen-signed-out")?.hidden, null, { timeout: 30000 });
  check(await tab.evaluate(() => !document.getElementById("screen-app")?.hidden), "single sign-on: the account page opens signed in, with no password", tab.url().split("?")[0]);
  await tab.close();
  // OnePDF's own session gone (its server's cookie), the provider's kept.
  await context.clearCookies({ name: "onepdf_session" });
  await page.evaluate(() => localStorage.removeItem("onepdf.account"));
  // One session for the site: OnePDF joins the TensorActivity session by
  // itself, with no click and no password.
  await page.goto(`${HOME}compress-pdf`);
  await page.waitForSelector("button.account-badge", { timeout: 30000 }).catch(() => null);
  check(
    (await page.isVisible("button.account-badge")) && page.url() === `${HOME}compress-pdf`,
    "single sign-on: OnePDF signs in by itself from the TensorActivity session, no click, no password",
    page.url().split("?")[0],
  );

  // 7.
  await context.clearCookies({ name: "ta_signed_in" });
  await page.reload();
  await page.waitForSelector(".account-sign-in, button.account-badge");
  check(await page.isVisible(".account-sign-in"), "signed out elsewhere (the site's cookie gone): OnePDF offers Sign in");
  check(await page.evaluate(() => localStorage.getItem("onepdf.account") === null), "…and forgets the account it kept");

  // 8.
  await page.click(".account-sign-in");
  await page.waitForURL(`${HOME}compress-pdf`, { timeout: 30000 });
  await page.click("button.account-badge");
  await page.click("text=Sign out");
  await page.waitForURL(HOME, { timeout: 30000 });
  await page.waitForSelector(".account-sign-in");
  check(true, "Sign out comes back to OnePDF, the address tidied");
  check(!(await siteCookie()), "…removes the site's cookie");
  await page.click(".account-sign-in");
  await page.waitForURL(/accounts\.tensoractivity\.com\/ui\/login\//, { timeout: 20000 });
  check(true, "…and ends the provider's session: signing in asks again");
  await shot("3-signed-out-again");
} catch (error) {
  failures.push(String(error?.message ?? error).split("\n")[0]);
  console.log(`  FAIL ${failures.at(-1)}`);
} finally {
  await browser.close();
  server?.close();
  if (certs) rmSync(certs, { recursive: true, force: true });
}

for (const problem of problems) check(false, problem);
console.log(`\nprovider: ${[...new Set(providerCalls)].join(", ")}`);
console.log(failures.length ? `\n${failures.length} failed` : "\nall passed");
process.exit(failures.length ? 1 : 0);
