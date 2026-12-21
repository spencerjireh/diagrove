// Checks a deployed editor in headless Chromium, signed out only: the editor
// loads, opens a bundled sample, edits it, saves it as a .drawio download, the
// sign-in menu has the expected providers, and a view link opens read-only when
// one is given. It never signs in and never follows a provider's sign-in page.
// Run after each development deploy by .github/workflows/deploy-smoke.yml.
//
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/deployed.mjs --url https://diagrove-dev.example.com
//       [--commit SHA] [--view-link URL-or-id] [--providers github,google]
//       [--origin-ip IP --origin-pin sha256//BASE64] [--renderer webgl2|webgpu] [--out DIR]
//
// --origin-ip sends every request for the site's host straight to that address,
// past Cloudflare (whose bot check answers GitHub's runners with a challenge), as
// deploy/smoke.sh does. The server's certificate comes from Cloudflare's origin CA,
// which no browser trusts, so it is accepted only when its public key matches
// --origin-pin (the same pin as the smoke test). SMOKE_ORIGIN_IP, SMOKE_ORIGIN_PIN
// and DIAGROVE_VIEW_LINK in the environment work as the options do.
//
// The default renderer is WebGL2 because runners have no GPU (Chromium draws
// with SwiftShader there).

import { mkdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const url = option("url");
if (!url) {
  console.error("usage: deployed.mjs --url https://host [--commit SHA] [--view-link LINK] ...");
  process.exit(2);
}
const base = url.replace(/\/?$/, "/");
const host = new URL(base).host;
const commit = option("commit", "");
const viewLink = option("view-link", process.env.DIAGROVE_VIEW_LINK || "");
const providers = option("providers", "github,google").split(",").filter(Boolean);
const originIp = option("origin-ip", process.env.SMOKE_ORIGIN_IP || "");
const originPin = option("origin-pin", process.env.SMOKE_ORIGIN_PIN || "");
const renderer = option("renderer", "webgl2");
const sample = option("sample", "architecture-web-service.drawio");
const out = path.resolve(option("out", path.join(root, "target/browser-tests/deployed")));
await mkdir(out, { recursive: true });

const launchArgs = ["--ignore-gpu-blocklist"];
if (renderer === "webgpu") launchArgs.push("--enable-unsafe-webgpu", "--enable-gpu");
if (process.platform === "linux") launchArgs.push("--use-angle=swiftshader", "--enable-unsafe-swiftshader");
if (process.platform === "darwin") launchArgs.push("--use-angle=metal");
if (originIp) {
  if (!originPin.startsWith("sha256//")) {
    console.error("--origin-ip needs --origin-pin sha256//<base64 of the key's SHA-256>");
    process.exit(2);
  }
  const hostname = new URL(base).hostname;
  launchArgs.push(
    `--host-resolver-rules=MAP ${hostname} ${originIp}`,
    // Accepts a certificate the browser does not trust only when its key is this one.
    `--ignore-certificate-errors-spki-list=${originPin.slice("sha256//".length)}`,
  );
  console.log("requests go to the origin directly, certificate pinned");
}

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: launchArgs });
const mod = process.platform === "darwin" ? "Meta" : "Control";
const query = renderer === "webgl2" ? "renderer=webgl2" : "";

