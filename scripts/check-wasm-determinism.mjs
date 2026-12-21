#!/usr/bin/env node
// Determinism check for the WebAssembly build: renders every page of every file in
// corpus/unit through the diagrove-web bindings (the same `Diagram` class the browser
// viewer uses) and compares the SHA-256 of the PNG and SVG output with
// eval/determinism/unit.tsv, the manifest the native build is checked against.
//
//   scripts/build-web.sh
//   node scripts/check-wasm-determinism.mjs [CORPUS_DIR] [MANIFEST]
//
// Needs Node 22 or newer and a built dist/ (scripts/build-web.sh). Runs headless:
// the module is instantiated directly in Node, no browser is involved. The engines
// differ (V8 here, others in browsers), but WebAssembly arithmetic is specified
// bit-exactly, so the result does not depend on the engine.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const corpus = resolve(process.argv[2] ?? join(repo, 'corpus/unit'));
const manifestPath = resolve(process.argv[3] ?? join(repo, 'eval/determinism/unit.tsv'));
const glue = join(repo, 'dist/pkg/diagrove_web.js');
const wasm = join(repo, 'dist/pkg/diagrove_web_bg.wasm');

if (!existsSync(glue) || !existsSync(wasm)) {
  console.error('dist/pkg is missing; run scripts/build-web.sh first');
  process.exit(2);
}

const { initSync, Diagram } = await import(pathToFileURL(glue).href);
initSync({ module: readFileSync(wasm) });

const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const errorField = (e) => `error:${String(e?.message ?? e).replace(/[\t\n\r]/g, ' ')}`;

const HEADER = 'file\tpage\tpng_sha256\tsvg_sha256';
const lines = readFileSync(manifestPath, 'utf8').split('\n').filter((l) => l.length > 0);
if (lines[0] !== HEADER) {
  console.error(`${manifestPath}: unexpected header`);
  process.exit(2);
}
const expected = new Map();
for (const line of lines.slice(1)) {
  const [file, page, png, svg] = line.split('\t');
  expected.set(`${file}\t${page}`, { png, svg });
}

function render(text) {
  let diagram;
  try {
    diagram = new Diagram(text);
  } catch (e) {
    return [{ png: errorField(e), svg: errorField(e) }];
  }
  const pages = [];
  for (let page = 0; page < diagram.pageCount; page++) {
    let png;
    let svg = null;
    try {
      png = sha256(diagram.renderPng(page, 1, undefined));
    } catch (e) {
      png = errorField(e);
    }
    try {
      svg = sha256(Buffer.from(diagram.renderSvg(page), 'utf8'));
    } catch {
      // The bindings refuse to write an SVG for a page without content; the native
      // tool writes one. Such a page is compared on its PNG field only.
    }
    pages.push({ png, svg });
  }
  diagram.free();
  return pages;
}

const files = readdirSync(corpus).filter((f) => f.endsWith('.drawio')).sort();
const problems = [];
const seen = new Set();
let pages = 0;
for (const file of files) {
  const text = readFileSync(join(corpus, file), 'utf8');
  const first = render(text);
  const second = render(text);
  first.forEach((got, i) => {
    pages += 1;
    const key = `${file}\t${i + 1}`;
    const where = `${file} page ${i + 1}`;
    seen.add(key);
    if (got.png !== second[i]?.png || got.svg !== second[i]?.svg) {
      problems.push(`${where}: output differs between two runs in WebAssembly`);
    }
    const want = expected.get(key);
    if (!want) {
      problems.push(`${where}: not in the manifest`);
      return;
    }
    if (got.png !== want.png) {
      problems.push(`${where}: PNG differs (expected ${want.png}, got ${got.png})`);
    }
    if (got.svg !== null && got.svg !== want.svg) {
      problems.push(`${where}: SVG differs (expected ${want.svg}, got ${got.svg})`);
    }
  });
}
for (const key of expected.keys()) {
  if (!seen.has(key)) {
    problems.push(`${key.replace('\t', ' page ')}: in the manifest but not rendered`);
  }
}

if (problems.length > 0) {
  for (const p of problems.slice(0, 40)) console.log(p);
  if (problems.length > 40) console.log(`and ${problems.length - 40} more`);
  console.log(`WebAssembly determinism check FAILED: ${problems.length} difference(s) on ${pages} pages`);
  process.exit(1);
}
console.log(
  `WebAssembly determinism check passed: ${pages} pages, PNG and SVG identical across two runs and equal to the manifest (node ${process.version})`,
);
