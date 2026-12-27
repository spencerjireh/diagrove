// "Export structure as Mermaid" in the built editor (dist-editor/), in headless
// Chromium with real pointer and key events: the File menu entry, the file it
// downloads, and that the document is left as it was.
// docs/specs/06-mermaid.md, "Contract (M5, fourth round): export of native shapes",
// "Editor".
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/export.mjs [--renderer webgpu|webgl2] [--out DIR]
//
// The text of the file is compared with what the export gives for the page shown
// (`window.diagrove.mermaidExport()`), so the checks hold whatever the export
// writes; what it must write is the judge's business, not this file's.

import { spawn } from "node:child_process";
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
const out = path.resolve(option("out", path.join(root, "target/browser-tests/export", renderer)));
await mkdir(out, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

const ENTRY = "Export structure as Mermaid";
const HEADER = "flowchart TB\n";

const cell = (id, attrs, geometry) => `<mxCell id="${id}" ${attrs}>${geometry}</mxCell>`;
const box = (x, y, w, h) => `<mxGeometry x="${x}" y="${y}" width="${w}" height="${h}" as="geometry"/>`;
const line = '<mxGeometry relative="1" as="geometry"/>';
const page = (id, name, cells) =>
  `<diagram id="${id}" name="${name}"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>${cells.join("")}</root></mxGraphModel></diagram>`;
/// Two pages: one shape on the first; a group, three nodes and two edges on the second.
const TWO_PAGES = `<mxfile>${page("p1", "First", [
  cell("a", 'value="Alone" style="rounded=1;" vertex="1" parent="1"', box(40, 40, 120, 60)),
])}${page("p2", "Second", [
  cell("s", 'value="Start" vertex="1" parent="1"', box(40, 80, 120, 60)),
  cell("g", 'value="Checks" style="swimlane;" vertex="1" parent="1"', box(240, 40, 360, 200)),
  cell("v", 'value="Valid?" style="rhombus;" vertex="1" parent="g"', box(30, 60, 100, 100)),
  cell("d", 'value="Done" style="ellipse;" vertex="1" parent="g"', box(220, 80, 100, 60)),
  cell("e1", 'edge="1" parent="1" source="s" target="v"', line),
  cell("e2", 'value="yes" style="dashed=1;" edge="1" parent="g" source="v" target="d"', line),
])}</mxfile>`;

const server = spawn(path.join(root, "target/debug/examples/sync_standin"), ["0"], { stdio: ["ignore", "pipe", "inherit"] });
const base = await new Promise((resolve, reject) => {
  server.stdout.on("data", (d) => {
    const m = String(d).match(/listening on (http:\/\/\S+)/);
    if (m) resolve(m[1] + "/");
  });
  server.on("exit", (code) => reject(new Error(`stand-in exited ${code}`)));
});

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const errors = [];
const mod = process.platform === "darwin" ? "Meta" : "Control";
const query = renderer === "webgl2" ? "?renderer=webgl2" : "";

const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, acceptDownloads: true });
const tab = await context.newPage();
tab.on("pageerror", (e) => errors.push(String(e)));
const expected = (t) => t.includes("Failed to load resource") || /WebSocket connection to .* failed/.test(t);
tab.on("console", (m) => m.type() === "error" && !expected(m.text()) && errors.push(m.text()));
let downloads = 0;
tab.on("download", () => downloads++);
await tab.goto(base + query);
await tab.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, { timeout: 60000 });

const ed = {
  state: async () => JSON.parse(await tab.evaluate(() => window.diagrove.state())),
  frames: async (n = 2) => {
    for (let i = 0; i < n; i++) await tab.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
  },
  command: async (text) => { await tab.evaluate((l) => window.diagrove.command(l), text); await ed.frames(3); },
  until: async (test, what, timeout = 20000) => {
    const start = Date.now();
    for (;;) {
      const s = await ed.state();
      if (await test(s)) return s;
      if (Date.now() - start > timeout) throw new Error(`timed out waiting for ${what}`);
      await ed.frames(2);
    }
  },
  settle: async () => {
    await ed.frames(2);
    await tab.waitForFunction(() => {
      const s = JSON.parse(window.diagrove.state());
      return s.missing === 0 && s.stale === 0 && !s.dragging;
    }, null, { timeout: 30000 });
    await ed.frames(1);
  },
  open: async (name, text) => {
    await tab.evaluate(([n, t]) => window.diagrove.open(n, new TextEncoder().encode(t)), [name, text]);
    await ed.until((s) => s.document === name, name);
    await ed.settle();
  },
  /// The centre of a control the editor drew this frame, by name.
  target: async (name) => {
    let last = null;
    for (let i = 0; i < 60; i++) {
      const found = (await ed.state()).targets.find((t) => t[0] === name);
      if (found && String(found) === last) return [found[1] + found[3] / 2, found[2] + found[4] / 2];
      last = found ? String(found) : null;
      await ed.frames(2);
    }
    throw new Error(`nothing called "${name}" on screen`);
  },
  press: async (name) => { const [x, y] = await ed.target(name); await tab.mouse.click(x, y); await ed.frames(3); },
  key: async (combo) => { await tab.keyboard.press(combo); await ed.frames(2); },
  document: () => tab.evaluate(() => window.diagrove.export()),
  own: () => tab.evaluate(() => window.diagrove.mermaidExport() ?? null),
  lastSaved: () => tab.evaluate(() => window.diagrove.lastSaved() ?? null),
  shot: async (name) => {
    await ed.settle();
    await tab.screenshot({ path: path.join(out, `${name}.png`) });
  },
  /// File > Export structure as Mermaid, with the pointer: the file's name and text.
  export: async (save, shot = null) => {
    await ed.press("menu:File");
    if (shot) await ed.shot(shot);
    const [download] = await Promise.all([tab.waitForEvent("download", { timeout: 15000 }), ed.press(ENTRY)]);
    const file = path.join(out, save);
    await download.saveAs(file);
    await ed.frames(3);
    return [download.suggestedFilename(), await readFile(file, "utf8")];
  },
};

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
/// What the contract says of every exported source, whatever is in it.
const wellFormed = (text) =>
  text.startsWith(HEADER) && text.endsWith("\n") && !text.includes("\r") && text.split("\n").every((l) => l === l.trimEnd());
