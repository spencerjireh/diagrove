// Drives the built editor (dist-editor/) in headless Chromium, two people at
// once, against the scripted sync stand-in (crates/app/src/live/standin.rs)
// served by the `sync_standin` example over a real HTTP and WebSocket port. Not
// the real server: a stand-in written from 08 (docs/specs/08-collaboration-and-
// server.md, "Sync protocol contract"). Takes a screenshot of each state.
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/live.mjs [--renderer webgpu|webgl2] [--out DIR]

import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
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
const out = path.resolve(option("out", path.join(root, "target/browser-tests/live", renderer)));
await mkdir(out, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// ---- the stand-in ---------------------------------------------------------------

const server = spawn(path.join(root, "target/debug/examples/sync_standin"), ["0"], { stdio: ["ignore", "pipe", "inherit"] });
const base = await new Promise((resolve, reject) => {
  server.stdout.on("data", (d) => {
    const m = String(d).match(/listening on (http:\/\/\S+)/);
    if (m) resolve(m[1] + "/");
  });
  server.on("exit", (code) => reject(new Error(`stand-in exited ${code}`)));
});
const control = async (p) => (await fetch(base + p)).json();

// ---- the browser ----------------------------------------------------------------

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const errors = [];
const mod = process.platform === "darwin" ? "Meta" : "Control";
const query = renderer === "webgl2" ? "?renderer=webgl2" : "";

async function person(who) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(`${who}: ${e}`));
  // Refused upgrades are part of the checks (the stand-in is taken down); the
  // browser logs each one.
  const expected = (t) => t.includes("Failed to load resource") || /WebSocket connection to .* failed/.test(t);
  page.on("console", (m) => m.type() === "error" && !expected(m.text()) && errors.push(`${who}: ${m.text()}`));
  await page.goto(base + `test/as/${who}${query}`);
  await page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 60000 });
  const p = {
    page,
    state: async () => JSON.parse(await page.evaluate(() => window.diagrove.state())),
    frames: async (n = 2) => {
      for (let i = 0; i < n; i++) await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
    },
    command: async (line) => { await page.evaluate((l) => window.diagrove.command(l), line); await p.frames(3); },
    until: async (test, what, timeout = 20000) => {
      const start = Date.now();
      for (;;) {
        const s = await p.state();
        if (test(s, s.account, s.account.live)) return s;
        if (Date.now() - start > timeout) throw new Error(`${who}: timed out waiting for ${what}: ${JSON.stringify(s.account)}`);
        await p.frames(2);
      }
    },
    x: async (id) => (await page.evaluate((i) => window.diagrove.frame(i), id))[0],
    shot: async (name) => { await page.waitForTimeout(400); await p.frames(4); await page.screenshot({ path: path.join(out, `${name}.png`) }); },
    nudge: async () => {
      await p.command("select a");
      await page.mouse.click(1000, 700);
      await p.command("select a");
      await page.keyboard.press("Shift+ArrowRight");
      await p.frames(3);
    },
  };
  return p;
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

let ann, bob;

await check("opening a server document connects and loads the server's replica", async () => {
  ann = await person("ann");
  const s = await ann.until((s, a, l) => l.phase === "Open", "open");
  assert(s.account.live.status === "Saved" && s.account.live.peer && !s.account.read_only, JSON.stringify(s.account.live));
  const st = await control("test/state");
  assert(st.hellos[0].vv === null && st.hellos[0].peer === null, JSON.stringify(st.hellos));
  await ann.shot("01-live-saved");
});

await check("a second person joins: both see each other", async () => {
  bob = await person("bob");
  await bob.until((s, a, l) => l.phase === "Open" && l.participants.length === 1, "bob sees ann");
  await ann.until((s, a, l) => l.participants.length === 1, "ann sees bob");
});

await check("an edit reaches the server and the other person; Saved from the ack", async () => {
  await ann.nudge();
  await ann.until((s, a, l) => l.status === "Saved" && !s.dirty, "saved");
  assert((await control("test/state")).a === 50, "server has the move");
  const start = Date.now();
  while ((await bob.x("a")) !== 50) {
    assert(Date.now() - start < 10000, "bob sees the move");
    await bob.frames(2);
  }
});

