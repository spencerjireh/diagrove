// Drives the built editor (dist-editor/) in headless Chromium with real pointer and
// key events, saves through the browser's download, and checks the saved files.
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example saved_diff
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/edit.mjs [--renderer webgpu|webgl2] [--out DIR]
//       [--reference http://127.0.0.1:18000/] [--bench]
//
// playwright-core is not a dependency of the repository; point PLAYWRIGHT_CORE at an
// installed copy (or have it resolvable from here). CHROMIUM may name the browser
// binary. `--reference` also posts every saved file to a running draw.io export
// server (scripts/reference) and requires a PNG back. `--bench` measures the frame
// rate of a drag on synthetic diagrams instead of running the checks.
//
// Each check opens a corpus file, edits it, presses Ctrl/Cmd+S, takes the download
// and compares it with the original using the comparison of `diagrove roundtrip`
// (example `saved_diff`): the differences must be exactly the ones the edit means.

import { createServer } from "node:http";
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { execFileSync } from "node:child_process";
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
const out = path.resolve(option("out", path.join(root, "target/browser-tests", renderer)));
const reference = option("reference", null);
const dist = path.join(root, "dist-editor");
const diffTool = path.join(root, "target/debug/examples/saved_diff");

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// ---- a static server for dist-editor ---------------------------------------------

const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm" };
const server = createServer(async (request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname);
  const file = path.join(dist, name === "/" ? "index.html" : name);
  try {
    const body = await readFile(file);
    response.writeHead(200, {
      "content-type": types[path.extname(file)] ?? "application/octet-stream",
    });
    response.end(body);
  } catch {
    response.writeHead(404);
    response.end();
  }
});
await new Promise((done) => server.listen(0, "127.0.0.1", done));
const base = `http://127.0.0.1:${server.address().port}/`;

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM || undefined,
  args: ["--enable-unsafe-webgpu", "--enable-gpu", "--use-angle=metal", "--ignore-gpu-blocklist"],
});
const mod = process.platform === "darwin" ? "Meta" : "Control";

// ---- helpers ---------------------------------------------------------------------

async function open(file, size = { width: 1400, height: 900 }) {
  const context = await browser.newContext({ viewport: size, acceptDownloads: true });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  // This file server has no account routes: the editor asks for them once, takes
  // the 404 as "no server here", and the browser logs each one.
  page.on("console", (m) => m.type() === "error" && !m.text().includes("Failed to load resource") && errors.push(m.text()));
  const query = renderer === "webgl2" ? "?renderer=webgl2" : "";
  await page.goto(base + query);
  // Until the editor has started, `window.diagrove` is the canvas element of that id.
  await page.waitForFunction(() => typeof window.diagrove?.state === "function" && window.diagrove.state(), null, {
    timeout: 60000,
  });
  const editor = new Editor(page, errors);
  if (file) {
    await editor.command(`open-url samples/${file}`);
    await page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
  }
  await editor.command("panels off");
  await editor.settle();
  const backend = (await editor.state()).backend;
  const want = renderer === "webgl2" ? "WebGL2" : "WebGPU";
  if (backend !== want) throw new Error(`the page runs on ${backend}, not ${want}`);
  return editor;
}

