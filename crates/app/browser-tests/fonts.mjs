// The font families an Excalidraw scene names, in the built editor (dist-editor/),
// in headless Chromium: a scene with one line of text per family opens without a
// note about a missing font, and the canvas shows each line in its own font.
// docs/specs/05-rendering-and-text.md, "Fonts"; docs/specs/07-excalidraw.md, "Text".
//
//   scripts/build-app.sh
//   cargo build -p diagrove-app --example sync_standin
//   PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core \
//     node crates/app/browser-tests/fonts.mjs [--renderer webgpu|webgl2] [--out DIR]
//
// The scene is written here; nothing is taken from Excalidraw or from anyone's
// drawings. Each line is ten capital H, which no font here kerns, so the ink of a
// line is nine advances and one glyph wide. The advances are the fonts' own, read
// from the files under assets/fonts with fontTools (the same numbers the unit
// tests of crates/text use).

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
const out = path.resolve(option("out", path.join(root, "target/browser-tests/fonts", renderer)));
await mkdir(out, { recursive: true });
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PLAYWRIGHT_CORE ?? "playwright-core");

// ---- inputs ------------------------------------------------------------------

const SIZE = 40;
const TEXT = "HHHHHHHHHH";
/// Excalidraw's number for a family, the name the import writes, and the advance
/// of H in ems. Helvetica and Liberation Sans are both Liberation Sans.
const FAMILIES = [
  [5, "Excalifont", 573 / 1000],
  [1, "Virgil", 551 / 1000],
  [3, "Cascadia", 1200 / 2048],
  [6, "Nunito", 761 / 1000],
  [7, "Lilita One", 644 / 1000],
  [8, "Comic Shanns", 550 / 1000],
  [10, "Assistant", 648 / 1000],
  [2, "Helvetica", 1479 / 2048],
  [9, "Liberation Sans", 1479 / 2048],
];
/// The advance of H in Liberation Serif, which an unknown family falls back to.
const FALLBACK = 1479 / 2048;
const ROW = 90;
const elements = FAMILIES.map(([number], i) => ({
  id: `line-${number}`,
  type: "text",
  x: 40,
  y: 40 + i * ROW,
  width: 400,
  height: 50,
  strokeColor: "#000000",
  text: TEXT,
  originalText: TEXT,
  fontSize: SIZE,
  fontFamily: number,
  textAlign: "left",
  verticalAlign: "top",
  autoResize: true,
}));
const SCENE = Buffer.from(JSON.stringify({ type: "excalidraw", version: 2, source: "diagrove-browser-test", elements, appState: {}, files: {} }), "utf8");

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
const query = renderer === "webgl2" ? "?renderer=webgl2" : "";

const context = await browser.newContext({ viewport: { width: 1400, height: 1000 } });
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
  open: async (name, bytes, shown) => {
    await tab.evaluate(([n, b]) => window.diagrove.open(n, Uint8Array.from(atob(b), (c) => c.charCodeAt(0))), [name, Buffer.from(bytes).toString("base64")]);
    await ed.frames(4);
    await ed.until((s) => s.document === shown, shown);
    await ed.settle();
  },
  document: () => tab.evaluate(() => window.diagrove.export() ?? null),
  cells: async () => JSON.parse(await tab.evaluate(() => window.diagrove.cells())),
};

/// The dark pixels of a part of the page (CSS pixels): their bounding box, and
/// the pixels themselves as a string, for telling two drawings apart.
async function ink(clip) {
  const shot = await tab.screenshot({ clip });
  return tab.evaluate(async (b64) => {
    const blob = await (await fetch(`data:image/png;base64,${b64}`)).blob();
    const image = await createImageBitmap(blob);
    const canvas = new OffscreenCanvas(image.width, image.height);
    const g = canvas.getContext("2d");
    g.drawImage(image, 0, 0);
    const { data, width, height } = g.getImageData(0, 0, image.width, image.height);
    let left = width, right = -1, top = height, bottom = -1;
    const dark = (x, y) => { const i = (y * width + x) * 4; return data[i] + data[i + 1] + data[i + 2] < 384; };
    for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) if (dark(x, y)) {
      if (x < left) left = x;
      if (x > right) right = x;
      if (y < top) top = y;
      if (y > bottom) bottom = y;
    }
    if (right < 0) return null;
    let bits = "";
    for (let y = top; y <= bottom; y++) {
      for (let x = left; x <= right; x++) bits += dark(x, y) ? "1" : "0";
      bits += "\n";
    }
    return { width: right - left + 1, height: bottom - top + 1, bits };
  }, shot.toString("base64"));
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

