// Drives the built editor (dist-editor/) in headless Chromium against a stub of
// the HTTP API contract (docs/specs/08-collaboration-and-server.md) served by
// this script, and takes a screenshot of each account screen.
//
//   scripts/build-app.sh
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/account.mjs [--renderer webgpu|webgl2] [--out DIR]
//       [--server http://127.0.0.1:8080]
//
// Without --server the stub below answers: it keeps users, documents with
// versions, grants, links and tokens in memory, uses an HttpOnly session cookie,
// checks X-Diagrove-CSRF on state-changing requests and If-Match on saves, and
// signs in through a fake provider (`/auth/{id}/start` sets the cookie and
// redirects to return_to). It is a stand-in for the real server, not a copy of it.
// With --server the checks that need the stub's controls are skipped.

import { createServer } from "node:http";
import { readFile, mkdir } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const renderer = option("renderer", "webgpu");
const out = path.resolve(option("out", path.join(root, "target/browser-tests/account", renderer)));
const dist = path.join(root, "dist-editor");
await mkdir(out, { recursive: true });

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// ---- the stub -------------------------------------------------------------------

const DIAGRAM = (label) =>
  `<mxfile><diagram id="p1" name="Page-1"><mxGraphModel><root><mxCell id="0"/>` +
  `<mxCell id="1" parent="0"/><mxCell id="a" value="${label}" style="rounded=1;whiteSpace=wrap;" ` +
  `vertex="1" parent="1"><mxGeometry x="80" y="80" width="160" height="80" as="geometry"/></mxCell>` +
  `<mxCell id="b" value="Next" style="ellipse;" vertex="1" parent="1"><mxGeometry x="320" y="80" ` +
  `width="120" height="80" as="geometry"/></mxCell><mxCell id="e" style="endArrow=classic;" edge="1" ` +
  `parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell></root>` +
  `</mxGraphModel></diagram></mxfile>`;

const stub = {
  api: true,
  limited: null,
  users: [
    { id: "u1", email: "ann@example.com", name: "Ann Lee" },
    { id: "u2", email: "bob@example.com", name: "Bob Stone" },
  ],
  sessions: new Map(), // sid -> user id
  nextSignIn: "u1",
  docs: [
    { id: "d1", title: "Release plan", owner: "u1", version: 1, text: DIAGRAM("Plan"),
      grants: [{ id: "g1", email: "bob@example.com", user: "u2", role: "viewer" },
               { id: "g9", email: "carol@example.com", user: null, role: "editor" }],
      links: [{ id: "L1", role: "viewer", expires_at: null, revoked: false }] },
    { id: "d2", title: "Bob's notes", owner: "u2", version: 4, text: DIAGRAM("Notes"),
      grants: [{ id: "g2", email: "ann@example.com", user: "u1", role: "editor" }], links: [] },
    { id: "d3", title: "Café architecture", owner: "u1", version: 2, text: DIAGRAM("Arch"),
      grants: [], links: [{ id: "E1", role: "editor", expires_at: null, revoked: false }] },
  ],
  tokens: [],
  seen: [],
  n: 100,
};
const id = (p) => `${p}${++stub.n}`;
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };

function cookie(req, name) {
  const m = (req.headers.cookie ?? "").match(new RegExp(`(?:^|; )${name}=([^;]*)`));
  return m ? m[1] : null;
}
async function body(req) {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  return Buffer.concat(chunks).toString("utf8");
}
function send(res, status, value, headers = {}) {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  res.writeHead(status, { "content-type": typeof value === "string" ? "application/xml" : "application/json", ...headers });
  res.end(text);
}
const fail = (res, status, code, extra = {}) => send(res, status, { error: code, message: code, ...extra });
function role(doc, uid) {
  if (doc.owner === uid) return "owner";
  return doc.grants.find((g) => g.user === uid)?.role ?? null;
}
function meta(doc, r) {
  const o = stub.users.find((u) => u.id === doc.owner);
  return { id: doc.id, title: doc.title, owner: { id: o.id, name: o.name }, role: r,
           version: doc.version, updated_at: "2026-12-20T10:00:00Z", size: doc.text.length };
}
function grantJson(g) {
  const u = stub.users.find((x) => x.id === g.user);
  return { id: g.id, user: u ? { id: u.id, name: u.name, email: u.email } : null,
           email: g.email, role: g.role, pending: !u };
}
const linkJson = (l) => ({ ...l, url: `${base}s/${l.id}` });
// X-Diagrove-Title is percent-encoded UTF-8 (08, "Conventions").
const title = (t) => t.replace(/[^\x20-\x7e]|%/gu, (c) => encodeURIComponent(c));

