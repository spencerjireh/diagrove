// EV-31, the editor judge (docs/specs/12-evals.md, C12): drives a built editor in
// headless Chromium against the scripted sync server of this crate and checks what
// the editor does on each message and close code of docs/specs/08 ("Sync protocol
// contract", "Presence", "Version history"). Written from 08, 10-ui and 12-evals
// alone; it does not read the editor's sources or the real server.
//
//   cargo build -p diagrove-editorjudge
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/editorjudge/browser/judge.mjs --editor dist-editor [--renderer webgpu|webgl2]
//   ... --reference [--fault NAME]      the judge's reference client instead of an editor
//   ... --all-faults                    the reference passes; each seeded fault fails a case
//   options: --only case,case  --long (adds the 20 s keepalive case)  --out DIR  --jobs N
//
// Exit status 0 when every judged case passes (with --all-faults: when the clean
// reference passes and every fault fails at least one case).

import { spawn, execFileSync } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const flag = (name) => args.includes(`--${name}`);
const renderer = option("renderer", "webgpu");
const editorDir = option("editor", null);
const reference = flag("reference") || flag("all-faults");
if (!editorDir && !reference) {
  console.error("usage: judge.mjs --editor <built editor dir> | --reference [--fault NAME] | --all-faults");
  process.exit(2);
}
const only = option("only", null)?.split(",");
const long = flag("long");
const out = path.resolve(option("out", path.join(root, "target/editorjudge", reference ? "reference" : renderer)));
await mkdir(out, { recursive: true });

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// The seeded faults of the reference client (reference/reference.js); each removes
// one behaviour 08 asks for.
const FAULTS = [
  "no-subprotocol", "hello-keeps-vv-null", "send-before-welcome", "presence-unthrottled",
  "wrong-peer", "seq-from-zero", "saved-before-ack", "ignore-nack", "no-grace", "grace-forever",
  "no-unsaved-count", "edit-while-readonly", "no-backoff", "reset-replays", "reset-keeps-replica",
  "no-reset-notice", "role-ignored", "reconnect-after-fatal", "no-unload-prompt", "ctrl-s-puts",
  "remote-ignored", "no-meta-after-refusal",
];

// Cases that 08 and 10-ui do not decide closely enough to judge (listed in the
// report and the README, never counted as passes).
const NOT_JUDGED = [
  ["others' cursors, selections and labels drawn from presence, join and leave", "10-ui Collaboration names them; no state of the editor is specified to read them from, and EV-31 cannot read the canvas"],
  ["follow mode", "10-ui Collaboration: how it is started and what it shows is not specified"],
  ["agents shown distinctly from people", "10-ui Collaboration: not specified how"],
  ["history panel: list, name, restore from the editor", "10-ui has no history panel section yet; the server side of a restore reaching the editor is judged (remote-edit)"],
  ["what Ctrl+S shows on a live document", "TRACKER M3-24 says it waits for acks; 10-ui does not say what is shown (that no PUT is sent is judged)"],
  ["the wording of notices", "08 says what they say only as 'sign in again', 'access removed', 'reload' and 'how many changes are not yet saved'; only those are judged, and for 4403 and 4413 only that a notice appears"],
  ["stopping after a refused upgrade whose meta answers 404", "08 says the editor learns the reason from meta; what it does next is not stated for refusals (only for close codes)"],
  ["the backoff tail (16 s, then 30 s) and the 45 s silent-socket rule", "real time; the first five delays and the restart after welcome are judged"],
];

// ---- the scripted server ---------------------------------------------------------

function buildServer() {
  execFileSync("cargo", ["build", "-q", "-p", "diagrove-editorjudge"], { cwd: root, stdio: "inherit" });
  return path.join(root, "target/debug/diagrove-editorjudge");
}

async function startServer(bin) {
  const argv = editorDir && !reference ? ["--static", path.resolve(editorDir)] : [];
  const child = spawn(bin, argv, { stdio: ["ignore", "pipe", "inherit"] });
  const line = await new Promise((resolve, reject) => {
    const rl = createInterface({ input: child.stdout });
    rl.once("line", resolve);
    child.once("exit", (c) => reject(new Error(`server exited ${c}`)));
  });
  const base = line.replace(/^listening /, "").trim() + "/";
  return { child, base };
}

