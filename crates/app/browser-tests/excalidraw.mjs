// Excalidraw scenes in the built editor (dist-editor/), in headless Chromium:
// opening a scene in each of its three forms (JSON, SVG and PNG with the scene
// embedded), what an unreadable one does, the notes, and pasting a scene from the
// clipboard with its undo.
// docs/specs/07-excalidraw.md, "Contract (M6, first round): import", "Editor".
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/excalidraw.mjs [--renderer webgpu|webgl2] [--out DIR]
//
// Every input is written here; nothing is taken from Excalidraw or from anyone's
// drawings. What the import makes of each element is the judge's business; this
// file checks the editor's part: which reader a file goes to, the document's name,
// that the three forms open as the same document, where the notes and errors show,
// and how pasted cells are inserted.

import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : fallback;
};
const renderer = option("renderer", "webgpu");
const out = path.resolve(option("out", path.join(root, "target/browser-tests/excalidraw", renderer)));
await mkdir(out, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// ---- inputs ------------------------------------------------------------------

/// A small scene: a box with its label, an ellipse, an arrow from one to the
/// other, an embed (approximated, one note) and an element of a type nobody
/// knows (left out, one note). The label has a character outside Latin-1, so the
/// embedded forms must carry it as UTF-8 inside their byte strings.
const elements = [
  { id: "box", type: "rectangle", x: 100, y: 100, width: 160, height: 80, strokeColor: "#1e1e1e", backgroundColor: "#a5d8ff", boundElements: [{ id: "box-text", type: "text" }] },
  { id: "box-text", type: "text", x: 120, y: 130, width: 120, height: 25, containerId: "box", text: "Start → here", originalText: "Start → here" },
  { id: "round", type: "ellipse", x: 420, y: 90, width: 120, height: 100 },
  { id: "link", type: "arrow", x: 260, y: 140, width: 160, height: 0, points: [[0, 0], [160, 0]], startBinding: { elementId: "box" }, endBinding: { elementId: "round" } },
  { id: "video", type: "embeddable", x: 100, y: 260, width: 200, height: 120, link: "https://example.org/watch" },
  { id: "odd", type: "hexagon", x: 0, y: 0, width: 10, height: 10 },
];
const NOTES = ["approximated video: embed drawn as a box with its link", "left out odd: unknown element type hexagon"];
/// Cells the scene gives: box, ellipse, arrow, embed. The text is the box's label.
const CELLS = 4;
const scene = (type) => JSON.stringify({ type, version: 2, source: "diagrove-browser-test", elements, appState: {}, files: {} });
const JSON_FILE = Buffer.from(scene("excalidraw"), "utf8");

/// The scene wrapped as the embedded forms carry it: zlib, each byte one character.
const envelope = (text) =>
  JSON.stringify({ version: "1", encoding: "bstring", compressed: true, encoded: zlib.deflateSync(Buffer.from(text, "utf8")).toString("latin1") });
const svg = (payload) =>
  Buffer.from(
    `<svg version="1.1" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 560 400" width="560" height="400">` +
      `<!-- svg-source:excalidraw --><metadata><!-- payload-type:application/vnd.excalidraw+json -->` +
      `<!-- payload-version:2 --><!-- payload-start -->${payload}<!-- payload-end --></metadata>` +
      `<rect x="0" y="0" width="560" height="400" fill="#ffffff"/></svg>`,
    "utf8",
  );
const SVG_FILE = svg(Buffer.from(envelope(scene("excalidraw")), "latin1").toString("base64"));

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc = (bytes) => {
  let c = 0xffffffff;
  for (const b of bytes) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
  const head = Buffer.alloc(4);
  head.writeUInt32BE(data.length);
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc(body));
  return Buffer.concat([head, body, tail]);
};
/// A 1x1 grey PNG with the text chunk Excalidraw writes its scene into.
const png = (text) => {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(1, 0);
  header.writeUInt32BE(1, 4);
  header[8] = 8; // bit depth; colour type 0 (grey), no interlace
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("tEXt", Buffer.concat([Buffer.from("application/vnd.excalidraw+json\0", "latin1"), Buffer.from(text, "latin1")])),
    chunk("IDAT", zlib.deflateSync(Buffer.from([0, 0x80]))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
};
const PNG_FILE = png(envelope(scene("excalidraw")));

/// Scenes by their marker that cannot be read.
const BROKEN_SVG = svg("this is not base64 !!");
const BROKEN_PNG = png('{"encoding":"bstring","compressed":true,"encoded":"not a zlib stream"}');

const cell = (id, attrs, geometry) => `<mxCell id="${id}" ${attrs}>${geometry}</mxCell>`;
const box = (x, y, w, h) => `<mxGeometry x="${x}" y="${y}" width="${w}" height="${h}" as="geometry"/>`;
/// A `.drawio` file: two shapes and an edge. Its IDs are of the kind the import
/// writes, so pasted cells must not take them.
const DRAWIO = `<mxfile><diagram id="p1" name="First"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>${[
  cell("x1", 'value="One" style="rounded=1;" vertex="1" parent="1"', box(40, 40, 120, 60)),
  cell("x2", 'value="Two" vertex="1" parent="1"', box(240, 40, 120, 60)),
  cell("x3", 'edge="1" parent="1" source="x1" target="x2"', '<mxGeometry relative="1" as="geometry"/>'),
].join("")}</root></mxGraphModel></diagram></mxfile>`;

// ---- the editor --------------------------------------------------------------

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

const context = await browser.newContext({ viewport: { width: 1400, height: 900 } });
const tab = await context.newPage();
tab.on("pageerror", (e) => errors.push(String(e)));
const expected = (t) => t.includes("Failed to load resource") || /WebSocket connection to .* failed/.test(t);
tab.on("console", (m) => m.type() === "error" && !expected(m.text()) && errors.push(m.text()));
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
  /// Hands the editor a file as the open dialog and a drop do once they have read it.
  deliver: async (name, bytes) => {
    await tab.evaluate(([n, b]) => window.diagrove.open(n, Uint8Array.from(atob(b), (c) => c.charCodeAt(0))), [name, Buffer.from(bytes).toString("base64")]);
    await ed.frames(4);
  },
  open: async (name, bytes, shown) => {
    await ed.deliver(name, bytes);
    await ed.until((s) => s.document === shown, shown);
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
  document: () => tab.evaluate(() => window.diagrove.export() ?? null),
  cells: async () => JSON.parse(await tab.evaluate(() => window.diagrove.cells())),
  shot: async (name) => {
    await ed.settle();
    await tab.screenshot({ path: path.join(out, `${name}.png`) });
  },
  /// Gives the canvas the keyboard with a click on an empty corner of it.
  focus: async () => {
    const s = await ed.state();
    await tab.mouse.click((s.canvas_px[0] + s.canvas_px[2]) / s.ppp - 6, (s.canvas_px[1] + s.canvas_px[3]) / s.ppp - 6);
    await ed.frames(3);
  },
  /// A paste as the browser delivers it: a clipboard event with the text.
  paste: async (text) => {
    await tab.evaluate((t) => {
      const data = new DataTransfer();
      data.setData("text/plain", t);
      document.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, text);
    await ed.frames(4);
  },
  /// The same through the page's handle, without the browser's event.
  pasteHook: async (text) => { await tab.evaluate((t) => window.diagrove.paste(t), text); await ed.frames(4); },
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
/// What of the editor a refused file or a paste of other text must leave alone.
const facts = async () => {
  const s = await ed.state();
  return JSON.stringify([await ed.document(), s.dirty, s.can_undo, s.can_redo, s.page, s.pages, s.selection, s.document, s.warnings]);
};
/// The cells of the saved text: id, parent, source and target of each `mxCell`.
/// The ID sits on the `object` wrapper when a cell has one.
const saved = (text) =>
  [...text.matchAll(/(<(?:object|UserObject)\b[^>]*>\s*)?(<mxCell\b[^>]*>)/g)].map(([, wrapper, tag]) => {
    const get = (name, from = tag) => from.match(new RegExp(`\\s${name}="([^"]*)"`))?.[1] ?? null;
    return { id: wrapper ? get("id", wrapper) : get("id"), parent: get("parent"), source: get("source"), target: get("target"), edge: get("edge") === "1" };
  });
/// Every ID of the saved text, in its order.
const idsOf = (text) => [...text.matchAll(/<(?:mxCell|object|UserObject)\b[^>]*?\sid="([^"]*)"/g)].map((m) => m[1]);

let fromJson = null;

await check("the open dialog offers .excalidraw, SVG and PNG next to .drawio, and opens a scene", async () => {
  assert((await ed.state()).document === null, "a document is open");
  const accept = await tab.evaluate(() => window.diagrove.openAccept());
  for (const type of [".drawio", ".excalidraw", ".svg", ".png"]) assert(accept.split(",").includes(type), `${type} is not in ${accept}`);
  await ed.press("menu:File");
  const [chooser] = await Promise.all([tab.waitForEvent("filechooser", { timeout: 15000 }), ed.press("Open…")]);
  assert((await chooser.element().getAttribute("accept")) === accept, "the dialog's types are not the editor's");
  await chooser.setFiles({ name: "sketch.excalidraw", mimeType: "application/json", buffer: JSON_FILE });
  const s = await ed.until((s) => s.document !== null || s.error !== null, "the file to open");
  assert(s.error === null, `error: ${s.error}`);
  assert(s.document === "sketch.drawio", `named ${s.document}`);
  await ed.settle();
  await ed.shot("01-opened-json");
});

await check("a JSON scene is a new, unsaved document with one page and its cells", async () => {
  await ed.open("sketch.excalidraw", JSON_FILE, "sketch.drawio");
  const s = await ed.state();
  assert(same(s.pages, ["Page-1"]) && s.page === 1, JSON.stringify(s.pages));
  assert(s.dirty && !s.can_undo && s.error === null, JSON.stringify([s.dirty, s.can_undo, s.error]));
  const cells = await ed.cells();
  assert(cells.length === CELLS, `${cells.length} cells drawn`);
  assert(cells.filter((c) => c.kind === "edge").length === 1, "no edge");
  fromJson = await ed.document();
  for (const id of ["box", "round", "link", "video"]) assert(fromJson.includes(`excalidrawId="${id}"`), `${id} is not in the document`);
  const edge = saved(fromJson).find((c) => c.edge);
  assert(edge.source && edge.target && edge.source !== edge.target, "the arrow is not attached");
});

await check("the notes are listed in the Notes panel", async () => {
  const s = await ed.state();
  assert(same(s.warnings, NOTES), JSON.stringify(s.warnings));
  if (!s.panels[2]) await ed.command("notes");
  assert((await ed.state()).panels[2], "the Notes panel did not open");
  await ed.shot("02-notes");
  await ed.command("notes");
});

await check("an SVG with the scene embedded opens as the same document", async () => {
  await ed.open("drawing.excalidraw.svg", SVG_FILE, "drawing.drawio");
  const s = await ed.state();
  assert(s.dirty && s.error === null, JSON.stringify([s.dirty, s.error]));
  assert((await ed.document()) === fromJson, "the SVG gave another document than the JSON");
  assert(same(s.warnings, NOTES), JSON.stringify(s.warnings));
});

await check("a PNG with the scene embedded opens as the same document", async () => {
  await ed.open("picture.excalidraw.png", PNG_FILE, "picture.drawio");
  const s = await ed.state();
  assert(s.dirty && s.error === null, JSON.stringify([s.dirty, s.error]));
  assert((await ed.document()) === fromJson, "the PNG gave another document than the JSON");
  assert(same(s.warnings, NOTES), JSON.stringify(s.warnings));
  await ed.shot("03-opened-png");
});

await check("the content decides, not the name: a scene called .drawio, a .drawio file called .excalidraw", async () => {
  await ed.open("renamed.drawio", JSON_FILE, "renamed.drawio");
  assert((await ed.document()) === fromJson, "the scene was not imported");
  await ed.open("plain.excalidraw", Buffer.from(DRAWIO), "plain.excalidraw");
  const s = await ed.state();
  assert(same(s.pages, ["First"]) && !s.dirty && s.warnings.length === 0, JSON.stringify([s.pages, s.dirty, s.warnings]));
});

await check("an unreadable scene shows an error and changes nothing", async () => {
  await ed.open("kept.excalidraw", JSON_FILE, "kept.drawio");
  const before = await facts();
  for (const [name, bytes] of [["broken.excalidraw.svg", BROKEN_SVG], ["broken.excalidraw.png", BROKEN_PNG], ["broken.excalidraw", Buffer.from('{"type":"excalidraw","elements":[')]]) {
    await ed.deliver(name, bytes);
    const s = await ed.until((s) => s.error !== null, `an error for ${name}`);
    assert(s.error.startsWith(`${name}: `) && s.error.length > name.length + 2, `error: ${s.error}`);
    assert(s.document === "kept.drawio", `the document is ${s.document}`);
    if (name.endsWith(".svg")) await ed.shot("04-unreadable");
    await tab.evaluate(() => window.diagrove.command("dismiss-error"));
    await ed.until((s) => s.error === null, "the error dismissed");
    assert((await facts()) === before, `${name} changed the document`);
  }
});

/// The document before the paste and after it, as the editor saves them.
let beforePaste = null;
let pastedOnce = null;

await check("a pasted clipboard scene is inserted with fresh IDs, attached, in the middle of the view, selected", async () => {
  await ed.open("target.drawio", Buffer.from(DRAWIO), "target.drawio");
  const before = (beforePaste = await ed.document());
  const had = await ed.cells();
  await ed.focus();
  await ed.paste(scene("excalidraw/clipboard"));
  const s = await ed.until((s) => s.can_undo, "the paste");
  await ed.settle();
  assert(s.error === null && s.document === "target.drawio" && same(s.pages, ["First"]), JSON.stringify([s.error, s.document, s.pages]));
  assert(s.dirty && !s.can_redo, "not one new edit");
  const now = await ed.cells();
  const added = now.filter((c) => !had.some((h) => h.id === c.id));
  assert(now.length === had.length + CELLS && added.length === CELLS, `${added.length} cells added`);
  for (const h of had) assert(same(now.find((c) => c.id === h.id), h), `${h.id} changed`);
  // Fresh IDs: none of the import's own, none twice.
  const text = await ed.document();
  const ids = idsOf(text);
  assert(new Set(ids).size === ids.length, "an ID is used twice");
  assert(same(idsOf(before), ids.slice(0, idsOf(before).length)), "the cells that were there moved or changed");
  // Parents and terminals follow: the arrow joins two of the new shapes.
  const cells = saved(text);
  const edge = cells.find((c) => c.edge && added.some((a) => a.id === c.id));
  const shapes = added.filter((a) => a.kind === "shape").map((a) => a.id);
  assert(edge && shapes.includes(edge.source) && shapes.includes(edge.target) && edge.source !== edge.target, `the arrow: ${JSON.stringify(edge ?? null)}`);
  assert(added.every((a) => a.parent === "1"), "a pasted cell is not on the layer");
  // Selected: exactly the pasted cells.
  assert(same([...s.selection].sort(), added.map((a) => a.id).sort()), JSON.stringify(s.selection));
  // Placed around the middle of the view.
  const left = Math.min(...added.map((a) => a.frame[0]));
  const top = Math.min(...added.map((a) => a.frame[1]));
  const right = Math.max(...added.map((a) => a.frame[0] + a.frame[2]));
  const bottom = Math.max(...added.map((a) => a.frame[1] + a.frame[3]));
  const middle = [s.origin[0] + s.canvas_px[2] / s.ppp / s.zoom / 2, s.origin[1] + s.canvas_px[3] / s.ppp / s.zoom / 2];
  assert(Math.abs((left + right) / 2 - middle[0]) <= 2 && Math.abs((top + bottom) / 2 - middle[1]) <= 2, JSON.stringify([[left, top, right, bottom], middle]));
  // The cells keep their places to each other: the ellipse is 320 right of the box.
  const [first, second] = added.filter((a) => a.kind === "shape");
  assert(Math.abs(second.frame[0] - first.frame[0] - 320) < 0.01 && Math.abs(second.frame[1] - first.frame[1] + 10) < 0.01, JSON.stringify([first.frame, second.frame]));
  // Its notes join the list.
  assert(same(s.warnings, NOTES), JSON.stringify(s.warnings));
  pastedOnce = text;
  await ed.shot("05-pasted");
});

await check("one undo takes the paste back, redo brings it again", async () => {
  await ed.key(`${mod}+z`);
  const undone = await ed.until((s) => !s.can_undo, "the undo");
  assert((await ed.document()) === beforePaste, "the undo did not give the opened document back");
  assert(!undone.dirty && undone.can_redo && undone.selection.length === 0, JSON.stringify([undone.dirty, undone.can_redo, undone.selection]));
  await ed.key(`${mod}+Shift+z`);
  await ed.until((s) => s.can_undo && !s.can_redo, "the redo");
  assert((await ed.document()) === pastedOnce, "the redo did not give the pasted cells back");
});

await check("a second paste takes other IDs and is its own undo step", async () => {
  await ed.pasteHook(scene("excalidraw"));
  await ed.until(async () => idsOf(await ed.document()).length === idsOf(pastedOnce).length + CELLS, "the second paste");
  const ids = idsOf(await ed.document());
  assert(new Set(ids).size === ids.length, "an ID is used twice");
  const s = await ed.state();
  assert(s.selection.length === CELLS && s.selection.every((id) => !idsOf(pastedOnce).includes(id)), JSON.stringify(s.selection));
  await ed.key(`${mod}+z`);
  await ed.until(async () => (await ed.document()) === pastedOnce, "the second paste undone");
  assert((await ed.state()).can_undo, "the first paste went with it");
});

await check("other pasted text does nothing", async () => {
  await ed.focus();
  const before = await facts();
  for (const text of ["just words", '{"type":"other","elements":[]}', '{"elements":3}', DRAWIO]) {
    await ed.paste(text);
    await ed.pasteHook(text);
  }
  await ed.frames(6);
  assert((await facts()) === before, "something changed");
  assert((await ed.state()).error === null, "an error is shown");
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