// Console errors and page errors of every page, checked after each check.
const errors = [];
// Through Cloudflare (not with --origin-ip), Cloudflare's Web Analytics may add
// its beacon script to the page, which the server's Content-Security-Policy
// blocks. That is the proxy's doing, so it is reported, not failed on.
const proxyNotes = new Set();
async function newPage() {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, acceptDownloads: true });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", async (m) => {
    // A refused request (such as /api/me signed out, 401) is reported by the
    // editor itself; the browser's own line about it adds nothing.
    if (m.type() !== "error" || m.text().includes("Failed to load resource")) return;
    if (m.text().includes("Content Security Policy")) {
      const html = await page.content().catch(() => "");
      if (html.includes("cloudflareinsights")) {
        proxyNotes.add("Cloudflare injects its Web Analytics beacon into the page; the CSP blocks it (and its inline script)");
        return;
      }
    }
    errors.push(m.text());
  });
  // Signed out only: never go to a provider's sign-in page.
  await page.route(/\/auth\/[^/]+\/(start|callback)|\/auth\/[^/]+\/link\//, (r) => {
    errors.push(`the check tried to sign in: ${new URL(r.request().url()).pathname}`);
    return r.abort();
  });
  return { context, page };
}
const frames = async (page, n = 2) => {
  for (let i = 0; i < n; i++) await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
};
const state = async (page) => JSON.parse(await page.evaluate(() => window.diagrove.state()));
const command = async (page, line) => { await page.evaluate((l) => window.diagrove.command(l), line); await frames(page, 3); };
async function go(page, p) {
  const sep = p.includes("?") ? "&" : "?";
  const response = await page.goto(base + p.replace(/^\//, "") + (query ? sep + query : ""), { timeout: 60000 });
  if (!response || response.status() !== 200) throw new Error(`${p} answered ${response?.status()}`);
  await page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 90000 });
}
async function until(page, test, what, timeout = 30000) {
  const start = Date.now();
  for (;;) {
    const s = await state(page);
    if (test(s)) return s;
    if (Date.now() - start > timeout) throw new Error(`timed out waiting for ${what}`);
    await page.waitForTimeout(100);
  }
}
async function settle(page) {
  await until(page, (s) => s.missing === 0 && s.stale === 0 && !s.dragging, "the canvas to finish drawing", 60000);
  await frames(page, 2);
}
async function shot(page, name) {
  await page.waitForTimeout(400);
  await frames(page, 4);
  await page.screenshot({ path: path.join(out, `${name}.png`) });
}

/// Fetches a path of the site from inside the page, so the request takes the
/// browser's route (and, with --origin-ip, its pinned certificate).
async function fetchInPage(p, as) {
  const [status, body] = await page.evaluate(async ([p, as]) => {
    const r = await fetch("/" + p, { cache: "no-store" });
    return [r.status, as === "json" && r.ok ? await r.json() : await r.text()];
  }, [p, as]);
  assert(status === 200, `${p} answered ${status}`);
  return body;
}

const results = [];
async function check(name, fn) {
  const before = errors.length;
  try {
    await fn();
    // Let late console messages of this check arrive.
    await new Promise((r) => setTimeout(r, 200));
    if (errors.length > before) throw new Error(errors.slice(before).join("; "));
    results.push([name, "pass"]);
  } catch (e) {
    results.push([name, `FAIL ${e.message.split("\n")[0]}`]);
  }
}
const skip = (name, why) => results.push([name, `skip ${why}`]);
const assert = (ok, message) => { if (!ok) throw new Error(message); };

const main = await newPage();
const { page } = main;

await check("the editor loads and starts, signed out", async () => {
  await go(page, "/");
  const s = await until(page, (s) => s.account.server !== "Unknown", "the server's answer");
  assert(s.account.server === "Present", `server ${s.account.server}`);
  assert(!s.account.signed_in, "signed in");
  const want = renderer === "webgl2" ? "WebGL2" : "WebGPU";
  assert(s.backend === want, `the page runs on ${s.backend}, not ${want}`);
  await shot(page, "01-editor");
});

await check("the deployed version is the expected commit", async () => {
  const v = await fetchInPage("version.json", "json");
  console.log(`info  ${host} reports commit ${v.commit}, built ${v.built}`);
  if (commit) assert(v.commit === commit, `deployed ${v.commit}, expected ${commit}`);
});