async function api(req, res, url) {
  const parts = url.pathname.split("/").filter(Boolean);
  const method = req.method;
  stub.seen.push({ method, path: url.pathname, csrf: req.headers["x-diagrove-csrf"] ?? null,
                   ifMatch: req.headers["if-match"] ?? null });
  if (stub.limited)
    return send(res, 429, { error: "rate_limited", message: "slow down" }, { "retry-after": String(stub.limited) });
  const p = parts.join("/");
  if (method === "GET" && p === "auth/providers")
    return send(res, 200, [{ id: "github", name: "GitHub" }, { id: "google", name: "Google" }]);
  if (parts[0] === "auth" && parts[2] === "start" && method === "GET") {
    const sid = id("s");
    stub.sessions.set(sid, stub.nextSignIn);
    const back = url.searchParams.get("return_to") ?? "/";
    res.writeHead(302, { location: back.startsWith("/") ? back : "/",
                         "set-cookie": `diagrove_session=${sid}; HttpOnly; SameSite=Lax; Path=/` });
    return res.end();
  }
  if (method === "GET" && parts[0] === "api" && parts[1] === "links" && parts[3] === "document") {
    const doc = stub.docs.find((d) => d.links.some((l) => l.id === parts[2] && !l.revoked && l.role === "viewer"));
    return doc ? send(res, 200, doc.text, { "x-diagrove-title": title(doc.title) }) : fail(res, 404, "not_found");
  }
  const sid = cookie(req, "diagrove_session");
  const uid = sid && stub.sessions.get(sid);
  if (!uid) return fail(res, 401, "unauthenticated");
  const user = stub.users.find((u) => u.id === uid);
  const csrf = `csrf-${sid}`;
  if (method !== "GET" && req.headers["x-diagrove-csrf"] !== csrf) return fail(res, 403, "csrf");
  const text = method === "GET" ? "" : await body(req);
  const json = () => (text ? JSON.parse(text) : {});

  if (method === "GET" && p === "api/me") {
    const owned = stub.docs.filter((d) => d.owner === uid);
    return send(res, 200, { id: uid, email: user.email, name: user.name, avatar_url: null, admin: false,
      csrf, identities: [{ provider: "github", email: user.email }],
      usage: { documents: owned.length, bytes: owned.reduce((n, d) => n + d.text.length, 0) },
      quota: { documents: 200, bytes: 500000000 } });
  }
  if (method === "POST" && p === "auth/logout") {
    stub.sessions.delete(sid);
    res.writeHead(204, { "set-cookie": "diagrove_session=; Max-Age=0; Path=/" });
    return res.end();
  }
  if (method === "GET" && p === "api/documents") {
    const owned = url.searchParams.get("scope") === "owned";
    return send(res, 200, stub.docs.map((d) => [d, role(d, uid)])
      .filter(([, r]) => r && (r === "owner") === owned).map(([d, r]) => meta(d, r)));
  }
  if (method === "POST" && p === "api/documents") {
    const doc = { id: id("d"), title: decodeURIComponent(req.headers["x-diagrove-title"] ?? ""), owner: uid, version: 1,
                  text, grants: [], links: [] };
    stub.docs.push(doc);
    return send(res, 201, { id: doc.id, version: 1 });
  }
  if (parts[0] === "api" && parts[1] === "documents" && parts[2]) {
    const doc = stub.docs.find((d) => d.id === parts[2]);
    const r = doc && role(doc, uid);
    if (!r) return fail(res, 404, "not_found");
    const rest = parts.slice(3).join("/");
    const edit = r === "owner" || r === "editor";
    if (method === "GET" && rest === "")
      return send(res, 200, doc.text, { etag: `"${doc.version}"`, "x-diagrove-role": r, "x-diagrove-title": title(doc.title) });
    if (method === "PUT" && rest === "" && edit) {
      const tag = req.headers["if-match"];
      if (!tag) return fail(res, 428, "invalid");
      if (tag.replaceAll('"', "") !== String(doc.version))
        return fail(res, 409, "conflict", { current_version: doc.version });
      doc.version += 1;
      doc.text = text;
      return send(res, 200, { version: doc.version });
    }
    if (method === "PATCH" && rest === "" && edit) {
      doc.title = json().title;
      return send(res, 200, meta(doc, r));
    }
    if (method === "DELETE" && rest === "" && r === "owner") {
      stub.docs.splice(stub.docs.indexOf(doc), 1);
      res.writeHead(204);
      return res.end();
    }
    if (method === "GET" && rest === "grants" && edit) return send(res, 200, doc.grants.map(grantJson));
    if (method === "POST" && rest === "grants" && r === "owner") {
      const b = json();
      const u = stub.users.find((x) => x.email === b.email);
      const g = { id: id("g"), email: b.email, user: u?.id ?? null, role: b.role };
      doc.grants.push(g);
      return send(res, 201, grantJson(g));
    }
    if (parts[3] === "grants" && parts[4] && r === "owner") {
      const g = doc.grants.find((x) => x.id === parts[4]);
      if (!g) return fail(res, 404, "not_found");
      if (method === "PATCH") { g.role = json().role; return send(res, 200, grantJson(g)); }
      if (method === "DELETE") { doc.grants.splice(doc.grants.indexOf(g), 1); res.writeHead(204); return res.end(); }
    }
    if (method === "GET" && rest === "links" && r === "owner") return send(res, 200, doc.links.map(linkJson));
    if (method === "POST" && rest === "links" && r === "owner") {
      const b = json();
      const l = { id: id("L"), role: b.role, expires_at: b.expires_at ?? null, revoked: false };
      doc.links.push(l);
      return send(res, 201, linkJson(l));
    }
    if (method === "DELETE" && parts[3] === "links" && r === "owner") {
      const l = doc.links.find((x) => x.id === parts[4]);
      if (l) l.revoked = true;
      res.writeHead(204);
      return res.end();
    }
    return fail(res, 403, "forbidden");
  }
  if (method === "GET" && p === "api/tokens") return send(res, 200, stub.tokens);
  if (method === "POST" && p === "api/tokens") {
    const b = json();
    const t = { id: id("t"), name: b.name, scope: b.scope, documents: b.documents,
                created_at: "2026-12-20T10:00:00Z", last_used_at: null, expires_at: b.expires_at ?? null };
    stub.tokens.push(t);
    return send(res, 201, { ...t, token: `dgv_${Buffer.from(t.id + "-secret-value-for-check").toString("base64url")}` });
  }
  if (method === "DELETE" && parts[1] === "tokens") {
    stub.tokens = stub.tokens.filter((t) => t.id !== parts[2]);
    res.writeHead(204);
    return res.end();
  }
  if (method === "POST" && p === "api/me/export") {
    res.writeHead(200, { "content-type": "application/zip" });
    return res.end(Buffer.from("PK\x03\x04stub-export"));
  }
  if (method === "DELETE" && p === "api/me") {
    if (json().confirm_email !== user.email) return fail(res, 422, "invalid");
    stub.sessions.delete(sid);
    res.writeHead(204);
    return res.end();
  }
  return fail(res, 404, "not_found");
}

