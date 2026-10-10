// Files saved to a TensorActivity account, end to end in Chrome: the built
// site, the real OnePDF server (../server), and stand-ins for the identity
// provider and for Base's usage ledger.
//
//   node scripts/try-account-storage.mjs [--headed] [--keep <dir>]
//   TA_TEST_ALICE_LOGIN=… TA_TEST_ALICE_PASSWORD=… TA_TEST_BOB_LOGIN=… TA_TEST_BOB_PASSWORD=… \
//     node scripts/try-account-storage.mjs --live
//
// With --live, the same story against the published site, the real provider,
// the real server and the real Base, with two throwaway accounts that sign in
// with a password alone (delete them afterwards), and one more check: the
// account page shows OnePDF's storage, read from Base itself.
//
// Needs `cargo build` in ../server and a build in dist/ (scripts/build-site.mjs
// with ONEPDF_BASE=/onepdf/ ONEPDF_ORIGIN=https://tensoractivity.com).
//
// The site is served AS https://tensoractivity.com/onepdf/ (Chrome's
// --host-resolver-rules sends that host here), with /onepdf/api/ proxied to
// the server as nginx does, so cookies, paths and origins are what they are
// in production. The stand-in provider signs in whoever is clicked; the real
// provider is `npm run test:signin`'s business.
//
//  1. signed out, a file opened stays on this device, with no account mark;
//  2. signed in as Alice: the device's file is offered, not shown, and a file
//     opened is saved to her account — the server has it, Base is told;
//  3. the menu shows how much of her storage it uses;
//  4. signing out takes her file out of the browser, and the device's list
//     is back;
//  5. Bob, in the same browser, sees none of Alice's files — the owner's own
//     test: "document.pdf shouldn't be in the second account";
//  6. Alice again: her file is there, from her account, and opens;
//  7. deleting it from her account asks first, then frees the storage.

import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import http from "node:http";
import { createServer as createHttps } from "node:https";
import { tmpdir } from "node:os";
import path from "node:path";
import { chromium } from "playwright-core";

import { paths } from "./tools.mjs";

const args = process.argv.slice(2);
const headed = args.includes("--headed");
const live = args.includes("--live");
const keepAt = args.indexOf("--keep");
const out = keepAt >= 0 ? args[keepAt + 1] : undefined;
if (out) await mkdir(out, { recursive: true });

const SITE = "tensoractivity.com";
const HOME = `https://${SITE}/onepdf/`;
// The build to drive: dist/, or ONEPDF_DIST for a staged one (build-site.mjs's ONEPDF_OUT_DIR).
const dist = process.env.ONEPDF_DIST ? path.resolve(process.env.ONEPDF_DIST) : path.join(paths.webRoot, "dist");
// OnePDFWeb's cargo config shares one build directory, one level above it
// (../.cargo/config.toml), and the server's build lands there too.
const serverBinary = process.env.ONEPDF_SERVER_BIN ?? path.resolve(paths.webRoot, "..", "..", "target", "debug", "onepdf-server");
const fixtures = path.resolve(paths.workspaceRoot, "..", "tests", "fixtures");
for (const needed of live ? [] : [path.join(dist, "index.html"), serverBinary]) {
  if (!existsSync(needed)) {
    console.error(`missing ${needed}: build the site and the server first (see the top of this file)`);
    process.exit(2);
  }
}

const failures = [];
const check = (ok, message, detail = "") => {
  console.log(`${ok ? "  ok  " : "  FAIL"} ${message}${detail ? `  (${detail})` : ""}`);
  if (!ok) failures.push(message);
};

// -------------------------------------------------- the stand-ins: provider, Base --