class Editor {
  constructor(page, errors) {
    this.page = page;
    this.errors = errors;
  }
  async state() {
    return JSON.parse(await this.page.evaluate(() => window.diagrove.state()));
  }
  async command(line) {
    await this.page.evaluate((l) => window.diagrove.command(l), line);
    await this.frames(2);
  }
  async frames(n) {
    for (let i = 0; i < n; i++) {
      await this.page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
    }
  }
  /// Waits until the canvas shows the document as it is: no tile missing or stale.
  async settle() {
    await this.frames(2);
    await this.page.waitForFunction(
      () => {
        const s = JSON.parse(window.diagrove.state());
        return s.missing === 0 && s.stale === 0 && !s.dragging;
      },
      null,
      { timeout: 30000 },
    );
    await this.frames(1);
  }
  async cells() {
    return JSON.parse(await this.page.evaluate(() => window.diagrove.cells()));
  }
  async frame(id) {
    const f = await this.page.evaluate((i) => window.diagrove.frame(i), id);
    return f ? Array.from(f) : null;
  }
  /// CSS position of a page point.
  async at(x, y) {
    const s = await this.state();
    return [
      s.canvas_px[0] / s.ppp + (x - s.origin[0]) * s.zoom,
      s.canvas_px[1] / s.ppp + (y - s.origin[1]) * s.zoom,
    ];
  }
  /// CSS position of a point of a frame given as fractions, rotation applied.
  async point(id, fx, fy, dx = 0, dy = 0) {
    const [x, y, w, h, degrees] = await this.frame(id);
    const [cx, cy] = [x + w / 2, y + h / 2];
    const s = await this.state();
    const [px, py] = [x + fx * w + dx / s.zoom, y + fy * h + dy / s.zoom];
    const a = (degrees * Math.PI) / 180;
    const [rx, ry] = [px - cx, py - cy];
    return this.at(cx + rx * Math.cos(a) - ry * Math.sin(a), cy + rx * Math.sin(a) + ry * Math.cos(a));
  }
  async click(id, modifiers = []) {
    const [x, y] = await this.point(id, 0.5, 0.5);
    for (const m of modifiers) await this.page.keyboard.down(m);
    await this.page.mouse.click(x, y);
    for (const m of modifiers) await this.page.keyboard.up(m);
    await this.frames(2);
  }
  /// A real drag: press, move in steps, release.
  async drag(from, to, modifiers = []) {
    const mouse = this.page.mouse;
    await mouse.move(from[0], from[1]);
    await this.frames(1);
    for (const m of modifiers) await this.page.keyboard.down(m);
    await mouse.down();
    const steps = 12;
    for (let i = 1; i <= steps; i++) {
      await mouse.move(
        from[0] + ((to[0] - from[0]) * i) / steps,
        from[1] + ((to[1] - from[1]) * i) / steps,
      );
      await this.frames(1);
    }
    const during = await this.state();
    await mouse.up();
    for (const m of modifiers) await this.page.keyboard.up(m);
    await this.settle();
    return during;
  }
  async key(combo) {
    await this.page.keyboard.press(combo);
    await this.frames(2);
  }
  /// Ctrl/Cmd+S and the file the browser was handed.
  async save(name) {
    const [download] = await Promise.all([
      this.page.waitForEvent("download", { timeout: 15000 }),
      this.page.keyboard.press(`${mod}+s`),
    ]);
    const file = path.join(out, name);
    await download.saveAs(file);
    await this.frames(2);
    return file;
  }
  async screenshot(name) {
    await this.page.screenshot({ path: path.join(out, name) });
  }
  async close() {
    if (this.errors.length) throw new Error(`page errors: ${this.errors.join("; ")}`);
    await this.page.context().close();
  }
}

/// Shapes directly in a layer, without children, that a click on their centre
/// selects; the ones with edges attached first when `connected`.
async function candidates(editor, { connected = false, count = 1 } = {}) {
  const cells = await editor.cells();
  const byId = new Map(cells.map((c) => [c.id, c]));
  const s = await editor.state();
  const [cw, ch] = [s.canvas_px[2] / s.ppp, s.canvas_px[3] / s.ppp];
  const found = [];
  const pool = cells
    .filter((c) => c.kind === "shape" && c.children === 0 && !byId.has(c.parent))
    .filter((c) => c.frame[2] >= 30 && c.frame[3] >= 20 && c.frame[4] === 0)
    .sort((a, b) => (connected ? b.edges - a.edges : a.edges - b.edges));
  for (const c of pool) {
    const [x, y] = await editor.point(c.id, 0.5, 0.5);
    if (x < 40 || y < 40 || x > cw - 160 || y > ch - 160) continue;
    await editor.page.mouse.click(x, y);
    await editor.frames(2);
    const selection = (await editor.state()).selection;
    if (selection.length === 1 && selection[0] === c.id) {
      found.push(c);
      if (found.length === count) break;
    }
  }
  await editor.key("Escape");
  if (found.length < count) throw new Error("not enough shapes to act on");
  return found;
}