await check("Ctrl+S on a live document sends no PUT and says Saved", async () => {
  const puts = [];
  ann.page.on("request", (r) => r.method() === "PUT" && puts.push(r.url()));
  await ann.page.keyboard.press(`${mod}+s`);
  await ann.until((s, a) => a.notice === "Saved.", "notice");
  assert(puts.length === 0, puts.join());
});

await check("presence: a cursor and selection of the other person are drawn", async () => {
  await bob.command("select b");
  await bob.page.mouse.move(700, 400);
  await bob.frames(4);
  await bob.page.mouse.move(720, 420);
  await ann.until((s, a, l) => l.participants[0]?.presence, "ann gets bob's presence");
  await ann.frames(6);
  await ann.shot("02-presence");
});

await check("follow mode shows the other person's view", async () => {
  const bobSession = (await ann.state()).account.live.participants[0].session;
  await bob.command("zoom 2");
  await bob.frames(6);
  await ann.command(`live follow ${bobSession}`);
  await ann.until((s) => Math.abs(s.zoom - 2) < 0.6, "ann's zoom follows bob's view");
  await ann.command("live unfollow");
});

await check("lost connection: editable for 10 s, then read-only, then reconnects and sends", async () => {
  await control("test/down/1");
  await control("test/drop");
  await ann.until((s, a, l) => l.phase === "Waiting" || l.phase === "Connecting", "disconnected");
  let s = await ann.state();
  assert(!s.account.read_only, "editable during the grace");
  await ann.nudge();
  await ann.until((s, a, l) => l.unsaved === 1, "one unsaved");
  await ann.page.waitForTimeout(10500);
  s = await ann.until((s, a) => a.read_only, "read-only after the grace", 5000);
  assert(String(s.account.live.status).includes("read_only: true"), s.account.live.status);
  const words = "Reconnecting. 1 change not saved (read-only until reconnected)";
  assert(s.account.live.status_notice === words, s.account.live.status_notice);
  await ann.shot("03-reconnecting-read-only");
  await control("test/down/0");
  await ann.until((s, a, l) => l.phase === "Open" && l.status === "Saved" && !a.read_only, "back", 40000);
  assert((await control("test/state")).a === 60, "the unsent edit reached the server");
  assert((await ann.state()).account.live.status_notice === "Saved", "status notice back to Saved");
  const hello = (await control("test/state")).hellos.at(-1);
  assert(hello.vv && hello.peer, "reconnected with vv and peer");
});

await check("role changes mid-session: viewer is read-only, editor again is not", async () => {
  await bob.until((s, a, l) => l.phase === "Open", "bob back", 40000);
  await control("test/role/bob/viewer");
  await bob.until((s, a) => a.read_only && a.notice?.includes("only view"), "bob read-only");
  await control("test/role/bob/editor");
  await bob.until((s, a) => !a.read_only, "bob editable");
});

await check("version history: list, name, restore", async () => {
  await ann.command("live history");
  await ann.until((s, a, l) => l.history.length === 3 && l.history_open, "history listed");
  await ann.command("live name Before review");
  await ann.until((s, a, l) => l.history[0].name === "Before review", "named");
  await ann.shot("04-history");
  await ann.command("live restore 1");
  await ann.until((s, a, l) => l.history[0].kind === "restore", "restored");
  const start = Date.now();
  while ((await bob.x("a")) !== 40 || (await ann.x("a")) !== 40) {
    assert(Date.now() - start < 10000, "both see the restore");
    await ann.frames(2);
  }
});

await check("access removed: stops, read-only, says why", async () => {
  await control("test/close/bob/4404");
  await bob.until((s, a, l) => l.phase === "Stopped" && a.read_only, "bob stopped");
  const s = await bob.state();
  assert(s.account.notice.includes("access to this document was removed"), s.account.notice);
  await bob.shot("05-access-removed");
});

await browser.close();
server.kill();
let failed = 0;
for (const [name, result] of results) {
  if (result !== "pass") failed++;
  console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
}
console.log(`${results.length - failed} of ${results.length} passed; screenshots in ${out}`);
process.exit(failed ? 1 : 0);
