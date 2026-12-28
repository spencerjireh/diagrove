// Exports every scene of scenes/ with the published @excalidraw/excalidraw package,
// in a headless Chromium: <name>.excalidraw (its JSON form), <name>.excalidraw.svg and
// <name>.excalidraw.png (both with the scene embedded).
//
//   npm install
//   node export.mjs [--chromium <path to a Chromium or Chrome binary>]
//
// Output goes to corpus/judge/excalidraw/reference.
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, "../../../corpus/judge/excalidraw/reference");
const at = process.argv.indexOf("--chromium");
const executablePath = at > 0 ? process.argv[at + 1] : undefined;

const bundle = await build({
  entryPoints: [join(here, "entry.js")],
  bundle: true,
  write: false,
  format: "iife",
  platform: "browser",
  define: { "process.env.NODE_ENV": '"production"', "process.env.IS_PREACT": '"false"' },
  loader: { ".woff2": "dataurl", ".ttf": "dataurl" },
  logLevel: "error",
});

const browser = await chromium.launch({ executablePath });
const page = await browser.newPage();
page.on("pageerror", (e) => console.error("page error:", e.message));
// A page with an origin; nothing is fetched from it.
await page.route("https://reference.invalid/", (r) =>
  r.fulfill({ contentType: "text/html", body: "<!doctype html><title>reference</title>" }),
);
await page.goto("https://reference.invalid/");
await page.addScriptTag({ content: bundle.outputFiles[0].text });

await mkdir(out, { recursive: true });
for (const file of (await readdir(join(here, "scenes"))).sort()) {
  if (!file.endsWith(".json")) continue;
  const name = file.slice(0, -".json".length);
  const scene = JSON.parse(await readFile(join(here, "scenes", file), "utf8"));
  const made = await page.evaluate((s) => window.exportScene(s), scene);
  await writeFile(join(out, `${name}.excalidraw`), made.json);
  await writeFile(join(out, `${name}.excalidraw.svg`), made.svg);
  await writeFile(join(out, `${name}.excalidraw.png`), Buffer.from(made.png, "base64"));
  console.log(name);
}
await browser.close();