function differences(original, saved) {
  const text = execFileSync(diffTool, [original, saved], { encoding: "utf8" });
  return text
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const [cls, kind, where, detail] = line.split("\t");
      return { cls, kind, where, detail };
    });
}

function expect(condition, message) {
  if (!condition) throw new Error(message);
}

/// Every difference is in one of `ids`' cells and satisfies `allowed`.
function onlyCells(diffs, ids, allowed, what) {
  for (const d of diffs) {
    const cell = ids.find((id) => d.where.includes(id) || d.detail.includes(id));
    expect(cell !== undefined, `${what}: a difference outside the edited cells: ${JSON.stringify(d)}`);
    expect(allowed(d), `${what}: an unexpected difference: ${JSON.stringify(d)}`);
  }
}

const geometryOnly = (d) => /mxGeometry.*@(x|y|width|height)$/.test(d.where);
const close = (a, b, slack = 1e-6) => Math.abs(a - b) <= slack;

async function drawioOpens(file) {
  if (!reference) return null;
  const body = new URLSearchParams({
    format: "png",
    scale: "1",
    border: "0",
    from: "0",
    xml: await readFile(file, "utf8"),
  });
  // The export server renders one request at a time and answers 500 to a request
  // that arrives while another is being rendered (also for unedited corpus files),
  // so a refused request is repeated.
  let bytes;
  let status;
  for (let attempt = 0; attempt < 60; attempt++) {
    const response = await fetch(reference, { method: "POST", body });
    status = response.status;
    bytes = Buffer.from(await response.arrayBuffer());
    if (status === 200 && bytes.subarray(1, 4).toString() === "PNG") break;
    await new Promise((r) => setTimeout(r, 700 + Math.random() * 2500));
  }
  const png = bytes.subarray(1, 4).toString() === "PNG";
  expect(status === 200 && png, `draw.io did not render ${file}: HTTP ${status}`);
  await writeFile(file.replace(/\.drawio$/, ".drawio-reference.png"), bytes);
  return bytes.length;
}

/// Opens a saved file in a fresh editor and returns the frames of `ids`, checking
/// that saving it again gives the same text.
async function reopen(file, ids) {
  const editor = await open(null);
  const text = await readFile(file, "utf8");
  await editor.page.evaluate(
    ([name, t]) => window.diagrove.open(name, new TextEncoder().encode(t)),
    [path.basename(file), text],
  );
  await editor.page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
  await editor.settle();
  const state = await editor.state();
  expect(state.error === null, `reopening ${file}: ${state.error}`);
  const again = await editor.page.evaluate(() => window.diagrove.export());
  expect(again === text, `saving ${file} again changes it`);
  const frames = {};
  for (const id of ids) frames[id] = await editor.frame(id);
  await editor.close();
  return frames;
}

// ---- the checks ------------------------------------------------------------------

const checks = [];
const check = (name, file, run) => checks.push({ name, file, run });
const original = (file) => path.join(root, "corpus/real", file);

