// Drives the editor's account screens end to end against a real diagrove-server,
// with four people signing in through fake identity providers, and takes a
// screenshot of each screen. Unlike account.mjs there is no stub: every check
// goes through the server's HTTP contract (docs/specs/08-collaboration-and-server.md).
//
//   scripts/build-app.sh
//   # a local server with DIAGROVE_STATIC_DIR=dist-editor, signup open, and three
//   # providers that each sign in one fixed person (see crates/server/README.md and
//   # its examples/fake_provider.rs with FAKE_PROVIDER_EMAIL)
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/account-live.mjs --server http://localhost:8090 \
//       --people ann:ann@example.com,bob:bob@example.com,cat:cat@example.com,dan:dan@example.com \
//       [--renderer webgpu|webgl2] [--out DIR]
//
// Each person is `<provider id>:<email>`. The first owns the documents; the second
// is given access by email after signing up; the third is invited by email before
// signing up (a pending grant) and follows an edit link; the fourth provider is
// linked to the first person's account. The second person's account is deleted at
// the end. Never point this at a real instance: it signs in, creates
// tokens and deletes an account.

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
const renderer = option("renderer", "webgpu");
const base = option("server", "http://localhost:8090").replace(/\/?$/, "/");
const host = new URL(base).hostname;
if (!["localhost", "127.0.0.1", "[::1]"].includes(host)) {
  console.error("account-live.mjs signs in and deletes accounts: run it against a local server only");
  process.exit(2);
}
const [A, B, C, D] = option("people", "ann:ann@example.com,bob:bob@example.com,cat:cat@example.com,dan:dan@example.com")
  .split(",")
  .map((p) => { const [provider, email] = p.split(":"); return { provider, email }; });
const out = path.resolve(option("out", path.join(root, "target/browser-tests/account-live", renderer)));
await mkdir(out, { recursive: true });
const samples = path.join(root, "dist-editor/samples");

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const query = renderer === "webgl2" ? "renderer=webgl2" : "";
const mod = process.platform === "darwin" ? "Meta" : "Control";
const errors = [];