/// `/s/{link}`: a view link gets the editor's page; an edit link signs in first
/// (`/?signin=1&return_to=`), then grants edit and goes to `/?doc=<id>`; a dead
/// link is 404.
function shareLink(req, res, linkId) {
  const doc = stub.docs.find((d) => d.links.some((l) => l.id === linkId && !l.revoked));
  const link = doc?.links.find((l) => l.id === linkId);
  if (!link) {
    res.writeHead(404, { "content-type": "text/html" });
    return res.end("<html>This link does not work.</html>"), true;
  }
  if (link.role === "viewer") return false;
  const uid = stub.sessions.get(cookie(req, "diagrove_session"));
  if (!uid) {
    res.writeHead(302, { location: `/?signin=1&return_to=${encodeURIComponent(`/s/${linkId}`)}` });
    return res.end(), true;
  }
  if (!role(doc, uid)) {
    const u = stub.users.find((x) => x.id === uid);
    doc.grants.push({ id: id("g"), email: u.email, user: uid, role: "editor" });
  }
  res.writeHead(302, { location: `/?doc=${doc.id}` });
  return res.end(), true;
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url, "http://x");
  const name = decodeURIComponent(url.pathname);
  if (stub.api && name.startsWith("/s/") && shareLink(req, res, name.slice(3))) return;
  const editorPage = name === "/" || name.startsWith("/s/") || name === "/auth/refused";
  if (stub.api && !editorPage && (name.startsWith("/api/") || name.startsWith("/auth/"))) return api(req, res, url);
  const file = path.join(dist, editorPage ? "index.html" : name);
  try {
    const data = await readFile(file);
    res.writeHead(200, { "content-type": types[path.extname(file)] ?? "application/octet-stream" });
    res.end(data);
  } catch {
    res.writeHead(404, { "content-type": "text/html" });
    res.end("<html>not found</html>");
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const base = option("server", `http://127.0.0.1:${server.address().port}`).replace(/\/?$/, "/");
const real = args.includes("--server");

// ---- the browser ----------------------------------------------------------------

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, acceptDownloads: true });
const page = await context.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
page.on("console", (m) => m.type() === "error" && !m.text().includes("Failed to load resource") && errors.push(m.text()));
const mod = process.platform === "darwin" ? "Meta" : "Control";
const query = renderer === "webgl2" ? "renderer=webgl2" : "";