check("move", "flowchart-order-fulfilment.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor, { connected: true });
  const from = await editor.point(cell.id, 0.5, 0.5);
  const during = await editor.drag(from, [from[0] + 87, from[1] + 46]);
  expect(during.dragging, "no drag was in progress while the pointer moved");
  await editor.screenshot(`${name}.png`);
  const state = await editor.state();
  expect(state.dirty && state.can_undo, "the document is not marked as changed");
  const moved = await editor.frame(cell.id);
  const [dx, dy] = [moved[0] - cell.frame[0], moved[1] - cell.frame[1]];
  // The pointer moved (87, 46) CSS px; at this zoom that is this many page units,
  // which snaps to the grid of 10 (or to a guide within half a grid step).
  const [wx, wy] = [87 / state.zoom, 46 / state.zoom];
  expect(Math.abs(dx - wx) <= 5.01 && Math.abs(dy - wy) <= 5.01, `moved by ${dx},${dy}, wanted about ${wx},${wy}`);
  const saved = await editor.save(`${name}.drawio`);
  expect(!(await editor.state()).dirty, "still marked as changed after saving");
  const diffs = differences(original(file), saved);
  expect(diffs.length >= 1, "the saved file equals the original");
  onlyCells(diffs, [cell.id], (d) => /mxGeometry.*@(x|y)$/.test(d.where), name);
  const frames = await reopen(saved, [cell.id]);
  expect(close(frames[cell.id][0], moved[0]) && close(frames[cell.id][1], moved[1]), "the move is not in the reopened file");
  return { saved, cells: [cell.id], note: `moved by (${dx}, ${dy})` };
});

check("move-alt", "architecture-web-service.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  const from = await editor.point(cell.id, 0.5, 0.5);
  await editor.drag(from, [from[0] + 33, from[1] - 21], ["Alt"]);
  const state = await editor.state();
  const moved = await editor.frame(cell.id);
  const [dx, dy] = [moved[0] - cell.frame[0], moved[1] - cell.frame[1]];
  // Alt: no grid, no guides; the delta is the pointer's, to a hundredth.
  expect(close(dx, 33 / state.zoom, 0.011) && close(dy, -21 / state.zoom, 0.011), `moved by ${dx},${dy}`);
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [cell.id], (d) => /mxGeometry.*@(x|y)$/.test(d.where), name);
  await reopen(saved, [cell.id]);
  return { saved, cells: [cell.id], note: `moved by (${dx}, ${dy}) without snapping` };
});

check("resize", "flowchart-order-fulfilment.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  await editor.click(cell.id);
  const from = await editor.point(cell.id, 1, 1);
  await editor.drag(from, [from[0] + 60, from[1] + 40]);
  await editor.screenshot(`${name}.png`);
  const now = await editor.frame(cell.id);
  expect(close(now[0], cell.frame[0]) && close(now[1], cell.frame[1]), "the top left corner moved");
  expect(now[2] > cell.frame[2] && now[3] > cell.frame[3], `size ${now[2]}x${now[3]} did not grow`);
  expect(close((now[0] + now[2]) % 10, 0) && close((now[1] + now[3]) % 10, 0), "the dragged corner is not on the grid");
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  expect(diffs.length >= 1, "the saved file equals the original");
  onlyCells(diffs, [cell.id], (d) => /mxGeometry.*@(width|height)$/.test(d.where), name);
  const frames = await reopen(saved, [cell.id]);
  expect(close(frames[cell.id][2], now[2]) && close(frames[cell.id][3], now[3]), "the size is not in the reopened file");
  return { saved, cells: [cell.id], note: `${cell.frame[2]}x${cell.frame[3]} to ${now[2]}x${now[3]}` };
});

check("resize-top-left", "network-office-lan.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  await editor.click(cell.id);
  const from = await editor.point(cell.id, 0, 0);
  await editor.drag(from, [from[0] - 30, from[1] - 20]);
  const now = await editor.frame(cell.id);
  expect(close(now[0] + now[2], cell.frame[0] + cell.frame[2]) && close(now[1] + now[3], cell.frame[1] + cell.frame[3]), "the bottom right corner moved");
  expect(now[2] > cell.frame[2] && now[3] > cell.frame[3], "did not grow");
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [cell.id], geometryOnly, name);
  await reopen(saved, [cell.id]);
  return { saved, cells: [cell.id], note: `to ${now.slice(0, 4).join(",")}` };
});