/** The stand-ins, OnePDF's server and the site, all on this machine. */
async function startLocal() {
  const ledger = { used: new Map(), keys: new Set() };
  const ALLOWANCE = 250_000_000;
  const json = (response, status, body) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(body));
  };
  const bodyOf = (request) =>
    new Promise((resolve) => {
      const parts = [];
      request.on("data", (part) => parts.push(part));
      request.on("end", () => resolve(Buffer.concat(parts).toString("utf8")));
    });
  const b64url = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");

  const standIn = http.createServer(async (request, response) => {
    const url = new URL(request.url, issuer);
    if (url.pathname === "/.well-known/openid-configuration") {
      return json(response, 200, {
        issuer,
        authorization_endpoint: `${issuer}/oauth/v2/authorize`,
        token_endpoint: `${issuer}/oauth/v2/token`,
        end_session_endpoint: `${issuer}/oidc/v1/end_session`,
      });
    }
    if (url.pathname === "/oauth/v2/authorize") {
      const back = (who) =>
        `${url.searchParams.get("redirect_uri")}?code=${who}~${url.searchParams.get("nonce")}&state=${url.searchParams.get("state")}`;
      // prompt=none: answered at once from the stand-in's own session, as
      // the real provider does — a code if somebody is signed in, else an error.
      if (url.searchParams.get("prompt") === "none") {
        const who = /(?:^|;\s*)standin_session=(\w+)/.exec(request.headers.cookie ?? "")?.[1];
        const to = who ? back(who) : `${url.searchParams.get("redirect_uri")}?error=login_required&state=${url.searchParams.get("state")}`;
        response.writeHead(302, { location: to });
        return response.end();
      }
      // A sign-in page with one link per person, which is all the provider's
      // part amounts to for this test. Choosing one starts the stand-in's session.
      const choose = (who) => `/choose?who=${who}&back=${encodeURIComponent(back(who))}`;
      response.writeHead(200, { "content-type": "text/html" });
      return response.end(`<a id="as-alice" href="${choose("alice")}">Alice</a> <a id="as-bob" href="${choose("bob")}">Bob</a>`);
    }
    if (url.pathname === "/choose") {
      response.writeHead(302, { "set-cookie": `standin_session=${url.searchParams.get("who")}; Path=/`, location: url.searchParams.get("back") });
      return response.end();
    }
    if (url.pathname === "/oidc/v1/end_session") {
      response.writeHead(302, {
        "set-cookie": "standin_session=; Path=/; Max-Age=0",
        location: `${url.searchParams.get("post_logout_redirect_uri")}?state=${url.searchParams.get("state")}`,
      });
      return response.end();
    }
    if (url.pathname === "/oauth/v2/token" && request.method === "POST") {
      const form = new URLSearchParams(await bodyOf(request));
      if (form.get("grant_type") === "client_credentials") return json(response, 200, { access_token: "service", expires_in: 900 });
      const [sub, nonce] = form.get("code").split("~");
      const now = Math.floor(Date.now() / 1000);
      const claims = {
        iss: issuer, aud: ["onepdf"], azp: "onepdf", sub, exp: now + 900, nonce, auth_time: now,
        name: sub === "alice" ? "Alice Adébáyọ̀" : "Bob Okafor", given_name: sub === "alice" ? "Alice" : "Bob", email: `${sub}@example.com`,
      };
      return json(response, 200, { access_token: "person", id_token: `${b64url({ alg: "RS256" })}.${b64url(claims)}.sig` });
    }
    const usage = url.pathname.match(/^\/v1\/internal\/usage\/(.+)$/);
    if (usage) {
      const used = ledger.used.get(decodeURIComponent(usage[1])) ?? 0;
      return json(response, 200, { products: [{ product: "onepdf", used, allowance: ALLOWANCE, remaining: ALLOWANCE - used }] });
    }
    if (url.pathname === "/v1/internal/usage" && request.method === "POST") {
      const entry = JSON.parse(await bodyOf(request));
      const fresh = !ledger.keys.has(entry.idempotency_key);
      if (fresh) {
        ledger.keys.add(entry.idempotency_key);
        ledger.used.set(entry.account_subject, (ledger.used.get(entry.account_subject) ?? 0) + entry.delta);
      }
      return json(response, 200, { recorded: fresh });
    }
    response.writeHead(404);
    response.end();
  });
  await new Promise((listening) => standIn.listen(0, "127.0.0.1", listening));
  const issuer = `http://127.0.0.1:${standIn.address().port}`;

  // ------------------------------------------------------------- OnePDF's server --

  const scratch = mkdtempSync(path.join(tmpdir(), "onepdf-storage-"));
  writeFileSync(path.join(scratch, "client_secret"), "client-secret");
  writeFileSync(path.join(scratch, "usage_id"), "onepdf-server");
  writeFileSync(path.join(scratch, "usage_secret"), "usage-secret");
  execFileSync(serverBinary, ["keygen", path.join(scratch, "master.key")], { stdio: "ignore" });
  const SERVER_PORT = 18095;
  const server = spawn(serverBinary, [], {
    env: {
      ...process.env,
      RUST_LOG: "warn",
      ONEPDF_BIND: `127.0.0.1:${SERVER_PORT}`,
      ONEPDF_PUBLIC_ORIGIN: `https://${SITE}`,
      ONEPDF_ISSUER: issuer,
      ONEPDF_CLIENT_ID: "onepdf",
      ONEPDF_CLIENT_SECRET_FILE: path.join(scratch, "client_secret"),
      ONEPDF_USAGE_CLIENT_ID_FILE: path.join(scratch, "usage_id"),
      ONEPDF_USAGE_CLIENT_SECRET_FILE: path.join(scratch, "usage_secret"),
      ONEPDF_BASE_PROJECT_ID: "project",
      ONEPDF_DIRECTORY_URL: issuer,
      ONEPDF_DATA_DIR: path.join(scratch, "data"),
      ONEPDF_MASTER_KEY_FILE: path.join(scratch, "master.key"),
      ONEPDF_SITE_COOKIE_DOMAIN: SITE,
    },
    stdio: ["ignore", "inherit", "inherit"],
  });
  for (let tries = 0; ; tries++) {
    const up = await fetch(`http://127.0.0.1:${SERVER_PORT}/healthz`).then((r) => r.status === 204).catch(() => false);
    if (up) break;
    if (tries > 50) throw new Error("OnePDF's server did not start");
    await new Promise((wait) => setTimeout(wait, 200));
  }

  // ------------------------------------------------ the site, with nginx's /api/ --

  const types = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".png": "image/png", ".ttf": "font/ttf", ".webmanifest": "application/manifest+json" };
  const fileFor = (pathname) => {
    const inside = decodeURIComponent(pathname.slice("/onepdf/".length));
    for (const name of inside === "" ? ["index.html"] : [inside, `${inside}.html`]) {
      const file = path.join(dist, name);
      if (file.startsWith(dist) && existsSync(file) && statSync(file).isFile()) return file;
    }
    return null;
  };
  execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", `/CN=${SITE}`, "-addext", `subjectAltName=DNS:${SITE}`, "-keyout", path.join(scratch, "key.pem"), "-out", path.join(scratch, "cert.pem")], { stdio: "ignore" });
  // A phone's slow line, when a step asks for one: a file's bytes reach the
  // server this many milliseconds late.
  const slow = { uploadMs: 0 };
  const site = createHttps({ key: readFileSync(path.join(scratch, "key.pem")), cert: readFileSync(path.join(scratch, "cert.pem")) }, (request, response) => {
    const { pathname, search } = new URL(request.url, `https://${SITE}`);
    if (pathname.startsWith("/onepdf/api/")) {
      // As nginx: the prefix stripped, everything else passed on.
      const forward = () => {
        const upstream = http.request(
          { host: "127.0.0.1", port: SERVER_PORT, method: request.method, path: pathname.slice("/onepdf/api".length) + search, headers: request.headers },
          (answer) => {
            response.writeHead(answer.statusCode, answer.headers);
            answer.pipe(response);
          },
        );
        request.pipe(upstream);
      };
      if (slow.uploadMs && request.method === "PUT" && /^\/onepdf\/api\/files\/[^/]+$/.test(pathname)) setTimeout(forward, slow.uploadMs);
      else forward();
      return;
    }
    const headers = { "cross-origin-opener-policy": "same-origin", "cross-origin-embedder-policy": "require-corp", "cache-control": "no-cache" };
    const file = pathname.startsWith("/onepdf/") ? fileFor(pathname) : null;
    if (!file) {
      response.writeHead(404, headers);
      return response.end();
    }
    response.writeHead(200, { ...headers, "content-type": types[path.extname(file)] ?? "application/octet-stream" });
    response.end(readFileSync(file));
  });
  await new Promise((listening) => site.listen(0, "127.0.0.1", listening));
  return { ledger, server, site, standIn, scratch, slow, port: SERVER_PORT };
}