async function go(p) {
  const sep = p.includes("?") ? "&" : "?";
  await page.goto(base + p.replace(/^\//, "") + (query ? sep + query : ""));
  await page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 60000 });
}
const state = async () => JSON.parse(await page.evaluate(() => window.diagrove.state()));
const account = async () => (await state()).account;
const frames = async (n = 2) => {
  for (let i = 0; i < n; i++) await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
};
const command = async (line) => { await page.evaluate((l) => window.diagrove.command(l), line); await frames(3); };
async function until(test, what, timeout = 15000) {
  const start = Date.now();
  for (;;) {
    const a = await account();
    if (test(a)) return a;
    if (Date.now() - start > timeout) throw new Error(`timed out waiting for ${what}: ${JSON.stringify(a)}`);
    await frames(2);
  }
}
/// Runs a script line that leaves the page (sign-in) and waits for the editor
/// on the page it comes back to.
async function leaveVia(line) {
  await Promise.all([
    page.waitForNavigation({ timeout: 30000 }),
    page.evaluate((l) => window.diagrove.command(l), line),
  ]);
  await page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 60000 });
}
async function shot(name) {
  // Menus and windows fade in; wait out the animation.
  await page.waitForTimeout(400);
  await frames(4);
  await page.screenshot({ path: path.join(out, `${name}.png`) });
}
async function focusCanvas() {
  // A click on empty canvas, low on the page, gives the canvas the keyboard.
  await page.mouse.click(640, 700);
  await frames(2);
}

const results = [];
async function check(name, fn) {
  const before = errors.length;
  try {
    await fn();
    if (errors.length > before) throw new Error(errors.slice(before).join("\n"));
    results.push([name, "pass"]);
  } catch (e) {
    results.push([name, `FAIL ${e.message.split("\n")[0]}`]);
  }
}
const assert = (ok, message) => { if (!ok) throw new Error(message); };

// ---- the checks -----------------------------------------------------------------

if (!real) await check("no server: no account features, local files as before", async () => {
  stub.api = false;
  await go("/");
  const a = await until((a) => a.server !== "Unknown", "server answer");
  assert(a.server === "Absent" && !a.signed_in, JSON.stringify(a));
  await command("open-url samples/" + (await readFirstSample()));
  await page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
  await shot("01-no-server");
  stub.api = true;
});