check("rotate", "flowchart-order-fulfilment.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  await editor.click(cell.id);
  const from = await editor.point(cell.id, 1, 0, 12, -12);
  const centre = await editor.point(cell.id, 0.5, 0.5);
  await editor.drag(from, [centre[0] + 150, centre[1] + 1]);
  await editor.screenshot(`${name}.png`);
  const now = await editor.frame(cell.id);
  expect(now[4] > 20 && now[4] < 90 && Number.isInteger(now[4]), `rotation ${now[4]}`);
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  expect(diffs.length === 1, `expected one difference, got ${JSON.stringify(diffs)}`);
  onlyCells(diffs, [cell.id], (d) => /@style$/.test(d.where) && d.detail.includes("rotation="), name);
  const frames = await reopen(saved, [cell.id]);
  expect(close(frames[cell.id][4], now[4]), "the rotation is not in the reopened file");
  return { saved, cells: [cell.id], note: `rotated to ${now[4]} degrees` };
});

check("arrow-keys", "org-chart-company.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  await editor.click(cell.id);
  for (let i = 0; i < 3; i++) await editor.key("ArrowRight");
  await editor.key("Shift+ArrowDown");
  await editor.settle();
  const now = await editor.frame(cell.id);
  expect(close(now[0], cell.frame[0] + 3) && close(now[1], cell.frame[1] + 10), `at ${now[0]},${now[1]}`);
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [cell.id], (d) => /mxGeometry.*@(x|y)$/.test(d.where), name);
  // The four presses came within 400 ms of each other: one undo step.
  await editor.key(`${mod}+z`);
  await editor.settle();
  const back = await editor.frame(cell.id);
  expect(close(back[0], cell.frame[0]) && close(back[1], cell.frame[1]), "one undo did not take back the arrow keys");
  await reopen(saved, [cell.id]);
  return { saved, cells: [cell.id], note: "3 right, 1 grid step down" };
});

check("undo-redo", "state-machine-document-review.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor, { connected: true });
  const from = await editor.point(cell.id, 0.5, 0.5);
  await editor.drag(from, [from[0] + 70, from[1] + 30]);
  const moved = await editor.frame(cell.id);
  await editor.key(`${mod}+z`);
  await editor.settle();
  const undone = await editor.frame(cell.id);
  expect(close(undone[0], cell.frame[0]) && close(undone[1], cell.frame[1]), "undo did not put the shape back");
  const state = await editor.state();
  expect(!state.dirty && !state.can_undo && state.can_redo, "undo to the start should leave nothing changed");
  const savedUndone = await editor.save(`${name}-undone.drawio`);
  expect(differences(original(file), savedUndone).length === 0, "after undo the saved file differs from the original");
  await editor.key(`${mod}+Shift+z`);
  await editor.settle();
  const redone = await editor.frame(cell.id);
  expect(close(redone[0], moved[0]) && close(redone[1], moved[1]), "redo did not move the shape again");
  await editor.key(`${mod}+z`);
  await editor.key(`${mod}+y`);
  await editor.settle();
  const again = await editor.frame(cell.id);
  expect(close(again[0], moved[0]), "Ctrl+Y did not redo");
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [cell.id], (d) => /mxGeometry.*@(x|y)$/.test(d.where), name);
  await reopen(saved, [cell.id]);
  return { saved, cells: [cell.id], note: "move, undo (saved: equal to the original), redo" };
});

check("delete", "flowchart-order-fulfilment.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor, { connected: true });
  const before = await editor.cells();
  await editor.click(cell.id);
  await editor.key("Delete");
  await editor.settle();
  await editor.screenshot(`${name}.png`);
  const after = await editor.cells();
  expect(after.length === before.length - 1, `${before.length - after.length} cells went, wanted 1`);
  expect(!after.some((c) => c.id === cell.id), "the shape is still there");
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  const gone = diffs.filter((d) => d.kind === "element missing");
  expect(gone.some((d) => (d.where + d.detail).includes(cell.id)), `the cell is not reported missing: ${JSON.stringify(diffs)}`);
  // Everything else is the freed ends of the edges that were attached to it.
  const rest = diffs.filter((d) => !(d.where + d.detail).includes(cell.id));
  for (const d of rest) {
    expect(/@(source|target)$|mxPoint|mxGeometry/.test(d.where + d.detail), `${name}: unexpected ${JSON.stringify(d)}`);
  }
  await reopen(saved, []);
  // Undo brings it back exactly.
  await editor.key(`${mod}+z`);
  await editor.settle();
  const undone = await editor.save(`${name}-undone.drawio`);
  expect(differences(original(file), undone).length === 0, "undoing the delete does not restore the file");
  return { saved, cells: [cell.id], note: `deleted; ${cell.edges} attached edges kept with free ends` };
});