// ---- one run: every case against one client ---------------------------------------

async function run(browser, bin, fault, { failFast = false, quiet = false } = {}) {
  const { child, base } = await startServer(bin);
  const ctl = async (route, body = {}) =>
    (await fetch(`${base}judge/${route}`, { method: "POST", body: JSON.stringify(body) })).json();
  const logFrom = async (after) => (await fetch(`${base}judge/log?after=${after}`)).json();
  const mark = async () => (await logFrom(1e9)).next;
  const serverNow = async () => (await logFrom(1e9)).now;
  const doc = async () => (await fetch(`${base}judge/doc`)).json();
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const entries = async (from, kind) => (await logFrom(from)).entries.filter((e) => !kind || e.kind === kind);
  async function waitFor(from, test, timeout, what) {
    const end = Date.now() + timeout;
    for (;;) {
      const found = (await logFrom(from)).entries.find(test);
      if (found) return found;
      if (Date.now() > end) return null;
      await sleep(100);
    }
  }

  const results = [];
  const say = (s) => { if (!quiet) console.log(s); };

  /// Opens the client on the document with a fresh server state; returns helpers.
  async function open(caseName) {
    await ctl("reset");
    const from = await mark();
    const context = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    await context.addCookies([{ name: "diagrove_session", value: "judge-session", url: base }]);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e)));
    const t = { page, context, from, dialogs: [], errors };
    page.on("dialog", (d) => { t.dialogs.push({ type: d.type(), at: Date.now() }); d.dismiss().catch(() => {}); });
    const q = new URLSearchParams({ doc: "d1" });
    if (fault) q.set("fault", fault);
    if (!reference && renderer === "webgl2") q.set("renderer", "webgl2");
    await page.goto(`${base}?${q}`);
    await page.waitForFunction(() => typeof window.diagrove?.state === "function" && !!window.diagrove.state(), null, { timeout: 60000 });
    t.state = async () => JSON.parse(await page.evaluate(() => window.diagrove.state()));
    t.command = async (line) => { await page.evaluate((l) => window.diagrove.command(l), line); await sleep(100); };
    t.welcome = await waitFor(from, (e) => e.kind === "welcome", 30000);
    await sleep(800);
    // Notices: every string under a key named like "notice" anywhere in the state,
    // polled so that a notice that goes away after 4 s (10-ui) is still seen.
    t.notices = [];
    t.watch = setInterval(async () => {
      try {
        const s = await t.state();
        const found = [];
        const walk = (v, k) => {
          if (typeof v === "string" && /notice/i.test(k ?? "")) found.push(v);
          else if (v && typeof v === "object") for (const [kk, vv] of Object.entries(v)) walk(vv, kk);
        };
        walk(s);
        for (const n of found) if (!t.notices.some((x) => x.text === n)) t.notices.push({ text: n, at: Date.now() });
      } catch { /* the page is closing */ }
    }, 100);
    t.noticeSince = (at) => t.notices.filter((n) => n.at >= at);
    /// Moves the element one step right as a person would (10-ui: arrow keys move by 1;
    /// presses 400 ms apart are separate undo steps).
    t.edit = async () => {
      await t.command("select a");
      await page.mouse.click(640, 700);
      await t.command("select a");
      await page.keyboard.press("ArrowRight");
      await sleep(600);
    };
    t.close = async () => { clearInterval(t.watch); await context.close().catch(() => {}); };
    return t;
  }

  async function judge(name, cite, body) {
    if (only && !only.includes(name)) return;
    const checks = [];
    const check = (what, ok, detail = "") => {
      checks.push({ what, ok: !!ok, detail: ok ? "" : String(detail) });
    };
    const skip = (what, why) => checks.push({ what, ok: null, detail: why });
    let t;
    try {
      t = await open(name);
      if (!t.welcome) check("the client connects and is welcomed", false, "no welcome within 30 s");
      else await body(t, check, skip);
    } catch (e) {
      check("the case ran to the end", false, e.stack ?? e);
    } finally {
      await t?.close();
    }
    const failed = checks.filter((c) => c.ok === false);
    results.push({ name, cite, pass: failed.length === 0, checks });
    say(`${failed.length ? "FAIL" : "pass"} ${name} (${cite})`);
    for (const c of checks) {
      if (c.ok === false) say(`     x ${c.what}: ${c.detail}`);
      else if (c.ok === null) say(`     - not judged: ${c.what}: ${c.detail}`);
    }
    if (failed.length && failFast) throw new Stop();
  }
  class Stop extends Error {}

  const updatesOf = (list, sock) => list.filter((e) => e.kind === "update" && (sock === undefined || e.sock === sock));

  try {
    await judge("upgrade-and-hello", "08 Route and authentication; Handshake 1", async (t, check, skip) => {
      const all = await entries(t.from);
      const probes = all.filter((e) => e.kind === "probe");
      if (probes.length)
        skip("plain requests to the sync route before the upgrade", `${probes.length} seen (${probes.map((p) => p.method).join(", ")}); 08 neither asks for nor forbids them`);
      const up = all.find((e) => e.kind === "upgrade" && e.websocket);
      check("the upgrade offers diagrove-sync.1", up?.protocols?.includes("diagrove-sync.1"), JSON.stringify(up?.protocols));
      check("the upgrade carries the page's Origin", up?.origin && up.origin === up.expected_origin, `${up?.origin} vs ${up?.expected_origin}`);
      check("the upgrade is to /api/documents/d1/sync", up?.path === "/api/documents/d1/sync", up?.path);
      const sock = t.welcome.sock;
      const first = all.find((e) => e.sock === sock && ["hello", "presence", "update", "violation", "ping"].includes(e.kind));
      check("the first frame is hello", first?.kind === "hello", first?.kind);
      const h = first?.message ?? {};
      check("hello: protocol 1, vv and peer null on a first open", h.protocol === 1 && h.vv === null && h.peer === null, JSON.stringify(h));
      check("hello: client is a string of at most 100 characters", typeof h.client === "string" && h.client.length <= 100, JSON.stringify(h.client));
    });

    await judge("updates-under-peer", "08 Frames; Peers; Updates, acks and nacks", async (t, check) => {
      await t.edit();
      await t.edit();
      const ups = updatesOf(await entries(t.from));
      check("two update frames", ups.length === 2, `${ups.length} update frames`);
      check("seq is 1 for the first update frame on the socket", ups[0]?.seq === 1, ups[0]?.seq);
      check("seq increases by exactly 1", ups.every((u) => u.seq === u.expected_seq), JSON.stringify(ups.map((u) => [u.seq, u.expected_seq])));
      check("update bytes are Loro updates, never a snapshot", ups.every((u) => u.update), "");
      check("every change is under the peer from welcome", ups.every((u) => u.peer_ok && u.authors.every((a) => a === t.welcome.peer)), JSON.stringify(ups.map((u) => u.authors)));
      check("the server has both moves (x = 82)", (await doc()).x === 82, (await doc()).x);
    });

    await judge("remote-edit", "08 Updates (broadcast), Handshake (both sides stream); Version history, Restore", async (t, check) => {
      await ctl("move", { x: 300, y: 200 });
      await sleep(1000);
      await t.edit();
      let x = (await doc()).x;
      check("an edit after a remote move starts from it (x = 301)", x === 301, `x = ${x}`);
      await ctl("restore", { version: 1 });
      await sleep(1000);
      await t.edit();
      x = (await doc()).x;
      check("an edit after a restore made elsewhere starts from the restored state (x = 81)", x === 81, `x = ${x}`);
    });

    await judge("saved-after-acks", "08 Reconnect and grace ('Saved' only when every local update has been acknowledged); 10-ui status bar", async (t, check) => {
      check("saved before any edit", !(await t.state()).dirty, "dirty");
      await ctl("mode", { hold_acks: true });
      const from = await mark();
      await t.edit();
      await sleep(1000);
      const held = updatesOf(await entries(from)).filter((u) => u.result === "held");
      check("the edit was sent and its ack held", held.length >= 1, `${held.length}`);
      check("not shown as saved while the ack is outstanding", (await t.state()).dirty, "shown as saved");
      await ctl("release");
      let clean = false;
      for (let i = 0; i < 20 && !clean; i++) { await sleep(100); clean = !(await t.state()).dirty; }
      check("shown as saved within 2 s of the ack", clean, "still unsaved");
    });

    await judge("nack", "08 Updates, acks and nacks (nack gap: resend updates_since(vv))", async (t, check) => {
      await ctl("mode", { nack_next: true });
      const from = await mark();
      await t.edit();
      const nacked = await waitFor(from, (e) => e.kind === "update" && e.result === "nack", 3000);
      check("the update was nacked", nacked, "no nack");
      const resent = await waitFor(from, (e) => e.kind === "update" && e.result === "ack", 3000);
      check("the client resent what the server lacked, and it was acked", resent, "nothing acked after the nack");
      check("the server has the move (x = 81)", (await doc()).x === 81, (await doc()).x);
    });

    await judge("role", "08 Roles during a session; 10-ui Read-only", async (t, check) => {
      await ctl("role", { role: "viewer" });
      await sleep(1000);
      const from = await mark();
      await t.edit();
      await sleep(1500);
      const sent = updatesOf(await entries(from));
      check("no update sent after the role was lowered to viewer", sent.length === 0, `${sent.length} update(s), results ${sent.map((u) => u.result)}`);
      await ctl("role", { role: "editor" });
      await sleep(1000);
      await t.edit();
      await sleep(500);
      check("editable again after the role was raised (x = 81)", (await doc()).x === 81, (await doc()).x);
    });

    await judge("ctrl-s", "TRACKER M3-24 (Ctrl+S waits for acks instead of a PUT); 08 Whole-document saves", async (t, check, skip) => {
      await t.edit();
      const from = await mark();
      const downloads = [];
      t.page.on("download", (d) => downloads.push(d.suggestedFilename()));
      await t.page.keyboard.press(`${process.platform === "darwin" ? "Meta" : "Control"}+s`);
      await sleep(2000);
      const puts = (await entries(from, "http")).filter((e) => e.method === "PUT");
      check("no PUT on a live document", puts.length === 0, `${puts.length} PUT`);
      check("no download either", downloads.length === 0, downloads.join(", "));
      skip("what Ctrl+S shows", "not specified by 10-ui");
    });

    await judge("presence", "08 Presence; 12-evals EV-31 (presence at most 20 per second)", async (t, check, skip) => {
      const from = await mark();
      for (let i = 0; i < 150; i++) {
        await t.page.mouse.move(300 + (i % 50) * 8, 300 + Math.floor(i / 50) * 20);
        await sleep(8);
      }
      await sleep(500);
      const sent = await entries(from, "presence");
      if (sent.length === 0) {
        skip("presence rate and shape", "the client sent no presence while the pointer moved (08 does not require it)");
        return;
      }
      check("every presence message has the shape of 08", sent.every((p) => p.ok), JSON.stringify(sent.find((p) => !p.ok)?.message));
      let most = 0;
      for (const p of sent) most = Math.max(most, sent.filter((q) => q.t >= p.t && q.t < p.t + 1000).length);
      check("at most 20 presence messages in any second (one of slack for timing)", most <= 21, `${most} in one second`);
    });

    await judge("unload", "08 Reconnect and grace (closing the tab with an unacknowledged update asks first)", async (t, check) => {
      await ctl("mode", { hold_acks: true });
      await t.edit();
      t.dialogs.length = 0;
      await t.page.close({ runBeforeUnload: true });
      await sleep(1500);
      check("leaving with an unacknowledged update asks to confirm", t.dialogs.some((d) => d.type === "beforeunload"), "no beforeunload dialog");
      check("the page stayed open after the person chose to stay", !t.page.isClosed(), "closed");
      if (t.page.isClosed()) return;
      await ctl("release");
      await sleep(1000);
      t.dialogs.length = 0;
      await t.page.close({ runBeforeUnload: true });
      await sleep(1000);
      check("leaving with every update acknowledged does not ask", !t.dialogs.some((d) => d.type === "beforeunload"), "asked");
    });

    await judge("refused-upgrade", "08 Route and authentication (after a failed upgrade the editor calls meta)", async (t, check, skip) => {
      await ctl("mode", { refuse_status: 404, meta_status: 404 });
      const from = await mark();
      await ctl("close", { code: 1006 });
      const refused = await waitFor(from, (e) => e.kind === "refused", 5000);
      check("the client tried to reconnect and was refused", refused, "no refused upgrade");
      const meta = refused && await waitFor(from, (e) => e.kind === "http" && e.path === "/api/documents/d1/meta" && e.t >= refused.t, 4000);
      check("the client asked GET /api/documents/d1/meta after the refusal", meta, "no meta request");
      skip("what the client does after meta answers 404", "not stated in 08 for a refused upgrade");
    });

    await judge("reset", "08 Updates (reject), Close codes 4409, Reconnect ('On 4409'), Peers; A15", async (t, check) => {
      await t.edit();
      const oldPeer = t.welcome.peer;
      await ctl("mode", { reject_next: 1500 });
      const from = await mark();
      const before = Date.now();
      await t.edit(); // refused
      await t.edit(); // made after the refused one, before the reject arrives
      const closed = await waitFor(from, (e) => e.kind === "server_close" && e.code === 4409, 5000);
      check("the server rejected and closed 4409", closed, "no 4409");
      if (!closed) return;
      const up = await waitFor(from, (e) => e.kind === "upgrade" && e.websocket && e.t > closed.t, 3000);
      check("reconnects at once (within 1.5 s)", up && up.t - closed.t <= 1500, up ? `${up.t - closed.t} ms` : "no reconnect");
      const hello = await waitFor(from, (e) => e.kind === "hello" && e.t > closed.t, 3000);
      check("with a fresh replica: hello vv and peer null", hello && hello.message.vv === null && hello.message.peer === null, JSON.stringify(hello?.message));
      const welcome = await waitFor(from, (e) => e.kind === "welcome" && e.t > closed.t, 5000);
      await sleep(2000);
      const notices = t.noticeSince(before);
      check("a notice reports the reset", notices.length > 0, "no notice");
      const later = updatesOf(await entries(from)).filter((u) => u.t > closed.t);
      check("the refused and later changes are not replayed", later.every((u) => !u.authors.includes(oldPeer)), JSON.stringify(later.map((u) => u.authors)));
      check("the server still has only the first move (x = 81)", (await doc()).x === 81, (await doc()).x);
      if (welcome) {
        await t.edit();
        await sleep(500);
        const x = (await doc()).x;
        check("an edit after the reset starts from the server's state (x = 82)", x === 82, `x = ${x}`);
      }
    });

    const fatal = [[4401, /sign.?in/i], [4403, null], [4404, /access/i], [4413, null], [4426, /reload/i]];
    for (const [code, words] of fatal) {
      await judge(`close-${code}`, "08 Close codes (reconnect: no); Reconnect ('On a no code ... read-only and says why')", async (t, check, skip) => {
        await t.edit();
        const from = await mark();
        const before = Date.now();
        await ctl("close", { code });
        await sleep(6000);
        const again = (await entries(from, "upgrade")).filter((e) => e.websocket);
        check(`no reconnect within 6 s of ${code}`, again.length === 0, `${again.length} upgrade(s)`);
        const notices = t.noticeSince(before);
        check("a notice says why", notices.length > 0, "no notice");
        if (words) check(`the notice says ${words}`, notices.some((n) => words.test(n.text)), JSON.stringify(notices.map((n) => n.text)));
        else skip("the notice's words", `08 does not give them for ${code}`);
        const s = await t.state();
        await t.edit();
        const s2 = await t.state();
        check("read-only: an edit changes nothing", !s2.dirty && s2.can_undo === s.can_undo, JSON.stringify({ dirty: s2.dirty, can_undo: [s.can_undo, s2.can_undo] }));
      });
    }

    await judge("newer-schema", "08 Handshake 2 (a client that reads only older schemas stops and asks for a reload)", async (t, check) => {
      await ctl("mode", { schema: 2 });
      const from = await mark();
      const before = Date.now();
      await ctl("close", { code: 1001 });
      await waitFor(from, (e) => e.kind === "welcome", 5000);
      await sleep(1500);
      const notices = t.noticeSince(before);
      check("asks the person to reload", notices.some((n) => /reload/i.test(n.text)), JSON.stringify(notices.map((n) => n.text)));
      const f2 = await mark();
      await t.edit();
      await sleep(1000);
      check("sends no update", updatesOf(await entries(f2)).length === 0, "sent an update");
    });

    await judge("grace", "08 Reconnect and the read-only grace period (A3, A11); Handshake 1 and 4", async (t, check) => {
      await t.edit(); // x = 81, acknowledged
      const firstPeer = t.welcome.peer;
      await ctl("mode", { drop_after_hello: 1000 });
      const from = await mark();
      await ctl("close", { code: 1006 });
      const t0 = Date.now();
      await sleep(3000);
      await t.edit();
      check("editable 3 s after the drop: the edit is kept", (await t.state()).dirty, "not marked unsaved");
      await t.edit();
      await sleep(Math.max(0, t0 + 11500 - Date.now()));
      const notices = t.noticeSince(t0 + 9000);
      check("after the grace, a notice that it is reconnecting with the count of unsaved changes (2)", notices.some((n) => /\b2\b/.test(n.text)), JSON.stringify(notices.map((n) => n.text)));
      const before = await t.state();
      await t.edit(); // must be refused: read-only after the grace
      const after = await t.state();
      check("read-only after the grace: an edit changes nothing", after.can_undo === before.can_undo, "");
      const tReadOnly = Date.now();
      await ctl("mode", { drop_after_hello: 0, welcome_delay_ms: 2000 });
      const welcome = await waitFor(from, (e) => e.kind === "welcome", 40000);
      check("reconnects and is welcomed", welcome, "no welcome within 40 s");
      if (!welcome) return;
      await sleep(2500);
      const all = await entries(from);
      const hello = all.find((e) => e.kind === "hello" && e.sock === welcome.sock);
      check("the reconnect hello carries the replica's vv and peer", hello && hello.vv_ok && hello.message.vv !== null && hello.message.peer === firstPeer, JSON.stringify(hello?.message));
      const early = all.filter((e) => e.kind === "violation");
      check("nothing sent before welcome", early.length === 0, JSON.stringify(early.map((e) => e.what)));
      const x = (await doc()).x;
      check("after welcome the two grace edits are sent and the read-only one is not (x = 83)", x === 83, `x = ${x}`);
      await t.edit();
      await sleep(800);
      const x2 = (await doc()).x;
      check("editable again after welcome (x = 84)", x2 === 84, `x = ${x2}`);
    });

    await judge("backoff", "08 Reconnect (at once, then 1, 2, 4, 8 s, each within 20 percent; restart after welcome); Close codes 4503", async (t, check) => {
      await ctl("mode", { drop_after_hello: 1000 });
      const from = await mark();
      const t0 = await serverNow();
      await ctl("close", { code: 1006 });
      const expect = [1, 2, 4, 8];
      // Wait for the fifth attempt, up to the latest time the checks below accept:
      // 1 s for the first, then each delay at 120 percent plus 500 ms.
      const latest = 1000 + expect.reduce((sum, d) => sum + d * 1200 + 500, 0);
      let ups = [];
      while ((ups = (await entries(from, "upgrade")).filter((e) => e.websocket).map((e) => e.t)).length < expect.length + 1
        && (await serverNow()) - t0 < latest + 500) await sleep(200);
      check("first reconnect at once (within 1 s)", ups.length > 0 && ups[0] - t0 <= 1000, ups.length ? `${ups[0] - t0} ms` : "none");
      for (let i = 0; i < expect.length; i++) {
        const gap = ups[i + 1] - ups[i];
        const d = expect[i] * 1000;
        check(`delay ${i + 1} is ${expect[i]} s within 20 percent`, gap >= d * 0.8 - 250 && gap <= d * 1.2 + 500, Number.isFinite(gap) ? `${gap} ms` : "missing");
      }
      await ctl("mode", { drop_after_hello: 0 });
      const w = await waitFor(from, (e) => e.kind === "welcome", 25000);
      check("welcomed after the server takes it back", w, "no welcome");
      if (!w) return;
      await sleep(1000);
      const f2 = await mark();
      const t1 = await serverNow();
      await ctl("close", { code: 1006 });
      const again = await waitFor(f2, (e) => e.kind === "upgrade" && e.websocket, 3000);
      check("the schedule restarts after a welcome (reconnects at once)", again && again.t - t1 <= 1000, again ? `${again.t - t1} ms` : "none");
      await waitFor(f2, (e) => e.kind === "welcome", 5000);
      await sleep(500);
      const f3 = await mark();
      const t2 = await serverNow();
      await ctl("close", { code: 4503 });
      const busy = await waitFor(f3, (e) => e.kind === "upgrade" && e.websocket, 9000);
      check("after 4503 the next attempt waits at least 5 s", busy && busy.t - t2 >= 4750, busy ? `${busy.t - t2} ms` : "none in 9 s");
    });

    if (long) {
      await judge("keepalive", "08 Close codes, Keepalive (the client pings after 20 s with nothing received)", async (t, check) => {
        const from = await mark();
        const t0 = await serverNow();
        await sleep(23000);
        const ping = (await entries(from, "ping"))[0];
        check("a ping within 21 s of the last frame", ping && ping.t - t0 <= 21000, ping ? `${ping.t - t0} ms` : "no ping in 23 s");
      });
    }
  } catch (e) {
    if (!(e instanceof Stop)) throw e;
  } finally {
    child.kill();
  }
  return results;
}

