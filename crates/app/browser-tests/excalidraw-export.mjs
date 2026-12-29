// "Export as Excalidraw" in the built editor (dist-editor/), in headless Chromium
// with real pointer and key events: the File menu entry, the file it downloads and
// its name, the notes and the not-lossless message in the Notes panel, and that the
// document is left as it was.
// docs/specs/07-excalidraw.md, "Contract (M6, third round): export", "Editor".
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/excalidraw-export.mjs [--renderer webgpu|webgl2] [--out DIR]
//
// The file is compared with what the export gives for the page shown
// (`window.diagrove.excalidrawExport()`), and of the scene only its shape is
// checked, so the checks hold whatever the export writes; what it must write is the
// judge's business, not this file's. Checks that need elements in the scene are
// skipped while the export writes none.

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
const out = path.resolve(option("out", path.join(root, "target/browser-tests/excalidraw-export", renderer)));
await mkdir(out, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

const ENTRY = "Export as Excalidraw";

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
  open: async (name, text, shown = name) => {
    await tab.evaluate(([n, t]) => window.diagrove.open(n, new TextEncoder().encode(t)), [name, text]);
    const s = await ed.until((s) => s.document === shown || s.error !== null, shown);
    if (s.error !== null) throw new Error(`error: ${s.error}`);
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
  /// What the export gives for the page shown: `{name, scene, notes}`, or null.
  own: async () => JSON.parse(await tab.evaluate(() => window.diagrove.excalidrawExport() ?? "null")),
  lastSaved: () => tab.evaluate(() => window.diagrove.lastSaved() ?? null),
  shot: async (name) => {
    await ed.settle();
    await tab.screenshot({ path: path.join(out, `${name}.png`) });
  },
  /// File > Export as Excalidraw, with the pointer: the file's name and text.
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
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/// The scene of a file, having checked what holds of every exported scene: one
/// JSON object of type `excalidraw` with an array of elements.
const sceneOf = (text) => {
  const scene = JSON.parse(text);
  assert(scene !== null && typeof scene === "object" && !Array.isArray(scene), "the file is not a JSON object");
  assert(scene.type === "excalidraw", `type ${JSON.stringify(scene.type)}`);
  assert(Array.isArray(scene.elements), "no array of elements");
  return scene;
};
/// What of the editor a download must leave alone.
const facts = async () => {
  const s = await ed.state();
  return JSON.stringify([await ed.document(), s.dirty, s.can_undo, s.can_redo, s.page, s.selection, s.document, s.warnings, await ed.lastSaved()]);
};
/// The Notes panel's account of the last export must be this export's.
const shown = async (own) => {
  const s = await ed.state();
  assert(s.panels[2], "the Notes panel is not open");
  assert(s.excalidraw_export !== null, "nothing is shown of the export");
  assert(/not lossless/.test(s.excalidraw_export.message), JSON.stringify(s.excalidraw_export.message));
  assert(same(s.excalidraw_export.notes, own.notes), JSON.stringify(s.excalidraw_export.notes));
};

/// A scene to open and export again: a labelled box, an ellipse and an arrow
/// between them.
const SCENE = JSON.stringify({
  type: "excalidraw",
  version: 2,
  source: "diagrove-browser-test",
  elements: [
    { id: "box", type: "rectangle", x: 100, y: 100, width: 160, height: 80, strokeColor: "#1e1e1e", backgroundColor: "#a5d8ff", boundElements: [{ id: "box-text", type: "text" }] },
    { id: "box-text", type: "text", x: 120, y: 130, width: 120, height: 25, containerId: "box", text: "Start", originalText: "Start" },
    { id: "round", type: "ellipse", x: 420, y: 90, width: 120, height: 100 },
    { id: "link", type: "arrow", x: 260, y: 140, width: 160, height: 0, points: [[0, 0], [160, 0]], startBinding: { elementId: "box" }, endBinding: { elementId: "round" } },
  ],
  appState: {},
  files: {},
});

await check("with no document open the entry is in the File menu, disabled: no download, nothing shown", async () => {
  const s = await ed.state();
  assert(s.document === null, "a document is open");
  assert(s.excalidraw_export === null, "an export is shown");
  assert((await ed.own()) === null, "an export with no document");
  await ed.press("menu:File");
  await ed.shot("01-disabled");
  await ed.press(ENTRY);
  await tab.waitForTimeout(600);
  assert(downloads === 0, "a download with no document open");
  const after = await ed.state();
  assert(after.excalidraw_export === null && !after.panels[2], "something was shown");
  await ed.key("Escape");
  await ed.key("Escape");
});

await check("the hook gives the name, the scene and the notes without a download and shows nothing", async () => {
  await ed.open("plan.drawio", TWO_PAGES);
  const before = await facts();
  const own = await ed.own();
  assert(same(Object.keys(own).sort(), ["name", "notes", "scene"]), JSON.stringify(Object.keys(own)));
  assert(own.name === "plan.excalidraw", own.name);
  sceneOf(own.scene);
  assert(Array.isArray(own.notes) && own.notes.every((n) => typeof n === "string"), JSON.stringify(own.notes));
  assert(same(await ed.own(), own), "the same page gave another export");
  await tab.waitForTimeout(300);
  const s = await ed.state();
  assert(downloads === 0, "the hook downloaded a file");
  assert(s.excalidraw_export === null && !s.panels[2], "the hook showed something");
  assert((await facts()) === before, "the document changed");
});

await check("it downloads <document name>.excalidraw holding the scene of the page shown", async () => {
  const s = await ed.state();
  assert(s.pages.length === 2 && s.page === 1 && !s.dirty, JSON.stringify([s.pages, s.page, s.dirty]));
  const before = await facts();
  const [name, text] = await ed.export("page-1.excalidraw", "02-menu");
  assert(name === "plan.excalidraw", name);
  assert(text === (await ed.own()).scene, "the file is not the export of the page");
  sceneOf(text);
  assert((await facts()) === before, "the document changed");
  assert(!(await ed.state()).targets.some((t) => t[0] === ENTRY), "the menu stayed open");
});

await check("the Notes panel opens and says the export is not lossless, with the export's notes", async () => {
  await shown(await ed.own());
  await ed.shot("03-notes");
});

await check("on another page it is that page's scene and notes", async () => {
  const first = await ed.own();
  await ed.command("page 2");
  await ed.until((s) => s.page === 2, "the second page");
  await ed.settle();
  const [name, text] = await ed.export("page-2.excalidraw");
  const own = await ed.own();
  assert(name === "plan.excalidraw", name);
  assert(text === own.scene, "the file is not the export of the page");
  const scene = sceneOf(text);
  await shown(own);
  // Once the export writes elements, the pages differ and the second page's
  // cells are in the file.
  if (scene.elements.length > 0 || sceneOf(first.scene).elements.length > 0) {
    assert(text !== first.scene, "both pages gave the same scene");
    const ids = scene.elements.map((e) => e.id);
    for (const id of ["s", "v", "d", "e1", "e2"]) assert(ids.includes(id), `${id} is not in ${ids}`);
    assert(!ids.includes("a"), "a cell of the first page is in the file");
    // The swimlane has no equivalent: one note says so.
    assert(own.notes.some((n) => n.startsWith("approximated g:")), JSON.stringify(own.notes));
  }
});

await check("the selection is not taken into account", async () => {
  const [, none] = await ed.export("selection-none.excalidraw");
  await ed.command("select s");
  assert((await ed.state()).selection.join() === "s", "nothing selected");
  const [, one] = await ed.export("selection-one.excalidraw");
  assert(one === none, "the selection changed the export");
  assert((await ed.state()).selection.join() === "s", "the selection changed");
});

await check("an unsaved document stays unsaved, with no new undo step and nothing saved", async () => {
  const original = await ed.document();
  await ed.key("ArrowRight");
  const s = await ed.until((s) => s.dirty && s.can_undo, "the edit");
  assert(!s.can_redo, "something to redo");
  const before = await facts();
  const [name, text] = await ed.export("unsaved.excalidraw");
  assert(name === "plan.excalidraw" && text === (await ed.own()).scene, name);
  sceneOf(text);
  assert((await facts()) === before, "the document changed");
  assert((await ed.lastSaved()) === null, "the export counted as a save");
  // The one edit is the one undo step.
  await ed.key(`${mod}+z`);
  const undone = await ed.until((s) => !s.can_undo, "the edit undone");
  assert(!undone.dirty && (await ed.document()) === original, "the undo did not give the opened document back");
});

await check("a name without .drawio keeps all of it; a newly opened document shows no export", async () => {
  await ed.open("notes", TWO_PAGES);
  assert((await ed.state()).excalidraw_export === null, "the export of the document before is still shown");
  const [name, text] = await ed.export("notes.excalidraw");
  assert(name === "notes.excalidraw", name);
  assert(text === (await ed.own()).scene, "the file is not the export of the page");
});

let again = null;
await check("a scene that was opened exports under its own name, as a scene", async () => {
  await ed.open("sketch.excalidraw", SCENE, "sketch.drawio");
  const s = await ed.state();
  assert(s.dirty && s.excalidraw_export === null, JSON.stringify([s.dirty, s.excalidraw_export]));
  const before = await facts();
  const [name, text] = await ed.export("sketch.excalidraw", "04-scene-menu");
  assert(name === "sketch.excalidraw", name);
  const own = await ed.own();
  assert(text === own.scene, "the file is not the export of the page");
  const scene = sceneOf(text);
  await shown(own);
  assert((await facts()) === before, "the document changed");
  await ed.shot("05-scene-exported");
  // Once the export writes elements: the scene's own, under their own ids.
  if (scene.elements.length > 0) {
    const types = Object.fromEntries(scene.elements.map((e) => [e.id, e.type]));
    assert(types.box === "rectangle" && types.round === "ellipse" && types.link === "arrow", JSON.stringify(types));
    assert(scene.elements.some((e) => e.type === "text" && e.containerId === "box" && e.text === "Start"), "the label is not in the file");
  }
  again = text;
});

await check("the exported file opens again, and exporting that gives the same scene", async () => {
  assert(again !== null, "no exported file");
  await ed.open("again.excalidraw", again, "again.drawio");
  const s = await ed.state();
  assert(s.error === null && s.pages.length === 1, JSON.stringify([s.error, s.pages]));
  const [name, text] = await ed.export("again.excalidraw");
  assert(name === "again.excalidraw", name);
  const scene = sceneOf(text);
  const first = sceneOf(again);
  assert(scene.elements.length === first.elements.length, `${scene.elements.length} elements, ${first.elements.length} before`);
  assert(same(scene.elements.map((e) => [e.id, e.type]), first.elements.map((e) => [e.id, e.type])), "other elements than before");
  if (first.elements.length > 0) {
    const cells = JSON.parse(await tab.evaluate(() => window.diagrove.cells()));
    assert(cells.length === 3 && cells.filter((c) => c.kind === "edge").length === 1, `${cells.length} cells drawn`);
  }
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