check("delete-with-edges", "flowchart-incident-triage.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor, { connected: true });
  const before = await editor.cells();
  await editor.click(cell.id);
  await editor.key(`${mod}+Delete`);
  await editor.settle();
  const after = await editor.cells();
  expect(before.length - after.length >= 1 + Math.min(cell.edges, 1), "the attached edges are still there");
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  expect(diffs.every((d) => d.kind === "element missing"), `only missing elements expected: ${JSON.stringify(diffs)}`);
  await reopen(saved, []);
  return { saved, cells: [cell.id], note: `${before.length - after.length} cells deleted` };
});

check("group", "flowchart-order-fulfilment.drawio", async (editor, name, file) => {
  const [a, b] = await candidates(editor, { count: 2 });
  await editor.click(a.id);
  await editor.click(b.id, ["Shift"]);
  expect((await editor.state()).selection.length === 2, "two shapes should be selected");
  await editor.key(`${mod}+g`);
  await editor.settle();
  await editor.screenshot(`${name}.png`);
  const [group] = (await editor.state()).selection;
  const cells = await editor.cells();
  const inside = cells.filter((c) => c.parent === group).map((c) => c.id).sort();
  expect(JSON.stringify(inside) === JSON.stringify([a.id, b.id].sort()), `the group holds ${inside}`);
  // Grouping does not move anything on the page.
  for (const c of [a, b]) {
    const f = await editor.frame(c.id);
    expect(close(f[0], c.frame[0]) && close(f[1], c.frame[1]), `${c.id} moved when grouped`);
  }
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  expect(diffs.some((d) => d.kind === "element added" && (d.where + d.detail).includes(group)), "the group is not in the saved file");
  // The two cells now come after the group in the file, so the order differs too.
  onlyCells(
    diffs.filter((d) => d.kind !== "order changed"),
    [a.id, b.id, group],
    (d) => d.kind !== "element missing",
    name,
  );
  const frames = await reopen(saved, [a.id, b.id, group]);
  expect(close(frames[a.id][0], a.frame[0]) && close(frames[b.id][1], b.frame[1]), "the grouped shapes moved in the reopened file");
  // Ungroup puts the shapes back under the layer where they were.
  await editor.key(`${mod}+Shift+u`);
  await editor.settle();
  const flat = await editor.cells();
  expect(!flat.some((c) => c.id === group), "the group is still there after ungroup");
  const ungrouped = await editor.save(`${name}-ungrouped.drawio`);
  for (const d of differences(original(file), ungrouped)) {
    expect(d.kind === "order changed", `after ungroup only the order may differ: ${JSON.stringify(d)}`);
  }
  return { saved, cells: [a.id, b.id, group], note: `grouped into ${group}; ungrouped again` };
});

check("duplicate-and-order", "network-office-lan.drawio", async (editor, name, file) => {
  const [cell] = await candidates(editor);
  const before = await editor.cells();
  await editor.click(cell.id);
  await editor.key(`${mod}+d`);
  await editor.settle();
  const [copy] = (await editor.state()).selection;
  expect(copy && copy !== cell.id, "the copy is not selected");
  const f = await editor.frame(copy);
  expect(close(f[0], cell.frame[0] + 10) && close(f[1], cell.frame[1] + 10), "the copy is not one grid step away");
  expect((await editor.cells()).length === before.length + 1, "one cell should have been added");
  await editor.key(`${mod}+Shift+b`);
  await editor.settle();
  const saved = await editor.save(`${name}.drawio`);
  const diffs = differences(original(file), saved);
  expect(diffs.length >= 1 && diffs.every((d) => d.kind === "element added" || d.kind === "order changed"), `unexpected: ${JSON.stringify(diffs)}`);
  await reopen(saved, [copy]);
  return { saved, cells: [cell.id, copy], note: `copy ${copy} sent to the back` };
});