// ---- main ---------------------------------------------------------------------------

const bin = buildServer();
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
let status = 0;
const report = { renderer: reference ? null : renderer, editor: editorDir, not_judged: NOT_JUDGED };
try {
  if (flag("all-faults")) {
    console.log("reference client, no fault:");
    const clean = await run(browser, bin, "");
    const cleanPass = clean.every((r) => r.pass);
    report.clean = clean;
    report.faults = {};
    const jobs = Number(option("jobs", "4"));
    const queue = [...FAULTS];
    const workers = Array.from({ length: jobs }, async () => {
      while (queue.length) {
        const f = queue.shift();
        const r = await run(browser, bin, f, { failFast: true, quiet: true });
        const failed = r.filter((c) => !c.pass).map((c) => c.name);
        report.faults[f] = failed;
        console.log(`${failed.length ? "caught " : "MISSED "} ${f}${failed.length ? ` by ${failed.join(", ")}` : ""}`);
      }
    });
    await Promise.all(workers);
    const missed = FAULTS.filter((f) => report.faults[f].length === 0);
    console.log(`\nclean reference: ${cleanPass ? "all cases pass" : "FAILS"}; faults caught: ${FAULTS.length - missed.length} of ${FAULTS.length}`);
    status = cleanPass && missed.length === 0 ? 0 : 1;
  } else {
    const fault = option("fault", "");
    const results = await run(browser, bin, fault);
    report.results = results;
    const failed = results.filter((r) => !r.pass);
    console.log(`\n${results.length - failed.length} of ${results.length} cases pass`);
    console.log("not judged (08 and 10-ui do not decide them):");
    for (const [what, why] of NOT_JUDGED) console.log(`  - ${what}: ${why}`);
    status = failed.length ? 1 : 0;
  }
} finally {
  await browser.close();
  await writeFile(path.join(out, "report.json"), JSON.stringify(report, null, 2));
}
process.exit(status);
