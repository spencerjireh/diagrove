// Live Mermaid blocks in the built editor (dist-editor/), in headless Chromium with
// real pointer and key events: insert, the source panel, typing, the size rule, a
// refused source, detach with undo, the source file, and two people typing in one
// block's source through the scripted sync stand-in (crates/app/src/live/
// standin.rs, served by the `sync_standin` example; not the real server).
// docs/specs/06-mermaid.md, "Editor"; docs/specs/10-ui.md, "Mermaid blocks (M5-5)".
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/mermaid.mjs [--renderer webgpu|webgl2] [--out DIR] [--demo]
//
// `--demo` also writes the screenshots of the panel with a valid and a refused
// source to crates/app/demo/.

import { spawn } from "node:child_process";
import { mkdir, readFile, copyFile } from "node:fs/promises";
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
const out = path.resolve(option("out", path.join(root, "target/browser-tests/mermaid", renderer)));
const demo = args.includes("--demo") ? path.join(root, "crates/app/demo") : null;
await mkdir(out, { recursive: true });
if (demo) await mkdir(demo, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

const DEFAULT = "flowchart TD\n    A[Start] --> B[End]";

// ---- the stand-in: serves the editor, and one server document for two people ------

const server = spawn(path.join(root, "target/debug/examples/sync_standin"), ["0"], { stdio: ["ignore", "pipe", "inherit"] });
const base = await new Promise((resolve, reject) => {
  server.stdout.on("data", (d) => {
    const m = String(d).match(/listening on (http:\/\/\S+)/);
    if (m) resolve(m[1] + "/");
  });
  server.on("exit", (code) => reject(new Error(`stand-in exited ${code}`)));
});
const control = async (p) => (await fetch(base + p)).json();

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const errors = [];
const mod = process.platform === "darwin" ? "Meta" : "Control";
const query = renderer === "webgl2" ? "?renderer=webgl2" : "";

/// A page with the editor: `where` is a path of the stand-in.
async function editor(who, where) {
  const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, acceptDownloads: true });
  const page = await context.newPage();
  page.on("pageerror", (e) => errors.push(`${who}: ${e}`));
  const expected = (t) => t.includes("Failed to load resource") || /WebSocket connection to .* failed/.test(t);
  page.on("console", (m) => m.type() === "error" && !expected(m.text()) && errors.push(`${who}: ${m.text()}`));
  await page.goto(base + where + query);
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
        if (await test(s)) return s;
        if (Date.now() - start > timeout) {
          const label = s.mermaid.block ? await p.label(s.mermaid.block) : null;
          throw new Error(`${who}: timed out waiting for ${what}: ${JSON.stringify({ mermaid: s.mermaid, selection: s.selection, error: s.error, label })}`);
        }
        await p.frames(2);
      }
    },
    settle: async () => {
      await p.frames(2);
      await page.waitForFunction(() => {
        const s = JSON.parse(window.diagrove.state());
        return s.missing === 0 && s.stale === 0 && !s.dragging;
      }, null, { timeout: 30000 });
      await p.frames(1);
    },
    label: (id) => page.evaluate((i) => window.diagrove.label(i) ?? null, id),
    frame: async (id) => { const f = await page.evaluate((i) => window.diagrove.frame(i), id); return f ? Array.from(f) : null; },
    cells: async () => JSON.parse(await page.evaluate(() => window.diagrove.cells())),
    /// CSS position of a page point.
    at: async (x, y) => {
      await p.frames(4);
      const s = await p.state();
      return [s.canvas_px[0] / s.ppp + (x - s.origin[0]) * s.zoom, s.canvas_px[1] / s.ppp + (y - s.origin[1]) * s.zoom];
    },
    /// CSS position of a point of an element's box, as fractions of it.
    point: async (id, fx, fy) => {
      // The view may have been fitted again after a panel opened or closed.
      await p.frames(4);
      const [x, y, w, h] = await p.frame(id);
      return p.at(x + fx * w, y + fy * h);
    },
    /// The centre of a control the editor drew this frame, by name.
    target: async (name) => {
      // A control appears in the frame after the one that asked for it, and a
      // panel settles over its first frames: wait until it stays where it is.
      let last = null;
      for (let i = 0; i < 60; i++) {
        const found = (await p.state()).targets.find((t) => t[0] === name);
        if (found && String(found) === last) return [found[1] + found[3] / 2, found[2] + found[4] / 2];
        last = found ? String(found) : null;
        await p.frames(2);
      }
      throw new Error(`${who}: nothing called "${name}" on screen`);
    },
    press: async (name) => { const [x, y] = await p.target(name); await page.mouse.click(x, y); await p.frames(3); },
    key: async (combo) => { await page.keyboard.press(combo); await p.frames(2); },
    type: async (text) => {
      for (const part of text.split(/(\n)/)) {
        if (part === "\n") await page.keyboard.press("Enter");
        else if (part) await page.keyboard.type(part, { delay: 5 });
      }
      await p.frames(3);
    },
    drag: async (from, to, modifiers = []) => {
      await page.mouse.move(from[0], from[1]);
      await p.frames(1);
      for (const m of modifiers) await page.keyboard.down(m);
      await page.mouse.down();
      for (let i = 1; i <= 12; i++) {
        await page.mouse.move(from[0] + ((to[0] - from[0]) * i) / 12, from[1] + ((to[1] - from[1]) * i) / 12);
        await p.frames(1);
      }
      await page.mouse.up();
      for (const m of modifiers) await page.keyboard.up(m);
      await p.settle();
    },
    shot: async (name) => {
      await page.waitForTimeout(300);
      await p.settle();
      const file = path.join(out, `${name}.png`);
      await page.screenshot({ path: file });
      return file;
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
const near = (a, b, slack = 0.01) => Math.abs(a - b) <= slack;

// ---- one person, a local document ---------------------------------------------------

let ed;
let block;

await check("the shape panel's Mermaid diagram adds a block in the middle, selected, panel open", async () => {
  ed = await editor("solo", "");
  await ed.command("open-url samples/flowchart-incident-triage.drawio");
  await ed.until((s) => s.document !== null, "the document");
  await ed.settle();
  const before = (await ed.cells()).length;
  await ed.press("shape:Mermaid diagram");
  const s = await ed.until((s) => s.mermaid.open, "the panel");
  block = s.mermaid.block;
  assert(block && s.selection.length === 1 && s.selection[0] === block && s.mermaid.error === null, JSON.stringify(s.mermaid));
  assert((await ed.cells()).length === before + 1, "one element more: its shapes are not elements");
  assert((await ed.label(block)) === DEFAULT, await ed.label(block));
  const [x, y, w, h] = await ed.frame(block);
  const [cw, ch] = [s.canvas_px[2] / s.ppp, s.canvas_px[3] / s.ppp];
  const centre = [s.origin[0] + cw / 2 / s.zoom, s.origin[1] + ch / 2 / s.zoom];
  // The canvas became narrower when the panel opened; the block was centred in
  // the view as it was when it was added.
  assert(w > 20 && h > 20 && Math.abs(y + h / 2 - centre[1]) <= 1, `${[x, y, w, h]} in ${centre}`);
  assert(s.dirty && s.can_undo, "an edit");
});

await check("typing with the keyboard edits the source; Tab is four spaces; the block takes the new natural size", async () => {
  const before = await ed.frame(block);
  await ed.type("\n");
  await ed.key("Tab");
  await ed.type("B --> C[A third and wider node]");
  const want = `${DEFAULT}\n    B --> C[A third and wider node]`;
  await ed.until(async () => (await ed.label(block)) === want, "the typed source");
  const s = await ed.state();
  assert(s.mermaid.error === null && s.badges.length === 0, JSON.stringify(s.mermaid));
  const after = await ed.frame(block);
  assert(after[0] === before[0] && after[1] === before[1], `the corner moved: ${before} to ${after}`);
  assert(after[3] > before[3] + 20, `not resized: ${before} to ${after}`);
  const file = await ed.shot("01-panel-valid");
  if (demo) await copyFile(file, path.join(demo, "mermaid-panel-valid.png"));
});

await check("undo in the source editor takes back the typing and the size in one step", async () => {
  const typed = await ed.frame(block);
  await ed.page.waitForTimeout(1200);
  await ed.key(`${mod}+z`);
  await ed.until(async () => (await ed.label(block)) === DEFAULT, "the source before typing");
  const undone = await ed.frame(block);
  assert(undone[3] < typed[3] - 20, `size not undone: ${typed} to ${undone}`);
  assert((await ed.state()).mermaid.open, "the panel stays open");
  await ed.key(`${mod}+Shift+z`);
  await ed.until(async () => (await ed.label(block)).includes("C[A third"), "redo");
  assert(near((await ed.frame(block))[3], typed[3]), "size redone");
});

await check("a refused source: first error in the panel, last good diagram and a badge, no resize, no detach", async () => {
  const before = await ed.frame(block);
  await ed.page.waitForTimeout(1200);
  await ed.type("\n    C --");
  const s = await ed.until((s) => s.mermaid.error !== null, "the error");
  assert(/^line 4: /.test(s.mermaid.error), s.mermaid.error);
  assert(s.badges.length === 1 && s.badges[0] === block, JSON.stringify(s.badges));
  assert(String(await ed.frame(block)) === String(before), "resized on a refused source");
  await ed.command("mermaid detach");
  assert((await ed.cells()).find((c) => c.id === block).children === 0, "detached a refused block");
  const file = await ed.shot("02-panel-refused");
  if (demo) await copyFile(file, path.join(demo, "mermaid-panel-refused.png"));
  // Typing on to a source that is accepted clears both.
  await ed.type("> D[Fourth]");
  const fixed = await ed.until((s) => s.mermaid.error === null, "the error gone");
  assert(fixed.badges.length === 0, JSON.stringify(fixed.badges));
  assert((await ed.frame(block))[3] > before[3], "resized once accepted");
});

await check("Escape, the close button and deselecting close the panel; double-click opens it", async () => {
  await ed.key("Escape");
  let s = await ed.until((s) => !s.mermaid.open, "closed by Escape");
  assert(s.mermaid.block === null && s.selection[0] === block, "Escape keeps the selection");
  const [x, y] = await ed.point(block, 0.5, 0.5);
  await ed.page.mouse.dblclick(x, y);
  s = await ed.until((s) => s.mermaid.open, "opened by double-click");
  assert(s.mermaid.block === block, JSON.stringify(s.mermaid));
  await ed.press("source:close");
  await ed.until((s) => !s.mermaid.open, "closed by its button");
  await ed.page.waitForTimeout(500);
  await ed.page.mouse.dblclick(...(await ed.point(block, 0.5, 0.5)));
  await ed.until((s) => s.mermaid.open, "opened again");
  const [bx, by, bw] = await ed.frame(block);
  await ed.page.mouse.click(...(await ed.at(bx + bw + 40, by - 30)));
  s = await ed.until((s) => !s.mermaid.open, "closed by deselecting");
  assert(s.selection.length === 0 || s.selection[0] !== block, JSON.stringify(s.selection));
});

await check("the block is one shape: clicks anywhere in it select the block, never a generated shape", async () => {
  const ids = new Set((await ed.cells()).map((c) => c.id));
  for (const [fx, fy] of [[0.5, 0.1], [0.5, 0.5], [0.5, 0.9], [0.1, 0.5], [0.9, 0.95], [0.3, 0.3]]) {
    await ed.key("Escape");
    await ed.page.mouse.click(...(await ed.point(block, fx, fy)));
    await ed.frames(2);
    const s = await ed.state();
    assert(s.selection.length === 1 && s.selection[0] === block, `at ${fx},${fy}: ${JSON.stringify(s.selection)}`);
    assert(s.hover === null || ids.has(s.hover), `hover on ${s.hover}`);
  }
  assert(!(await ed.state()).mermaid.open, "a single click opens no panel");
});

await check("resizing keeps the aspect; with Shift it does not", async () => {
  await ed.key("Escape");
  await ed.page.mouse.click(...(await ed.point(block, 0.5, 0.5)));
  const [, , w0, h0] = await ed.frame(block);
  let from = await ed.point(block, 1, 1);
  await ed.drag(from, [from[0] + 40, from[1] + 70], ["Alt"]);
  const [, , w1, h1] = await ed.frame(block);
  assert(h1 > h0 + 10 && near(w1 / h1, w0 / h0, 0.005), `${[w0, h0]} to ${[w1, h1]}`);
  from = await ed.point(block, 1, 1);
  await ed.drag(from, [from[0] + 60, from[1] + 5], ["Alt", "Shift"]);
  const [, , w2, h2] = await ed.frame(block);
  assert(w2 > w1 + 10 && !near(w2 / h2, w1 / h1, 0.02), `${[w1, h1]} to ${[w2, h2]}`);
  await ed.key(`${mod}+z`);
  await ed.key(`${mod}+z`);
  assert(near((await ed.frame(block))[2], w0), "the two resizes undone");
});

await check("Save source downloads the source, exactly, as <page name>.mmd", async () => {
  await ed.page.mouse.dblclick(...(await ed.point(block, 0.5, 0.5)));
  const s = await ed.until((s) => s.mermaid.open, "the panel");
  const [download] = await Promise.all([ed.page.waitForEvent("download", { timeout: 15000 }), ed.press("source:save")]);
  assert(download.suggestedFilename() === `${s.pages[s.page - 1]}.mmd`, download.suggestedFilename());
  const file = path.join(out, "saved-source.mmd");
  await download.saveAs(file);
  assert((await readFile(file, "utf8")) === (await ed.label(block)), "the file is not the source");
});

await check("the saved document holds the block in its file form and opens as the block again", async () => {
  const text = await ed.page.evaluate(() => window.diagrove.export());
  assert(text.includes('mermaid="block"') && text.includes("mermaid-source="), "no file form");
  assert(/mermaid="node:/.test(text) && /mermaid="edge:/.test(text), "no generated shapes in the file");
  const source = await ed.label(block);
  const again = await editor("reopened", "");
  await again.page.evaluate((t) => window.diagrove.open("again.drawio", new TextEncoder().encode(t)), text);
  await again.until((s) => s.document === "again.drawio", "the reopened file");
  assert((await again.label(block)) === source, "the source did not come back");
  assert((await again.cells()).find((c) => c.id === block).children === 0, "generated shapes were read as elements");
  await again.page.context().close();
});

await check("Detach to shapes from the context menu; the block stays selected; one undo restores it", async () => {
  await ed.key("Escape");
  await ed.key("Escape");
  const source = await ed.label(block);
  const cells = (await ed.cells()).length;
  await ed.page.mouse.click(...(await ed.point(block, 0.5, 0.5)), { button: "right" });
  await ed.frames(3);
  let s = await ed.state();
  assert(s.selection[0] === block, "the secondary button selects");
  assert(s.targets.some((t) => t[0] === "Edit source"), JSON.stringify(s.targets.map((t) => t[0])));
  await ed.shot("03-context-menu");
  await ed.press("Detach to shapes");
  await ed.until(async () => (await ed.cells()).length > cells, "the shapes");
  s = await ed.state();
  assert(s.selection.length === 1 && s.selection[0] === block && !s.mermaid.open, JSON.stringify(s.selection));
  const detached = await ed.cells();
  assert(detached.find((c) => c.id === block).children >= 3, "no children");
  assert((await ed.label(block)) === "", "the label is not empty");
  const text = await ed.page.evaluate(() => window.diagrove.export());
  assert(!text.includes('mermaid="block"') && !text.includes("mermaid-source"), "still a block in the file");
  // Its shapes are ordinary now: one can be selected.
  const child = detached.find((c) => c.parent === block && c.kind === "shape");
  await ed.page.mouse.click(...(await ed.point(block, 0.5, 0.5)));
  await ed.page.mouse.click(...(await ed.point(child.id, 0.5, 0.5)));
  await ed.frames(2);
  s = await ed.state();
  assert(s.selection[0] === child.id, `a detached shape cannot be selected: ${JSON.stringify(s.selection)} for ${child.id}`);
  await ed.shot("04-detached");
  await ed.key(`${mod}+z`);
  await ed.until(async () => (await ed.cells()).length === cells, "the block again");
  assert((await ed.label(block)) === source, "the source did not come back");
  await ed.page.mouse.dblclick(...(await ed.point(block, 0.5, 0.5)));
  await ed.until((s) => s.mermaid.open && s.mermaid.block === block, "its panel opens again");
});

await check("Insert > Mermaid diagram and Arrange > Detach to shapes from the menu bar", async () => {
  const cells = (await ed.cells()).length;
  await ed.press("menu:Insert");
  await ed.press("Mermaid diagram");
  const s = await ed.until((s) => s.mermaid.open && s.mermaid.block !== block, "a second block");
  const second = s.mermaid.block;
  assert((await ed.cells()).length === cells + 1, "one element more");
  await ed.key("Escape");
  await ed.press("menu:Arrange");
  await ed.press("Detach to shapes");
  await ed.until(async () => (await ed.cells()).find((c) => c.id === second).children >= 3, "detached");
  await ed.key(`${mod}+z`);
  await ed.until(async () => (await ed.cells()).find((c) => c.id === second).children === 0, "undone");
  await ed.key("Delete");
  await ed.until(async () => !(await ed.cells()).some((c) => c.id === second), "deleted");
  await ed.page.context().close();
});

// ---- two people, one server document ----------------------------------------------

let ann, bob;
const live = (s) => s.account.live;

await check("two people: a block one inserts reaches the other, drawn, with its source", async () => {
  ann = await editor("ann", "test/as/ann");
  await ann.until((s) => live(s).phase === "Open", "ann open");
  bob = await editor("bob", "test/as/bob");
  await bob.until((s) => live(s).phase === "Open" && live(s).participants.length === 1, "bob open");
  await ann.command("mermaid insert");
  const s = await ann.until((s) => s.mermaid.open && live(s).status === "Saved", "inserted and saved");
  block = s.mermaid.block;
  await bob.until(async () => (await bob.label(block)) === DEFAULT, "bob has the block");
  assert((await bob.cells()).find((c) => c.id === block).children === 0, "one element for bob too");
  await bob.page.mouse.dblclick(...(await bob.point(block, 0.5, 0.5)));
  await bob.until((s) => s.mermaid.open && s.mermaid.block === block, "bob's panel");
});

await check("both type in one source: the texts merge and each caret keeps its place", async () => {
  // Ann's caret is at the end; Bob's goes to the start of the first line. (The
  // two pages take the keyboard in turn: one headless browser has one focus.)
  await ann.page.mouse.click(...(await ann.target("source:editor")));
  await ann.frames(4);
  await ann.key(`${mod}+ArrowDown`);
  await ann.key("End");
  await ann.type("\n    B --> C[Ann]");
  await bob.until(async () => (await bob.label(block)).endsWith("C[Ann]"), "bob has ann's line");
  // A key in the very frame of the click would reach the editor before it has
  // the keyboard; a person is slower than that.
  await bob.page.mouse.click(...(await bob.target("source:editor")));
  await bob.frames(4);
  for (let i = 0; i < 6; i++) await bob.key("ArrowUp");
  await bob.key("Home");
  await bob.type("%% Bob was here\n");
  const merged = `%% Bob was here\n${DEFAULT}\n    B --> C[Ann]`;
  await ann.until(async () => (await ann.label(block)) === merged, "ann merged");
  await bob.until(async () => (await bob.label(block)) === merged, "bob merged");
  // Bob's text went in before Ann's caret: what she types next still lands at
  // the end, without her touching the caret. Her text went in after his: what
  // he types next still lands after his own line.
  await ann.page.bringToFront();
  await ann.page.keyboard.type("x");
  await ann.frames(3);
  if (!(await ann.label(block)).endsWith("C[Ann]x")) {
    // The page lost the keyboard to the other one: click where the caret is.
    assert(!(await ann.label(block)).includes("x"), `ann's caret did not follow: ${await ann.label(block)}`);
    throw new Error("ann's page did not take the keyboard back");
  }
  await ann.key("Backspace");
  await ann.type("\n    C --> D[More]");
  await bob.until(async () => (await bob.label(block)).endsWith("D[More]"), "bob has ann's second line");
  await bob.page.bringToFront();
  await bob.type("%% second\n");
  const both = `%% Bob was here\n%% second\n${DEFAULT}\n    B --> C[Ann]\n    C --> D[More]`;
  await ann.until(async () => (await ann.label(block)) === both, "ann after the remote change");
  await bob.until(async () => (await bob.label(block)) === both, "bob after the remote change");
  const [a, b] = [await ann.until((s) => live(s).status === "Saved", "saved"), await bob.state()];
  assert(a.mermaid.error === null && b.mermaid.error === null, JSON.stringify([a.mermaid, b.mermaid]));
  await bob.until(async () => String(await ann.frame(block)) === String(await bob.frame(block)), "the same box for both");
  await ann.shot("05-two-people-ann");
  await bob.shot("06-two-people-bob");
});

await check("a source refused by one person's typing: both show the error and the badge", async () => {
  await ann.page.waitForTimeout(1200);
  await ann.type("\n    D --");
  const a = await ann.until((s) => s.mermaid.error !== null, "ann's error");
  const b = await bob.until((s) => s.mermaid.error !== null, "bob's error");
  assert(a.mermaid.error === b.mermaid.error && /^line 7: /.test(a.mermaid.error), JSON.stringify([a.mermaid, b.mermaid]));
  assert(a.badges[0] === block && b.badges[0] === block, "no badge");
  await bob.shot("07-remote-refused");
  await ann.key(`${mod}+z`);
  await bob.until((s) => s.mermaid.error === null && s.badges.length === 0, "accepted again for bob");
});

await check("a viewer: the panel is open with the editor disabled, and no detach", async () => {
  await control("test/role/bob/viewer");
  await bob.until((s) => s.account.read_only, "bob read-only");
  const source = await bob.label(block);
  let s = await bob.state();
  assert(s.mermaid.open, "the panel closed");
  await bob.page.mouse.click(...(await bob.target("source:editor")));
  await bob.frames(4);
  await bob.type("xyz");
  await bob.command("mermaid detach");
  await bob.page.mouse.click(...(await bob.point(block, 0.5, 0.5)), { button: "right" });
  await bob.frames(3);
  s = await bob.state();
  assert(!s.targets.some((t) => t[0] === "Detach to shapes"), "detach offered to a viewer");
  await bob.shot("08-viewer");
  await bob.key("Escape");
  assert((await bob.label(block)) === source && (await ann.label(block)) === source, "a viewer changed the source");
  assert((await bob.cells()).find((c) => c.id === block).children === 0, "a viewer detached");
  // Closed and opened again while read-only.
  await bob.key("Escape");
  await bob.key("Escape");
  await bob.page.mouse.dblclick(...(await bob.point(block, 0.5, 0.5)));
  await bob.until((s) => s.mermaid.open, "a viewer's double-click opens the panel");
  await control("test/role/bob/editor");
  await bob.until((s) => !s.account.read_only, "bob an editor again");
});

await check("detach by one person closes the other's panel; undo gives both the block back", async () => {
  const source = await ann.label(block);
  await ann.command(`mermaid open ${block}`);
  await ann.command("mermaid detach");
  await ann.until(async () => (await ann.cells()).find((c) => c.id === block).children >= 3, "ann detached");
  await bob.until(async (s) => !s.mermaid.open && (await bob.cells()).find((c) => c.id === block).children >= 3, "bob sees the shapes");
  await ann.command("undo");
  await bob.until(async () => (await bob.label(block)) === source, "bob has the block again");
  assert((await bob.cells()).find((c) => c.id === block).children === 0, "the shapes stayed for bob");
});

await browser.close();
server.kill();
let failed = 0;
for (const [name, result] of results) {
  if (result !== "pass") failed++;
  console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
}
console.log(`${results.length - failed} of ${results.length} passed (${renderer}); screenshots in ${out}`);
process.exit(failed ? 1 : 0);