async function readFirstSample() {
  const { readdir } = await import("node:fs/promises");
  return (await readdir(path.join(dist, "samples")))[0];
}

await check("signed out: sign-in menu lists the providers", async () => {
  await go("/");
  const a = await until((a) => a.server === "Present", "providers");
  assert(!a.signed_in, "signed out at first");
  // Open the account menu at the right end of the menu bar with a real click.
  await page.mouse.click(1280 - 30, 12);
  await shot("02-sign-in-menu");
  await page.mouse.click(640, 400);
  await command("account sign-in");
  await shot("03-sign-in-window");
});

if (!real) await check("sign-in through the provider returns to the page signed in", async () => {
  await leaveVia("account sign-in-with github");
  const a = await until((a) => a.signed_in, "sign-in");
  assert(a.signed_in === "ann@example.com", a.signed_in);
  assert(!(await page.evaluate(() => document.cookie)).includes("diagrove_session"), "cookie is HttpOnly");
  const stored = await page.evaluate(() => [localStorage.length, sessionStorage.length]);
  assert(stored[0] === 0 && stored[1] === 0, "nothing in web storage");
  await page.mouse.click(1280 - 60, 12);
  await shot("04-account-menu");
  await page.mouse.click(640, 400);
});

if (!real) await check("my documents and shared with me, with quota", async () => {
  await command("account close");
  await command("account documents");
  const a = await until((a) => a.owned === 2 && a.shared === 1, "lists");
  assert(a.owned === 2, "owned");
  await shot("05-my-documents");
  await command("account shared");
  await shot("06-shared-with-me");
});

if (!real) await check("open, edit, Ctrl+S saves to the server with If-Match", async () => {
  await command("account close");
  await command("account open d1");
  const a = await until((a) => a.opened?.id === "d1" && !a.busy, "open");
  assert(a.opened.role === "owner" && !a.read_only, JSON.stringify(a.opened));
  assert((await page.evaluate(() => location.search)).includes("doc=d1"), "address shows the document");
  await command("select a");
  await focusCanvas();
  await command("select a");
  await page.keyboard.press("Shift+ArrowRight");
  await frames(3);
  assert((await state()).dirty, "edited");
  await page.keyboard.press(`${mod}+s`);
  await until((a) => a.opened?.version === "2", "saved version");
  const put = stub.seen.findLast((s) => s.method === "PUT");
  assert(put.ifMatch === '"1"' && put.csrf, JSON.stringify(put));
  assert(!(await state()).dirty, "clean after save");
  assert(stub.docs[0].text.includes('x="90"'), "server has the edit");
  await shot("07-saved-to-server");
});

if (!real) await check("409 conflict: message and choices; save mine as a copy", async () => {
  stub.docs[0].version = 9;
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press(`${mod}+s`);
  await until((a) => a.conflict, "conflict");
  await shot("08-conflict");
  const count = stub.docs.length;
  await command("account save-copy");
  await until((a) => !a.conflict && a.opened?.title.endsWith("(copy)"), "copy saved");
  assert(stub.docs.length === count + 1 && stub.docs[0].version === 9, "theirs untouched, copy made");
});

if (!real) await check("share dialog (owner): people, pending, links", async () => {
  await command("account open d1");
  await until((a) => a.opened?.id === "d1" && !a.busy, "open");
  await command("account close");
  await command("account share");
  await until((a) => a.grants.length === 2 && a.links === 1, "grants and links");
  await command("account grant dave@example.com viewer");
  await until((a) => a.grants.some((g) => g.who === "dave@example.com" && g.pending), "pending grant");
  await command("account link viewer");
  await until((a) => a.links === 2, "new link");
  await command("account dismiss");
  await shot("09-share-owner");
});

if (!real) await check("who has access (editor): read-only list, no links", async () => {
  await command("account open d2");
  await until((a) => a.opened?.id === "d2" && a.opened.role === "editor" && !a.busy, "open as editor");
  stub.seen.length = 0;
  await command("account close");
  await command("account share");
  await until((a) => a.grants.length === 1, "grants");
  assert(!stub.seen.some((s) => s.path.endsWith("/links")), "editors do not ask for links");
  await shot("10-share-editor");
});