check("move-in-swimlane", "swimlane-purchase-approval.drawio", async (editor, name, file) => {
  // A child of a lane: its geometry is relative to the lane and must stay so.
  const cells = await editor.cells();
  const byId = new Map(cells.map((c) => [c.id, c]));
  const child = cells.find(
    (c) => c.kind === "shape" && c.children === 0 && byId.get(c.parent)?.kind === "shape" && c.frame[2] >= 40 && c.frame[4] === 0,
  );
  expect(child, "no shape inside a container");
  const from = await editor.point(child.id, 0.5, 0.5);
  await editor.drag(from, [from[0] + 40, from[1] + 20], ["Alt"]);
  const now = await editor.frame(child.id);
  expect(now[0] > child.frame[0] && now[1] > child.frame[1], "the child did not move");
  const saved = await editor.save(`${name}.drawio`);
  const selected = (await editor.state()).selection;
  onlyCells(differences(original(file), saved), selected, geometryOnly, name);
  await reopen(saved, [child.id]);
  return { saved, cells: selected, note: "dragged a shape that sits in a container" };
});

// ---- frame rate of a drag ----------------------------------------------------------

/// Hovers `cell` and drags from its hover arrow nearest `other` to the centre of
/// `other`, taking screenshots with the arrows shown and with the new edge
/// selected. Returns the new edge's ID.
async function drawEdge(editor, name, cell, other) {
  const from = await editor.point(cell.id, 0.5, 0.5);
  await editor.page.mouse.move(from[0], from[1]);
  await editor.frames(3);
  const s = await editor.state();
  expect(s.arrows.length > 0, "no hover arrows on the shape");
  const to = await editor.point(other.id, 0.5, 0.5);
  let best = null;
  for (const [x, y, w, h] of s.arrows) {
    const c = await editor.at(x + w / 2, y + h / 2);
    const d = (c[0] - to[0]) ** 2 + (c[1] - to[1]) ** 2;
    if (!best || d < best.d) best = { c, d };
  }
  await editor.page.mouse.move(best.c[0], best.c[1]);
  await editor.frames(3);
  await editor.screenshot(`${name}-arrows.png`);
  const before = (await editor.cells()).length;
  const during = await editor.drag(best.c, to);
  expect(during.dragging, "no edge drag was in progress while the pointer moved");
  const state = await editor.state();
  expect((await editor.cells()).length === before + 1, "no cell was added");
  expect(state.selection.length === 1, "the new edge is not selected");
  expect(state.bends.length >= 2, "the new edge shows no handles");
  await editor.page.mouse.move(5, 5);
  await editor.frames(3);
  await editor.screenshot(`${name}.png`);
  return state.selection[0];
}

/// The `<mxCell>` of `id` in a saved file.
async function cellText(file, id) {
  const text = await readFile(file, "utf8");
  const m = text.match(new RegExp(`<mxCell id="${id}"[\\s\\S]*?</mxCell>`));
  expect(m, `${id} is not in ${file}`);
  return m[0];
}

check("connect", "architecture-web-service.drawio", async (editor, name, file) => {
  const [a, b] = await candidates(editor, { count: 2 });
  const id = await drawEdge(editor, name, a, b);
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [id], () => true, name);
  const cell = await cellText(saved, id);
  expect(cell.includes(`source="${a.id}"`) && cell.includes(`target="${b.id}"`), `the edge does not join ${a.id} and ${b.id}: ${cell}`);
  expect(cell.includes("edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;"), `not draw.io's default edge style: ${cell}`);
  await reopen(saved, [a.id, b.id]);
  return { saved, cells: [id], note: `drew ${id} from ${a.id} to ${b.id}` };
});