const local = live ? null : await startLocal();

// ------------------------------------------------------------------- Chrome --

const browser = await chromium.launch({
  ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" }),
  headless: !headed,
  args: local ? [`--host-resolver-rules=MAP ${SITE} 127.0.0.1:${local.site.address().port}`] : [],
});
const problems = [];
try {
  const context = await browser.newContext({ viewport: { width: 1280, height: 860 }, serviceWorkers: "block", ignoreHTTPSErrors: !live });
  const page = await context.newPage();
  page.on("pageerror", (error) => problems.push(`script error: ${error.message}`));
  const shot = (name) => (out ? page.screenshot({ path: path.join(out, `storage-${name}.png`) }) : null);
  const cards = () => page.locator(".file-card .file-name").allTextContents();
  const usedBy = async (who) =>
    local ? local.ledger.used.get(who) : page.evaluate(() => fetch("/onepdf/api/usage").then((r) => r.json()).then((u) => u.used));
  const openFile = async (file) => {
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Open file", exact: true }).first().click();
    await (await chooser).setFiles(path.join(fixtures, file));
    await page.waitForSelector('[aria-label="Close file"]', { timeout: 60000 });
    // Saved to the library, and, signed in, on its way to the account.
    await page.waitForTimeout(2500);
    await page.click('[aria-label="Close file"]');
    await page.waitForSelector(".home-main");
  };
  const signInAs = async (who) => {
    await page.click(".account-sign-in");
    if (live) {
      const login = process.env[`TA_TEST_${who.toUpperCase()}_LOGIN`];
      const password = process.env[`TA_TEST_${who.toUpperCase()}_PASSWORD`];
      await page.waitForURL(/accounts\.tensoractivity\.com\/ui\/login\//, { timeout: 20000 });
      // The chooser lists every account this browser has used, signed-out
      // ones included (TensorActivity's implementation log §14.1).
      await page.waitForFunction(
        () => document.querySelector("#loginName, #password") || /other user/i.test(document.body?.innerText ?? ""),
        null,
        { timeout: 20000 },
      );
      if (!(await page.isVisible("#loginName")) && !(await page.isVisible("#password"))) await page.getByText(/other user/i).first().click();
      await page.waitForSelector("#loginName, #password", { timeout: 20000 });
      if (await page.isVisible("#loginName")) {
        await page.fill("#loginName", login);
        await page.click("#submit-button");
      }
      await page.waitForSelector("#password", { timeout: 20000 });
      await page.fill("#password", password);
      await page.click("#submit-button");
    } else {
      await page.waitForSelector(`#as-${who}`, { timeout: 20000 });
      await page.click(`#as-${who}`);
    }
    await page.waitForSelector("button.account-badge", { timeout: 20000 });
    await page.waitForSelector(".home-main");
  };
  const signOut = async () => {
    await page.click("button.account-badge");
    await page.click("text=Sign out");
    await page.waitForSelector(".account-sign-in", { timeout: 20000 });
    await page.waitForSelector(".home-main");
  };
  const stored = () =>
    page.evaluate(
      () =>
        new Promise((resolve) => {
          const open = indexedDB.open("onepdf-library", 1);
          open.onsuccess = () => {
            const all = open.result.transaction("entries").objectStore("entries").getAll();
            all.onsuccess = () => resolve(all.result.map((e) => ({ name: e.name, owner: e.owner ?? null, cloud: e.cloud ?? null })));
          };
        }),
    );

  // 1.
  await page.goto(HOME);
  await page.waitForSelector(".account-sign-in");
  await openFile("titan-annotated.pdf");
  check((await cards()).length === 1, "signed out, the opened file is listed on this device", (await cards()).join(", "));
  check((await page.locator(".file-where").count()) === 0, "…with no account mark");

  // 2.
  await signInAs("alice");
  check((await cards()).length === 0, "signed in as Alice, the device's file is not in her list");
  check((await page.locator(".device-files").count()) === 1, "…it is offered: 1 file on this device isn't in your account");
  // On a slow line, as from the owner's phone on 3 October: the first page's
  // picture is drawn, and the file starred, while its bytes are on their way.
  const early = [];
  const tooEarly = (response) => {
    if (response.url().includes("/onepdf/api/files/") && response.status() === 404) early.push(`${response.request().method()} ${response.url()}`);
  };
  page.on("response", tooEarly);
  if (local) local.slow.uploadMs = 6000;
  await openFile("titan-acroform.pdf");
  if (local) await page.getByRole("button", { name: /^Star titan-acroform/ }).click();
  // A saved file carries no mark since 2026-10-07 ("In your account" on every
  // card went, at the owner's request): wait for "Saving…" to go instead.
  await page.waitForSelector(".file-where-busy", { timeout: 30000 }).catch(() => {});
  await page.waitForSelector(".file-where-busy", { state: "detached", timeout: 30000 });
  if (local) {
    local.slow.uploadMs = 0;
    const listed = async () => (await page.evaluate(async () => (await (await fetch("/onepdf/api/files")).json()).files)) ?? [];
    for (let i = 0; i < 20 && !(await listed()).some((f) => f.hasThumbnail && f.starred); i++) await page.waitForTimeout(500);
    const [kept] = await listed();
    check(kept?.hasThumbnail === true, "on a slow line, the picture drawn while the file uploaded reaches her account", JSON.stringify(kept ?? null));
    check(kept?.starred === true, "…and so does the star given while it uploaded");
    check(early.length === 0, "…nothing is sent before the account has the file", early.join(", "));
  }
  page.off("response", tooEarly);
  check((await cards()).length === 1, "a file Alice opens is in her list", (await cards()).join(", "));
  check((await page.locator(".file-where").count()) === 0, "…saved to her account: no saving, failed or device-only mark");
  const aliceFiles = (await fetch(live ? `${HOME}api/files` : `http://127.0.0.1:${local.port}/files`)).status;
  check(aliceFiles === 401, "the server gives the file list to nobody without a session", String(aliceFiles));
  for (let i = 0; i < 40 && !(await usedBy("alice")); i++) await page.waitForTimeout(500);
  const aliceBytes = statSync(path.join(fixtures, "titan-acroform.pdf")).size;
  check((await usedBy("alice")) === aliceBytes, "Base is told what her file uses", `${await usedBy("alice")} of ${aliceBytes}`);
  if (live) {
    // Read by the account page from Base itself, with her own token: the
    // "how much I have used across all apps" the owner asked for.
    await page.goto("https://accounts.tensoractivity.com/account/");
    await page.waitForSelector("#storage:not([hidden])", { timeout: 30000 });
    const row = await page.locator("#storage-apps .item", { hasText: "OnePDF" }).textContent();
    check(/3\.7\d KB used of 250 MB/.test(row ?? ""), "the account page shows OnePDF's storage, from Base", row?.replace(/\s+/g, " "));
    if (out) await page.screenshot({ path: path.join(out, "storage-account-page.png"), fullPage: true });
    await page.goto(HOME);
    await page.waitForSelector("button.account-badge", { timeout: 20000 });
  }

  // One session for the whole site. Signed in to TensorActivity (the provider
  // and the site's cookie), but not to OnePDF in this browser: OnePDF joins.
  const silentTries = [];
  page.on("request", (r) => {
    if (r.url().includes("/onepdf/api/auth/signin")) silentTries.push(r.url());
  });
  await context.clearCookies({ name: "onepdf_session" });
  await page.goto(HOME);
  await page.waitForSelector("button.account-badge, .account-sign-in", { timeout: 20000 });
  await page.waitForSelector("button.account-badge", { timeout: 20000 }).catch(() => null);
  check(await page.isVisible("button.account-badge"), "signed in to TensorActivity, OnePDF signs in by itself: no click, no password");
  check(silentTries.length === 1 && silentTries[0].includes("silent=1"), "…by one silent round trip", `${silentTries.length}`);
  await shot("1-alice");

  // 3.
  await page.click("button.account-badge");
  await page.waitForSelector(".account-usage", { timeout: 10000 });
  check(/of 250 MB used/.test(await page.locator(".account-usage").textContent()), "the menu shows her storage", await page.locator(".account-usage").textContent());
  await shot("2-menu");
  await page.keyboard.press("Escape");

  // 4.
  await signOut();
  const afterAlice = await stored();
  check(!afterAlice.some((e) => e.owner === "alice"), "signing out takes Alice's file out of this browser", JSON.stringify(afterAlice));
  check((await cards()).length === 1 && (await cards())[0].includes("annotated"), "the device's own list is back", (await cards()).join(", "));

  // 5.
  await signInAs("bob");
  check((await cards()).length === 0, "Bob, in the same browser, sees none of Alice's files", (await cards()).join(", ") || "none");
  const bobView = await page.evaluate(async () => (await fetch("/onepdf/api/files")).json());
  check(bobView.files.length === 0, "…and the server lists none for him", JSON.stringify(bobView));
  await shot("3-bob");
  await signOut();

  // 6.
  await signInAs("alice");
  await page.waitForSelector(".file-card", { timeout: 20000 });
  check((await cards()).length === 1 && (await cards())[0].includes("acroform"), "Alice again: her file is there, from her account", (await cards()).join(", "));
  await page.click(".file-card .file-open");
  await page.waitForSelector('[aria-label="Close file"]', { timeout: 60000 });
  check(true, "…and it opens from the account");
  await page.click('[aria-label="Close file"]');
  await page.waitForSelector(".home-main");

  // 6b. Signed out on the account page, in another tab: the site's cookie is
  //     cleared there. This tab, sitting on the home screen with nothing
  //     touched, shows "Sign in" within seconds, and its server has ended the
  //     session (TensorActivity's 08-implementation-log.md §19.1).
  if (!live) {
    const started = Date.now();
    await context.clearCookies({ name: "ta_signed_in" });
    const followed = await page.waitForSelector(".account-sign-in", { timeout: 10000 }).then(() => true, () => false);
    check(followed, "signed out on the account page, the open OnePDF tab follows by itself", `${Date.now() - started} ms`);
    check(Date.now() - started < 6000, "…within seconds");
    const asked = (await fetch(`http://127.0.0.1:${local.port}/me`, { headers: { cookie: (await context.cookies(HOME)).map((c) => `${c.name}=${c.value}`).join("; ") } })).status;
    check(asked === 401, "…and its server has ended the session", String(asked));
    await signInAs("alice");
    await page.waitForSelector(".file-card", { timeout: 20000 });
  }

  // 7.
  await page.click('.file-card [aria-label^="Delete"]');
  await page.waitForSelector("text=Delete titan-acroform.pdf from your account?");
  check(true, "deleting from the account asks first");
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll(".file-card").length === 0, null, { timeout: 20000 });
  for (let i = 0; i < 40 && (await usedBy("alice")) !== 0; i++) await page.waitForTimeout(500);
  check((await usedBy("alice")) === 0, "…and frees what it used", String(await usedBy("alice")));

  if (!live) {
    // The provider would have to ask (here: its session gone, the site's
    // cookie still there): OnePDF comes back quietly, offers "Sign in", and
    // does not go round again.
    const tries = [];
    page.on("request", (r) => {
      if (r.url().includes("/onepdf/api/auth/signin")) tries.push(r.url());
    });
    await context.clearCookies({ name: "standin_session" });
    await context.clearCookies({ name: "onepdf_session" });
    await page.evaluate(() => sessionStorage.removeItem("onepdf.silent"));
    await page.goto(HOME);
    await page.waitForSelector(".account-sign-in", { timeout: 20000 });
    await page.waitForTimeout(2000);
    check(await page.isVisible(".account-sign-in"), "when the provider would have to ask, OnePDF offers Sign in");
    check(!(await page.isVisible(".account-problem")), "…with no error, since nobody asked to sign in");
    check(tries.length === 1, "…after one quiet try, not a loop", `${tries.length} tries`);
    check(new URL(page.url()).search === "", "…and a tidy address", page.url());

    // Signed out of TensorActivity: no try at all.
    tries.length = 0;
    await context.clearCookies({ name: "ta_signed_in" });
    await page.evaluate(() => sessionStorage.removeItem("onepdf.silent"));
    await page.goto(HOME);
    await page.waitForSelector(".account-sign-in", { timeout: 20000 });
    await page.waitForTimeout(1500);
    check(tries.length === 0, "signed out of TensorActivity, OnePDF does not try", `${tries.length} tries`);

    // Signed out, files last as long as the browser session. Closing the
    // browser ends its session cookie; the next visit finds them gone.
    check(await page.isVisible(".session-note"), "signed out, the list says files are kept until the browser is closed");
    check((await cards()).length === 1, "…and this session's file is listed", (await cards()).join(", "));
    await context.clearCookies({ name: "onepdf_device_session" });
    await page.goto(HOME);
    await page.waitForSelector(".account-sign-in", { timeout: 20000 });
    await page.waitForTimeout(1500);
    check((await cards()).length === 0, "after the browser is closed, the signed-out file is gone", (await cards()).join(", ") || "none");
    const leftover = (await stored()).filter((e) => e.owner === null);
    check(leftover.length === 0, "…from the browser's storage too", JSON.stringify(leftover));
  }
  await shot("4-deleted");
} catch (error) {
  failures.push(String(error?.message ?? error).split("\n")[0]);
  console.log(`  FAIL ${failures.at(-1)}`);
} finally {
  await browser.close();
  if (local) {
    local.server.kill();
    local.site.close();
    local.standIn.close();
    rmSync(local.scratch, { recursive: true, force: true });
  }
}

for (const problem of problems) check(false, problem);
console.log(failures.length ? `\n${failures.length} failed` : "\nall passed");
process.exit(failures.length ? 1 : 0);