if (!real) await check("tokens page: create shows the token once, list", async () => {
  await command("account close");
  await command("account tokens");
  await command("account token build agent");
  await until((a) => a.new_token && a.tokens === 1, "token");
  await shot("11-tokens");
});

if (!real) await check("account page: identities, export, delete confirmation", async () => {
  await command("account close");
  await command("account account");
  await command("account delete-email ann@example");
  await shot("12-account");
  const [download] = await Promise.all([
    page.waitForEvent("download", { timeout: 15000 }),
    command("account export"),
  ]);
  assert(download.suggestedFilename() === "diagrove-export.zip", download.suggestedFilename());
});

if (!real) await check("429 says when to retry", async () => {
  stub.limited = 30;
  await command("account documents");
  const a = await until((a) => a.notice?.includes("Try again"), "rate notice").finally(() => (stub.limited = null));
  assert(a.notice === "Too many requests. Try again in 30 seconds.", a.notice);
  await shot("13-rate-limited");
  await command("account dismiss");
});

if (!real) await check("a viewer's document is read-only: a drag moves nothing", async () => {
  stub.nextSignIn = "u2";
  await command("account sign-out");
  await until((a) => !a.signed_in, "signed out");
  await leaveVia("account sign-in-with github");
  await until((a) => a.signed_in === "bob@example.com", "bob");
  await command("account open d1");
  await until((a) => a.opened?.id === "d1" && a.read_only, "read-only");
  await command("panels off");
  await command("fit");
  await frames(4);
  const before = await page.evaluate(() => Array.from(window.diagrove.frame("a")));
  const s = await state();
  const at = (x, y) => [s.canvas_px[0] / s.ppp + (x - s.origin[0]) * s.zoom, s.canvas_px[1] / s.ppp + (y - s.origin[1]) * s.zoom];
  const [x, y] = at(before[0] + before[2] / 2, before[1] + before[3] / 2);
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) await page.mouse.move(x + i * 12, y + i * 6);
  await page.mouse.up();
  await frames(3);
  const after = await page.evaluate(() => Array.from(window.diagrove.frame("a")));
  const st = await state();
  assert(JSON.stringify(before) === JSON.stringify(after) && !st.dirty, "unchanged");
  assert(st.selection.includes("a"), "selected");
  await shot("14-viewer-read-only");
});

if (!real) await check("view link opens read-only signed out", async () => {
  await context.clearCookies();
  await go("/s/L1");
  const a = await until((a) => a.opened?.link === "L1", "link document");
  assert(a.read_only && !a.signed_in, JSON.stringify(a));
  await shot("15-view-link");
});

if (!real) await check("edit link signed out: sign in, then the document with edit access", async () => {
  await context.clearCookies();
  stub.nextSignIn = "u2";
  await go("/s/E1");
  assert((await page.evaluate(() => location.pathname + location.search)) === "/", "address cleaned");
  const a = await until((a) => a.server === "Present" && a.sign_in_window, "sign-in window");
  await shot("17-edit-link-sign-in");
  await leaveVia("account sign-in-with github");
  const b = await until((a) => a.opened?.id === "d3" && !a.busy, "document after sign-in");
  assert(b.opened.role === "editor" && !b.read_only, JSON.stringify(b.opened));
  assert(b.opened.title === "Café architecture", b.opened.title);
});

if (!real) await check("a dead link is a 404", async () => {
  const response = await page.goto(base + "s/nope");
  assert(response.status() === 404, String(response.status()));
});

await check("refused sign-in page says why", async () => {
  await go("/auth/refused?reason=signup_closed");
  const a = await until((a) => a.refused, "refusal");
  assert(a.refused.includes("invitation"), a.refused);
  assert((await page.evaluate(() => location.pathname)) === "/", "address cleaned");
  await shot("16-refused");
});

await browser.close();
server.close();
for (const [name, result] of results) console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
const failed = results.filter(([, r]) => r !== "pass").length;
console.log(`${results.length - failed} of ${results.length} passed (${renderer}); screenshots in ${out}`);
process.exit(failed ? 1 : 0);