check("edge-segment", "architecture-web-service.drawio", async (editor, name, file) => {
  const [a, b] = await candidates(editor, { count: 2 });
  const id = await drawEdge(editor, `${name}-drawn`, a, b);
  const { bends } = await editor.state();
  // The middle segment handle of the new orthogonal edge.
  const [mx, my] = bends[Math.floor(bends.length / 2)];
  const from = await editor.at(mx, my);
  const during = await editor.drag(from, [from[0] + 37, from[1] - 8]);
  expect(during.dragging, "no segment drag was in progress");
  await editor.page.mouse.move(5, 5);
  await editor.frames(3);
  await editor.screenshot(`${name}.png`);
  const saved = await editor.save(`${name}.drawio`);
  onlyCells(differences(original(file), saved), [id], () => true, name);
  const cell = await cellText(saved, id);
  expect(cell.includes('<Array as="points">'), `the moved segment left no waypoints: ${cell}`);
  // Undo takes the waypoints away again, then the edge.
  await editor.key(`${mod}+z`);
  const undone = await editor.page.evaluate(() => window.diagrove.export());
  const m = undone.match(new RegExp(`<mxCell id="${id}"[\\s\\S]*?</mxCell>`));
  expect(m && !m[0].includes("points"), "undo did not remove the waypoints");
  await editor.key(`${mod}+z`);
  expect(!(await editor.page.evaluate(() => window.diagrove.export())).includes(`id="${id}"`), "undo did not remove the edge");
  await reopen(saved, [a.id, b.id]);
  return { saved, cells: [id], note: `moved a segment of ${id}` };
});

async function bench() {
  const results = [];
  for (const cells of [100, 1000, 5000]) {
    const editor = await open(null, { width: 1800, height: 1300 });
    await editor.command(`synth ${cells}`);
    await editor.page.waitForFunction(() => JSON.parse(window.diagrove.state()).document !== null);
    await editor.command("panels off");
    for (const zoom of ["fit", "zoom 1"]) {
      await editor.command(zoom);
      await editor.settle();
      await editor.command("bench drag");
      await editor.page.waitForFunction(() => !JSON.parse(window.diagrove.state()).bench_running, null, { timeout: 120000 });
      const result = JSON.parse(await editor.page.evaluate(() => window.diagrove.benchResult()));
      const state = await editor.state();
      await editor.settle();
      results.push({ renderer, cells, view: zoom, zoom: state.zoom, ...result });
      console.log(JSON.stringify(results.at(-1)));
      await editor.command("undo");
    }
    await editor.close();
  }
  await writeFile(path.join(out, "bench-drag.json"), JSON.stringify(results, null, 1));
}

// ---- run -------------------------------------------------------------------------

await mkdir(out, { recursive: true });
let failed = 0;
if (args.includes("--bench")) {
  await bench();
} else {
  const only = option("only", null);
  const report = [];
  for (const { name, file, run } of checks) {
    if (only && name !== only) continue;
    const started = Date.now();
    let editor;
    try {
      editor = await open(file);
      const result = await run(editor, name, file);
      const png = await drawioOpens(result.saved);
      await editor.close();
      report.push({ name, file, ok: true, drawio_png_bytes: png, ...result, saved: path.relative(root, result.saved) });
      console.log(`ok   ${renderer} ${name} (${file}): ${result.note}${png ? `; draw.io rendered it (${png} B)` : ""} [${Date.now() - started} ms]`);
    } catch (error) {
      failed += 1;
      report.push({ name, file, ok: false, error: String(error.message ?? error) });
      console.log(`FAIL ${renderer} ${name} (${file}): ${error.message ?? error}`);
      if (editor) {
        await editor.screenshot(`${name}-failed.png`).catch(() => {});
        await editor.page.context().close().catch(() => {});
      }
    }
  }
  await writeFile(path.join(out, "report.json"), JSON.stringify(report, null, 1));
  console.log(`${report.length - failed} of ${report.length} checks passed on ${renderer}`);
}
await browser.close();
server.close();
process.exit(failed ? 1 : 0);