await check(`the sign-in menu offers ${providers.join(" and ")}`, async () => {
  // The menu is drawn from /auth/providers: check the list the page gets...
  const listed = await page.evaluate(async () => (await (await fetch("/auth/providers")).json()));
  for (const id of providers) assert(listed.some((p) => p.id === id && p.name), `no ${id} in ${JSON.stringify(listed)}`);
  // ...then open the menu and the sign-in window, without choosing a provider.
  await page.mouse.click(1280 - 30, 12);
  await shot(page, "02-sign-in-menu");
  await page.keyboard.press("Escape");
  await command(page, "account sign-in");
  const s = await state(page);
  assert(s.account.sign_in_window, "the sign-in window did not open");
  await shot(page, "03-sign-in-window");
  await command(page, "account close");
});

let original = null;
await check("opens a bundled sample", async () => {
  original = await fetchInPage(`samples/${sample}`, "text");
  await command(page, `open-url samples/${sample}`);
  const s = await until(page, (s) => s.document !== null, "the document");
  assert(s.document.includes(sample.replace(/\.drawio$/, "")), `opened ${s.document}`);
  await settle(page);
  await shot(page, "04-sample");
});

await check("edits it: a selected shape moves with the arrow keys", async () => {
  await page.mouse.click(640, 700);
  await command(page, "select-all");
  const before = await state(page);
  assert(before.selection.length > 0, "nothing selected");
  const id = before.selection[0];
  const from = Array.from(await page.evaluate((i) => window.diagrove.frame(i), id) ?? []);
  await page.keyboard.press("Shift+ArrowRight");
  await frames(page, 3);
  const s = await state(page);
  assert(s.dirty, "the edit did not mark the document unsaved");
  const to = Array.from(await page.evaluate((i) => window.diagrove.frame(i), id) ?? []);
  assert(from.length && to.length && to[0] > from[0], `frame of ${id}: ${from} -> ${to}`);
  await settle(page);
  await shot(page, "05-edited");
});

await check("exports: Ctrl+S signed out downloads the edited .drawio", async () => {
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 30000 }),
    page.keyboard.press(`${mod}+s`),
  ]);
  assert(download.suggestedFilename().endsWith(".drawio"), download.suggestedFilename());
  const text = await readFile(await download.path(), "utf8");
  assert(text.startsWith("<mxfile"), `starts with ${text.slice(0, 40)}`);
  assert(text !== original, "the download is the unedited file");
  await frames(page, 3);
  assert(!(await state(page)).dirty, "still unsaved after the download");
});

if (viewLink) {
  await check("a view link opens read-only, signed out", async () => {
    const other = await newPage();
    const p = viewLink.startsWith("http") ? new URL(viewLink).pathname : `/s/${viewLink}`;
    await go(other.page, p);
    const s = await until(other.page, (s) => s.account.opened?.link && !s.account.busy, "the linked document");
    assert(s.account.read_only && !s.account.signed_in, "not read-only or signed in");
    await until(other.page, (s) => s.document !== null, "the document");
    await settle(other.page);
    await other.page.mouse.click(640, 700);
    await command(other.page, "select-all");
    await other.page.keyboard.press("Shift+ArrowRight");
    await frames(other.page, 3);
    assert(!(await state(other.page)).dirty, "a read-only document changed");
    await shot(other.page, "06-view-link");
    await other.context.close();
  });
} else {
  skip("a view link opens read-only, signed out", "(no view link given: set the DIAGROVE_DEV_VIEW_LINK repository variable)");
}

await browser.close();
for (const note of proxyNotes) console.log(`info  ${note}`);
for (const [name, result] of results) {
  const word = result.split(" ")[0];
  console.log(`${word.padEnd(4)}  ${name}${result === "pass" ? "" : `: ${result.slice(word.length + 1)}`}`);
}
const failed = results.filter(([, r]) => r.startsWith("FAIL")).length;
const ran = results.filter(([, r]) => !r.startsWith("skip")).length;
console.log(`${ran - failed} of ${ran} passed against ${host} (${renderer}); screenshots in ${out}`);
process.exit(failed ? 1 : 0);