/// One browser tab with helpers. Tabs made from the same context share cookies.
async function tab(context, who) {
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(`${who}: ${e}`));
  page.on("console", (m) => {
    // A failed request is reported by the editor itself; the console line adds nothing.
    if (m.type() === "error" && !m.text().includes("Failed to load resource")) errors.push(`${who}: ${m.text()}`);
  });
  const t = { page, who };
  t.ready = () => page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 60000 });
  t.go = async (p) => {
    const sep = p.includes("?") ? "&" : "?";
    await page.goto(base + p.replace(/^\//, "") + (query ? sep + query : ""));
    await t.ready();
  };
  t.frames = async (n = 2) => {
    for (let i = 0; i < n; i++) await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
  };
  t.state = async () => JSON.parse(await page.evaluate(() => window.diagrove.state()));
  t.account = async () => (await t.state()).account;
  t.command = async (line) => { await page.evaluate((l) => window.diagrove.command(l), line); await t.frames(3); };
  t.until = async (test, what, timeout = 15000) => {
    const start = Date.now();
    for (;;) {
      const a = await t.account();
      if (test(a)) return a;
      if (Date.now() - start > timeout) {
        delete a.new_token_value;
        throw new Error(`${who}: timed out waiting for ${what}: ${JSON.stringify(a)}`);
      }
      await t.frames(2);
    }
  };
  /// Runs a script line that leaves the page (sign-in), and waits for the editor
  /// on the page it comes back to.
  t.leaveVia = async (line) => {
    // Mark this page, then wait for a page without the mark: the provider's
    // redirects end on a fresh load of the editor.
    await page.evaluate(() => { window.__leaving = true; });
    await page.evaluate((l) => window.diagrove.command(l), line);
    const start = Date.now();
    for (;;) {
      try {
        const done = await page.evaluate(() => !window.__leaving && typeof window.diagrove?.state === "function" && !!window.diagrove.state());
        if (done) return;
      } catch {
        // The page is navigating.
      }
      if (Date.now() - start > 30000) throw new Error(`${who}: no page came back after ${line}`);
      await page.waitForTimeout(100);
    }
  };
  t.signIn = async (person) => {
    await t.until((a) => a.server === "Present", "providers");
    await t.leaveVia(`account sign-in-with ${person.provider}`);
    return t.until((a) => a.signed_in === person.email, `signed in as ${person.email}`);
  };
  t.shot = async (name) => {
    // Menus and windows fade in; wait out the animation.
    await page.waitForTimeout(400);
    await t.frames(4);
    await page.screenshot({ path: path.join(out, `${name}.png`) });
  };
  t.focusCanvas = async () => { await page.mouse.click(640, 700); await t.frames(2); };
  /// Moves the selected cell one grid step with the keyboard, an edit through
  /// the canvas's own key handling.
  t.nudge = async (key = "Shift+ArrowRight") => {
    await t.focusCanvas();
    await t.command("select-all");
    await page.keyboard.press(key);
    await t.frames(3);
    if (!(await t.state()).dirty) throw new Error(`${who}: the edit did not mark the document unsaved`);
  };
  t.save = async () => { await page.keyboard.press(`${mod}+s`); await t.frames(2); };
  /// Calls the API with this tab's cookies, as the page would.
  t.api = async (method, p, body, headers = {}) => {
    const me = await page.request.get(base + "api/me");
    const csrf = me.ok() ? (await me.json()).csrf : null;
    return page.request.fetch(base + p.replace(/^\//, ""), {
      method, data: body, headers: { ...(csrf ? { "X-Diagrove-CSRF": csrf } : {}), ...headers },
    });
  };
  return t;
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
const contexts = [];
const newContext = async () => {
  const c = await browser.newContext({ viewport: { width: 1280, height: 800 }, acceptDownloads: true });
  contexts.push(c);
  return c;
};

const annContext = await newContext();
const ann = await tab(annContext, "ann");
const sample = (await import("node:fs/promises")).readdir(samples).then((f) => f.sort()[0]);
let doc = null; // the shared document's id
let doc2 = null; // the edit-link document's id
let viewLink = null;
let editLink = null;

// ---- signed out and signing in ---------------------------------------------------

await check("signed out: the menu lists the server's providers", async () => {
  await ann.go("/");
  const a = await ann.until((a) => a.server === "Present", "providers");
  assert(!a.signed_in, "signed out at first");
  await ann.page.mouse.click(1280 - 30, 12);
  await ann.shot("01-sign-in-menu");
  await ann.page.keyboard.press("Escape");
  await ann.command("account sign-in");
  await ann.shot("02-sign-in-window");
  await ann.command("account close");
});

await check("sign-in through the provider comes back signed in; cookie HttpOnly", async () => {
  await ann.signIn(A);
  assert(!(await ann.page.evaluate(() => document.cookie)).includes("diagrove"), "session cookie visible to scripts");
  const stored = await ann.page.evaluate(() => [localStorage.length, sessionStorage.length]);
  assert(stored[0] === 0 && stored[1] === 0, `web storage used: ${stored}`);
  await ann.page.mouse.click(1280 - 60, 12);
  await ann.shot("03-account-menu");
  await ann.page.keyboard.press("Escape");
});

await check("save a local file to the server; My documents lists it", async () => {
  await ann.command("open-url samples/" + (await sample));
  await ann.page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
  await ann.command("account save-as Release plan");
  const a = await ann.until((a) => a.opened && !a.busy, "created");
  doc = a.opened.id;
  assert(a.opened.title === "Release plan" && a.opened.role === "owner", JSON.stringify(a.opened));
  assert((await ann.page.evaluate(() => location.search)).includes(`doc=${doc}`), "address shows the document");
  await ann.command("account documents");
  await ann.until((a) => a.owned_ids.includes(doc), "listed");
  await ann.shot("04-my-documents");
  await ann.command("account close");
});

/// The frame `[x, y, w, h, rotation]` of the first cell, as the canvas draws it.
const firstFrame = (t) => t.page.evaluate(() => JSON.parse(window.diagrove.cells())[0].frame);
/// Waits until the document is edited live and every local edit is acknowledged.
const liveSaved = (t, what = "live and saved") =>
  t.until((a) => a.live.phase === "Open" && a.live.status === "Saved" && a.live.unsaved === 0 && !a.busy, what);
/// The server's `.drawio` text of the shared document (reading it seals the live edits).
const serverText = async (t, id) => {
  const r = await t.api("GET", `api/documents/${id}`);
  assert(r.ok(), `GET document answered ${r.status()}`);
  return r.text();
};

await check("a saved document goes live: an edit is saved by acks, Ctrl+S sends no PUT", async () => {
  await liveSaved(ann, "live after saving to the server");
  const before = await serverText(ann, doc);
  const puts = [];
  const onRequest = (r) => r.method() === "PUT" && puts.push(r.url());
  ann.page.on("request", onRequest);
  await ann.nudge();
  await ann.save();
  await liveSaved(ann);
  assert(!(await ann.state()).dirty, "clean after the acks");
  assert((await serverText(ann, doc)) !== before, "the server's text does not have the edit");
  ann.page.off("request", onRequest);
  assert(puts.length === 0, `PUT sent on a live document: ${puts.join()}`);
  await ann.shot("05-saved");
});

await check("an edit and Ctrl+S in the same frame: the server has the edit", async () => {
  const before = await serverText(ann, doc);
  await ann.focusCanvas();
  await ann.command("select-all");
  // No frame in between: both keys reach the editor in one frame.
  await ann.page.keyboard.press("Shift+ArrowLeft");
  await ann.page.keyboard.press(`${mod}+s`);
  await ann.frames(4);
  await liveSaved(ann);
  assert(!(await ann.state()).dirty, "unsaved after the acks");
  assert((await serverText(ann, doc)) !== before, "the edit did not reach the server");
});

await check("rename through the API's PATCH; title shows", async () => {
  await ann.command("account rename Release plan v2");
  await ann.until((a) => a.opened.title === "Release plan v2" && !a.busy, "renamed");
  const r = await ann.api("GET", "api/documents?scope=owned");
  assert((await r.json()).some((d) => d.id === doc && d.title === "Release plan v2"), "server title");
});

// ---- sharing ---------------------------------------------------------------------

const bobContext = await newContext();
const bob = await tab(bobContext, "bob");

await check("second person signs up", async () => {
  await bob.go("/");
  await bob.signIn(B);
});

await check("share dialog (owner): add a person, a pending email, view and edit links", async () => {
  await ann.command("account share");
  await ann.until((a) => !a.busy, "share loaded");
  await ann.command(`account grant ${B.email} editor`);
  await ann.until((a) => a.grants.some((g) => g.who.includes(B.email) && !g.pending), "grant to bob");
  await ann.command(`account grant ${C.email} viewer`);
  await ann.until((a) => a.grants.some((g) => g.who.includes(C.email) && g.pending), "pending grant to cat");
  await ann.command("account link viewer");
  await ann.until((a) => a.link_list.some((l) => l.role === "viewer"), "view link");
  const a = await ann.account();
  viewLink = a.link_list.find((l) => l.role === "viewer");
  assert(viewLink.url.startsWith(base + "s/"), viewLink.url);
  await ann.shot("06-share-owner");
});

await check("change a grant's role and remove one", async () => {
  const g = (await ann.account()).grants.find((g) => g.who.includes(C.email));
  await ann.command(`account change-grant ${g.id} editor`);
  await ann.until((a) => a.grants.find((x) => x.id === g.id)?.role === "editor", "role changed");
  await ann.command(`account change-grant ${g.id} viewer`);
  await ann.until((a) => a.grants.find((x) => x.id === g.id)?.role === "viewer", "role back");
  await ann.command("account grant temp@example.com viewer");
  await ann.until((a) => a.grants.some((x) => x.who.includes("temp@example.com")), "temp grant");
  const t = (await ann.account()).grants.find((x) => x.who.includes("temp@example.com"));
  await ann.command(`account remove-grant ${t.id}`);
  await ann.until((a) => !a.grants.some((x) => x.id === t.id), "temp removed");
  await ann.command("account close");
});

await check("Shared with me: the editor opens it with edit rights", async () => {
  await bob.command("account shared");
  await bob.until((a) => a.shared_ids.includes(doc), "shared list");
  await bob.shot("07-shared-with-me");
  await bob.command("account close");
  await bob.command(`account open ${doc}`);
  const a = await bob.until((a) => a.opened?.id === doc && !a.busy, "opened");
  assert(a.opened.role === "editor" && !a.read_only, JSON.stringify(a.opened));
  await bob.command("account share");
  await bob.until((a) => a.grants.length >= 1 && !a.busy, "who has access");
  await bob.shot("08-share-editor");
  await bob.command("account close");
});

await check("two people edit live: each sees the other and the other's edit", async () => {
  await bob.until((a) => a.live.phase === "Open" && a.live.participants.length === 1, "bob sees ann");
  await ann.until((a) => a.live.participants.length === 1, "ann sees bob");
  const seen = async (t, from, what) => {
    const start = Date.now();
    for (;;) {
      const f = await firstFrame(t);
      if (f[0] !== from[0] || f[1] !== from[1]) return f;
      assert(Date.now() - start < 10000, what);
      await t.frames(2);
    }
  };
  let at = await firstFrame(bob);
  await ann.nudge("Shift+ArrowDown");
  await liveSaved(ann);
  at = await seen(bob, at, "bob does not see ann's move");
  assert(JSON.stringify(at) === JSON.stringify(await firstFrame(ann)), "bob and ann differ after ann's move");
  await bob.nudge("Shift+ArrowUp");
  await liveSaved(bob);
  await seen(ann, at, "ann does not see bob's move");
  assert(JSON.stringify(await firstFrame(ann)) === JSON.stringify(await firstFrame(bob)), "ann and bob differ after bob's move");
  assert(!(await ann.account()).conflict && !(await bob.account()).conflict, "a conflict was reported");
  // Presence: bob's pointer and selection reach ann.
  await bob.page.mouse.move(700, 400);
  await bob.frames(4);
  await bob.page.mouse.move(720, 420);
  await ann.until((a) => a.live.participants[0]?.presence, "ann gets bob's presence");
  await ann.frames(6);
  await ann.shot("09-two-people-live");
});

await check("two tabs of one person edit live", async () => {
  const second = await tab(annContext, "ann-2");
  await second.go(`/?doc=${doc}`);
  await second.until((a) => a.opened?.id === doc && a.live.phase === "Open" && !a.busy, "second tab live");
  const at = await firstFrame(ann);
  await second.nudge("Shift+ArrowLeft");
  await liveSaved(second);
  const start = Date.now();
  while (JSON.stringify(await firstFrame(ann)) === JSON.stringify(at)) {
    assert(Date.now() - start < 10000, "the first tab does not see the second tab's move");
    await ann.frames(2);
  }
  assert(JSON.stringify(await firstFrame(ann)) === JSON.stringify(await firstFrame(second)), "the two tabs differ");
  await second.page.close();
});

await check("version history: the live edits are listed, one is named and restored", async () => {
  await ann.command("live history");
  await ann.until((a) => a.live.history_open && a.live.history.length >= 2, "history listed");
  await ann.command("live name Before review");
  await ann.until((a) => a.live.history[0].name === "Before review", "named");
  await ann.shot("10-history");
  const at = await firstFrame(bob);
  const oldest = (await ann.account()).live.history.at(-1).version;
  await ann.command(`live restore ${oldest}`);
  await ann.until((a) => a.live.history[0].kind === "restore", "restored");
  const start = Date.now();
  while (JSON.stringify(await firstFrame(bob)) === JSON.stringify(at)) {
    assert(Date.now() - start < 10000, "bob does not see the restore");
    await bob.frames(2);
  }
  assert(JSON.stringify(await firstFrame(ann)) === JSON.stringify(await firstFrame(bob)), "ann and bob differ after the restore");
  await ann.command("account close");
});

// ---- links ----------------------------------------------------------------------

await check("view link signed out: read-only, a drag moves nothing", async () => {
  const anon = await tab(await newContext(), "anon");
  await anon.go(new URL(viewLink.url).pathname);
  const a = await anon.until((a) => a.opened?.link && !a.busy, "link document");
  assert(a.read_only && !a.signed_in, JSON.stringify(a));
  await anon.command("select-all");
  await anon.page.keyboard.press("Shift+ArrowRight");
  await anon.frames(3);
  assert(!(await anon.state()).dirty, "read-only document changed");
  await anon.shot("11-view-link-signed-out");
});

await check("edit link signed out: sign in, then edit access", async () => {
  await ann.command("open-url samples/" + (await sample));
  await ann.page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
  await ann.command("account save-as Edit link doc");
  const a = await ann.until((a) => a.opened && a.opened.id !== doc && !a.busy, "second doc");
  doc2 = a.opened.id;
  await ann.command("account share");
  await ann.until((a) => !a.busy, "share loaded");
  await ann.command("account link editor");
  await ann.until((a) => a.link_list.some((l) => l.role === "editor"), "edit link");
  editLink = (await ann.account()).link_list.find((l) => l.role === "editor");
  await ann.command("account close");

  const catContext = await newContext();
  const cat = await tab(catContext, "cat");
  await cat.go(new URL(editLink.url).pathname);
  await cat.until((a) => a.server === "Present" && a.sign_in_window, "sign-in window");
  await cat.shot("12-edit-link-sign-in");
  await cat.leaveVia(`account sign-in-with ${C.provider}`);
  const b = await cat.until((a) => a.opened?.id === doc2 && !a.busy, "document after sign-in");
  assert(b.opened.role === "editor" && !b.read_only, JSON.stringify(b.opened));
  // Cat was invited by email before signing up: the pending grant is now theirs.
  await cat.command("account shared");
  await cat.until((a) => a.shared_ids.includes(doc) && a.shared_ids.includes(doc2), "pending grant and link grant");
  await cat.shot("13-pending-grant-claimed");
  await cat.command("account close");
});

await check("revoked view link stops working", async () => {
  await ann.command(`account open ${doc}`);
  await ann.until((a) => a.opened?.id === doc && !a.busy, "open");
  await ann.command("account share");
  await ann.until((a) => a.link_list.some((l) => l.id === viewLink.id), "links");
  await ann.command(`account revoke-link ${viewLink.id}`);
  await ann.until((a) => !a.link_list.some((l) => l.id === viewLink.id && !l.revoked), "revoked");
  await ann.command("account close");
  const anon = await tab(await newContext(), "anon-2");
  const response = await anon.page.goto(viewLink.url);
  console.log(`info  a revoked view link answers ${response.status()}`);
  if (response.status() === 200) {
    await anon.ready();
    const a = await anon.until((a) => !a.busy && a.server !== "Unknown", "link answer");
    assert(!a.opened, `revoked link still opens: ${JSON.stringify(a.opened)}`);
    await anon.shot("14-revoked-link");
  } else {
    assert(response.status() === 404, `status ${response.status()}`);
  }
});

// ---- tokens ---------------------------------------------------------------------

await check("tokens page: create shows the token once, it works, revoke stops it", async () => {
  await ann.command("account tokens");
  await ann.command("account token-edit Build agent");
  const a = await ann.until((a) => a.new_token && a.tokens === 1, "token");
  const secret = a.new_token_value;
  await ann.shot("15-tokens-new");
  const anon = await browser.newContext();
  contexts.push(anon);
  const use = () => anon.request.get(base + "api/documents?scope=owned", { headers: { authorization: `Bearer ${secret}` } });
  let r = await use();
  assert(r.status() === 200, `token refused: ${r.status()}`);
  await ann.command("account close");
  await ann.command("account tokens");
  const b = await ann.until((a) => !a.new_token && a.tokens === 1, "listed");
  await ann.shot("16-tokens-list");
  await ann.command(`account revoke-token ${b.token_ids[0]}`);
  await ann.until((a) => a.tokens === 0, "revoked");
  r = await use();
  assert(r.status() === 401, `revoked token still answers ${r.status()}`);
  await ann.command("account close");
});

// ---- account ----------------------------------------------------------------------

if (D) await check("link another provider: comes back to the open document", async () => {
  await ann.command(`account open ${doc}`);
  await ann.until((a) => a.opened?.id === doc && !a.busy, "open");
  await ann.leaveVia(`account link-provider ${D.provider}`);
  const a = await ann.until((a) => a.opened?.id === doc && !a.busy && a.signed_in === A.email, "back on the document");
  assert(a.identities === 2, `identities: ${a.identities}`);
  await ann.command("account account");
  await ann.until((a) => !a.busy, "account loaded");
  await ann.shot("17a-account-linked");
  await ann.command("account close");
});

await check("account page: export downloads a zip of the documents", async () => {
  await ann.command("account account");
  await ann.until((a) => !a.busy, "account loaded");
  await ann.shot("17-account");
  const [download] = await Promise.all([
    ann.page.waitForEvent("download", { timeout: 30000 }),
    ann.command("account export"),
  ]);
  const file = await download.path();
  const bytes = await readFile(file);
  assert(bytes.subarray(0, 2).toString() === "PK", "not a zip");
  assert(bytes.length > 1000, `export is ${bytes.length} bytes`);
  assert(download.suggestedFilename().endsWith(".zip"), download.suggestedFilename());
  await ann.command("account close");
});

await check("delete a document from My documents", async () => {
  // A third document, made through the API so the open one stays open.
  const made = await ann.api("POST", "api/documents", await readFile(path.join(samples, await sample)), {
    "X-Diagrove-Title": "To delete", "Content-Type": "application/xml",
  });
  assert(made.ok(), `creating a document answered ${made.status()}`);
  const copy = (await made.json()).id;
  await ann.command("account documents");
  await ann.until((a) => a.owned_ids.includes(copy), "list");
  await ann.command(`account delete-document ${copy}`);
  await ann.until((a) => !a.owned_ids.includes(copy) && !a.busy, "deleted");
  await ann.command("account close");
});

await check("account deletion: typed email, signed out, sign-in refused", async () => {
  await bob.command("account account");
  await bob.until((a) => !a.busy, "account loaded");
  await bob.command(`account delete-email ${B.email}`);
  await bob.shot("18-account-delete-typed");
  await bob.command("account delete-account");
  await bob.until((a) => !a.signed_in, "signed out after deletion", 30000);
  await bob.shot("19-account-deleted");
  // The deleted person's documents and grants are gone for the owner too.
  await ann.command(`account open ${doc}`);
  await ann.until((a) => a.opened?.id === doc && !a.busy, "open");
  await ann.command("account share");
  const g = await ann.until((a) => !a.busy, "grants");
  console.log(`info  after deletion the owner sees: ${g.grants.map((x) => `${x.who} ${x.role}${x.pending ? " pending" : ""}`).join(", ")}`);
  await ann.command("account close");
  // Signing in again within the grace period is refused (08: disabled).
  await bob.go("/");
  await bob.until((a) => a.server === "Present", "providers");
  await bob.leaveVia(`account sign-in-with ${B.provider}`);
  const r = await bob.until((a) => a.refused || a.signed_in, "refusal");
  await bob.shot("20-deleted-sign-in-refused");
  assert(!r.signed_in, `deleted account signed in again: ${r.signed_in}; ann sees grants ${JSON.stringify(g.grants)}`);
});

await check("sign out", async () => {
  await ann.command("account sign-out");
  await ann.until((a) => !a.signed_in, "signed out");
  const r = await ann.page.request.get(base + "api/me");
  assert(r.status() === 401, `api/me after sign-out: ${r.status()}`);
});

for (const c of contexts) await c.close();
await browser.close();
for (const [name, result] of results) console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
const failed = results.filter(([, r]) => r !== "pass").length;
console.log(`${results.length - failed} of ${results.length} passed (${renderer}); screenshots in ${out}`);
process.exit(failed ? 1 : 0);