/// Per family name: the ink of its line, in diagram units.
const drawn = new Map();

await check("a scene with text in every family opens with no note about a font", async () => {
  await ed.open("fonts.excalidraw", SCENE, "fonts.drawio");
  const s = await ed.state();
  assert(s.error === null, `error: ${s.error}`);
  assert(s.warnings.length === 0, JSON.stringify(s.warnings));
  const text = await ed.document();
  for (const [, name] of FAMILIES) assert(text.includes(`fontFamily=${name};`), `${name} is not in the document`);
  assert((await ed.cells()).length === FAMILIES.length, "not one cell per line");
  await ed.settle();
  await tab.screenshot({ path: path.join(out, "01-families.png") });
});

await check("each line is as wide as its own font makes it", async () => {
  const s = await ed.state();
  const cells = await ed.cells();
  const text = await ed.document();
  for (const [number, name, advance] of FAMILIES) {
    const id = text.match(new RegExp(`<(?:object|UserObject)\\b[^>]*excalidrawId="line-${number}"[^>]*\\sid="([^"]*)"`))?.[1]
      ?? text.match(new RegExp(`<(?:object|UserObject)\\b[^>]*\\sid="([^"]*)"[^>]*excalidrawId="line-${number}"`))?.[1];
    const cell = cells.find((c) => c.id === id);
    assert(cell, `no cell for ${name}`);
    const [x, y, , h] = cell.frame;
    // The line with room around it: other lines are a row away.
    const clip = {
      x: s.canvas_px[0] / s.ppp + (x - 20 - s.origin[0]) * s.zoom,
      y: s.canvas_px[1] / s.ppp + (y - 15 - s.origin[1]) * s.zoom,
      width: (SIZE * 10 + 60) * s.zoom,
      height: (h + 30) * s.zoom,
    };
    const found = await ink(clip);
    assert(found, `${name}: nothing drawn`);
    const device = await tab.evaluate(() => window.devicePixelRatio);
    const width = found.width / device / s.zoom;
    drawn.set(name, { width, bits: found.bits });
    // Nine advances and the ink of one H, which is between a third of an
    // advance and a whole one.
    const low = (9 + 0.33) * advance * SIZE;
    const high = 10 * advance * SIZE + 1;
    assert(width >= low && width <= high, `${name}: ink ${width.toFixed(1)} wide, expected ${low.toFixed(1)} to ${high.toFixed(1)}`);
  }
});

await check("no family is drawn with the fallback or with another family's font", async () => {
  const own = FAMILIES.slice(0, 7).map(([, name]) => name);
  const sans = drawn.get("Helvetica");
  assert(sans && sans.bits === drawn.get("Liberation Sans")?.bits, "Helvetica and Liberation Sans are not drawn alike");
  for (const name of own) {
    const line = drawn.get(name);
    assert(line, `${name} was not measured`);
    assert(line.bits !== sans.bits, `${name} is drawn as Liberation Sans`);
    // Liberation Serif's H advances as Liberation Sans's does; a line that wide
    // would be the fallback.
    assert(Math.abs(line.width - sans.width) > 0.02 * FALLBACK * SIZE * 10, `${name} is as wide as the fallback`);
    for (const other of own) if (other !== name) assert(drawn.get(other).bits !== line.bits, `${name} and ${other} are drawn alike`);
  }
});

await browser.close();
server.kill();
let failed = 0;
for (const [name, result] of results) {
  if (result !== "pass") failed++;
  console.log(`${result === "pass" ? "pass" : "FAIL"}  ${name}${result === "pass" ? "" : `: ${result.slice(5)}`}`);
}
for (const [name, line] of drawn) console.log(`  ${name}: ink ${line.width.toFixed(1)} wide`);
console.log(`${results.length - failed} of ${results.length} passed (${renderer}); files in ${out}`);
process.exit(failed ? 1 : 0);