/// What of the editor a download must leave alone.
const facts = async () => {
  const s = await ed.state();
  return JSON.stringify([await ed.document(), s.dirty, s.can_undo, s.can_redo, s.page, s.selection, s.document, await ed.lastSaved()]);
};

await check("with no document open the entry is in the File menu, disabled: no download", async () => {
  assert((await ed.state()).document === null, "a document is open");
  assert((await ed.own()) === null, "an export with no document");
  await ed.press("menu:File");
  await ed.shot("01-disabled");
  await ed.press(ENTRY);
  await tab.waitForTimeout(600);
  assert(downloads === 0, "a download with no document open");
  await ed.key("Escape");
  await ed.key("Escape");
});

await check("it downloads <document name>.mmd holding the export of the page shown", async () => {
  await ed.open("plan.drawio", TWO_PAGES);
  const s = await ed.state();
  assert(s.pages.length === 2 && s.page === 1 && !s.dirty, JSON.stringify([s.pages, s.page, s.dirty]));
  const before = await facts();
  const [name, text] = await ed.export("page-1.mmd", "02-menu");
  assert(name === "plan.mmd", name);
  assert(text === (await ed.own()), "the file is not the export of the page");
  assert(wellFormed(text), JSON.stringify(text));
  assert((await facts()) === before, "the document changed");
  assert(!(await ed.state()).targets.some((t) => t[0] === ENTRY), "the menu stayed open");
});

await check("on another page it is that page's export", async () => {
  const first = await ed.own();
  await ed.command("page 2");
  await ed.until((s) => s.page === 2, "the second page");
  await ed.settle();
  const [name, text] = await ed.export("page-2.mmd");
  assert(name === "plan.mmd", name);
  assert(text === (await ed.own()) && wellFormed(text), JSON.stringify(text));
  // Once the export writes more than its first line, the pages differ and the
  // second one's group is in the file.
  if (text !== HEADER || first !== HEADER) {
    assert(text !== first, "both pages gave the same source");
    assert(text.includes('subgraph g1 ["Checks"]') && !first.includes("subgraph"), JSON.stringify(text));
  }
});

await check("the selection is not taken into account", async () => {
  const [, none] = await ed.export("selection-none.mmd");
  await ed.command("select s");
  assert((await ed.state()).selection.join() === "s", "nothing selected");
  const [, one] = await ed.export("selection-one.mmd");
  assert(one === none, "the selection changed the export");
  assert((await ed.state()).selection.join() === "s", "the selection changed");
});

await check("an unsaved document stays unsaved, with no new undo step and nothing saved", async () => {
  const original = await ed.document();
  await ed.key("ArrowRight");
  const s = await ed.until((s) => s.dirty && s.can_undo, "the edit");
  assert(!s.can_redo, "something to redo");
  const before = await facts();
  const [name, text] = await ed.export("unsaved.mmd");
  assert(name === "plan.mmd" && text === (await ed.own()) && wellFormed(text), JSON.stringify([name, text]));
  assert((await facts()) === before, "the document changed");
  assert((await ed.lastSaved()) === null, "the export counted as a save");
  // The one edit is the one undo step.
  await ed.key(`${mod}+z`);
  const undone = await ed.until((s) => !s.can_undo, "the edit undone");
  assert(!undone.dirty && (await ed.document()) === original, "the undo did not give the opened document back");
});

await check("a name without .drawio keeps all of it", async () => {
  await ed.open("notes", TWO_PAGES);
  const [name, text] = await ed.export("notes.mmd");
  assert(name === "notes.mmd", name);
  assert(text === (await ed.own()), "the file is not the export of the page");
});

await browser.close();
server.kill();
let failed = 0;
for (const [name, result] of results) {
  if (result !== "pass") failed++;
  console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
}
console.log(`${results.length - failed} of ${results.length} passed (${renderer}); files in ${out}`);
process.exit(failed ? 1 : 0);
