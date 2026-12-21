// Opens and writes editable PNG and SVG images in real draw.io, for the export
// check (scripts/export-check/check.sh, docs/specs/05-rendering-and-text.md,
// "Image export").
//
// Runs inside the export container of the reference environment, with its
// headless Chrome, against the pinned draw.io web application, as
// scripts/reference/edit-driver.js does.
//
// Usage: node driver.js <mode> <in-dir> <out-dir>
//
//   open    For every row of <in-dir>/cases.tsv (name, image, source, page,
//           ids): takes the diagram out of the image with draw.io's own
//           functions (Editor.extractGraphModelFromPng for PNG,
//           Editor.extractGraphModel for SVG), opens it as a file and writes
//           NAME.opened.xml, the file as draw.io writes it. Then opens the
//           source and writes NAME.expected.xml: the whole file; with a page
//           (from 1) that page alone (getFileData, current page); with IDs
//           the copy draw.io's Selection Only export writes for them. Both
//           are opened and written the same way.
//   export  For every NAME.drawio in <in-dir>: opens it and exports an
//           editable PNG (EditorUi.exportImage, the dialog's defaults with
//           "Include a copy of my diagram") and an editable SVG
//           (EditorUi.exportSvg), writing NAME.drawio.png, NAME.drawio.svg,
//           NAME.size.txt (the PNG size) and NAME.baseline.xml (the source as
//           draw.io writes it).
//   resave  For every NAME.drawio in <in-dir>: opens it and writes
//           NAME.resaved.xml.
//
// <out-dir>/drawio-version.txt names the draw.io version that ran.

const fs = require('fs');
const path = require('path');

function findPuppeteer() {
  for (const dir of [process.cwd(), '/home/pptruser/draw-image-export2']) {
    try {
      return require(path.join(dir, 'node_modules', 'puppeteer'));
    } catch (e) {
      // try the next place
    }
  }
  throw new Error('puppeteer not found; run this inside the export container');
}

// Everything in this function runs in the page.
function pageScript() {
  const ui = window.__diagroveUi;

  function fileXml() {
    // forceXml, ignoreSelection, all pages, uncompressed.
    return ui.getFileData(true, null, null, null, true, false, null, null, null, true);
  }

  function load(xml) {
    ui.fileLoaded(new LocalFile(ui, xml, 'case.drawio', true));
    if (ui.pages == null || ui.pages.length === 0) {
      throw new Error('draw.io opened no page');
    }
    const first = ui.currentPage;
    for (const page of ui.pages.slice()) {
      if (page !== ui.currentPage) ui.selectPage(page, true);
    }
    if (ui.currentPage !== first) ui.selectPage(first, true);
  }

  // The diagram an image holds, as draw.io reads it when it opens the image.
  function extract(kind, data) {
    if (kind === 'png') {
      const xml = Editor.extractGraphModelFromPng('data:image/png;base64,' + data);
      if (xml == null || xml.length === 0) throw new Error('draw.io found no diagram in the PNG');
      return xml;
    }
    const root = mxUtils.parseXml(data).documentElement;
    const node = ui.editor.extractGraphModel(root, true);
    if (node == null) throw new Error('draw.io found no diagram in the SVG');
    return mxUtils.getXml(node);
  }

  window.__diagroveOpen = function (kind, data, source, page, ids) {
    const out = {};
    try {
      load(extract(kind, data));
      out.opened = fileXml();
      load(source);
      let expected = null;
      if (page > 0) {
        ui.selectPage(ui.pages[page - 1], true);
      }
      if (ids.length > 0) {
        const graph = ui.editor.graph;
        const cells = ids.map((id) => {
          const cell = graph.model.getCell(id);
          if (cell == null) throw new Error('no cell ' + id);
          return cell;
        });
        graph.setSelectionCells(cells);
        // As the export dialogs ask for the copy: getFileData with
        // ignoreSelection false (Selection Only).
        expected = ui.getFileData(true, null, null, null, false, false, null, null, null, true);
      } else if (page > 0) {
        expected = ui.getFileData(true, null, null, null, true, true, null, null, null, true);
      }
      if (expected != null) load(expected);
      out.expected = fileXml();
    } catch (e) {
      out.error = String(e && e.message ? e.message : e);
    }
    return out;
  };

  window.__diagroveResave = function (xml) {
    try {
      load(xml);
      return {xml: fileXml()};
    } catch (e) {
      return {error: String(e && e.message ? e.message : e)};
    }
  };

  // Exports the open file as draw.io's dialogs do with their defaults and
  // "Include a copy of my diagram", capturing what would be downloaded.
  window.__diagroveExport = function (xml) {
    return new Promise((resolve) => {
      const out = {};
      const fail = (e) => {
        out.error = String(e && e.message ? e.message : e);
        resolve(out);
      };
      try {
        load(xml);
        out.baseline = fileXml();
        const saveData = ui.saveData;
        ui.handleError = (e) => fail(e);
        ui.saveData = function (filename, ext, data, mime, base64Encoded) {
          ui.saveData = saveData;
          out.png = data;
          out.pngName = filename;
          // scale, transparentBackground, ignoreSelection, addShadow,
          // editable, embedImages, border, noCrop, currentPage, linkTarget,
          // theme, exportType, embedFonts, saveFn
          ui.exportSvg(1, false, true, false, true, false, 0, false, false, null, null,
            'diagram', false, function (svg) {
              out.svg = svg;
              resolve(out);
            });
        };
        // scale, transparentBackground, ignoreSelection, addShadow, editable,
        // border, noCrop, currentPage, format, grid, dpi, theme, exportType
        ui.exportImage(1, false, true, false, true, 0, false, false, 'png', false, null,
          null, 'diagram');
      } catch (e) {
        fail(e);
      }
    });
  };
}

async function main() {
  const [mode, inDir, outDir] = process.argv.slice(2);
  if (!['open', 'export', 'resave'].includes(mode) || !inDir || !outDir) {
    console.error('usage: node driver.js open|export|resave <in-dir> <out-dir>');
    process.exit(2);
  }
  const base = process.env.DRAWIO_BASE_URL;
  if (!base) throw new Error('DRAWIO_BASE_URL is not set');
  fs.mkdirSync(outDir, {recursive: true});
  const puppeteer = findPuppeteer();
  const userData = '/tmp/diagrove-export-check-' + process.pid;
  const browser = await puppeteer.launch({
    headless: 'chrome-headless-shell',
    args: ['--disable-gpu', '--no-sandbox', '--disable-setuid-sandbox', '--disable-dev-shm-usage'],
    userDataDir: userData,
  });
  let failed = 0;
  let count = 0;
  let version = null;
  let page = null;
  const open = async () => {
    if (page != null) await page.close();
    page = await browser.newPage();
    await page.setViewport({width: 1280, height: 800});
    page.on('dialog', (d) => d.dismiss().catch(() => {}));
    await page.goto(
      base + '/?stealth=1&local=1&lang=en&splash=0&ui=kennedy&gapi=0&db=0&od=0&tr=0&gh=0&gl=0&pv=0',
      {waitUntil: 'networkidle0', timeout: 120000}
    );
    await page.waitForFunction('window.Draw != null && window.Draw.loadPlugin != null', {
      timeout: 120000,
    });
    version = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          window.Draw.loadPlugin((ui) => {
            window.__diagroveUi = ui;
            resolve(EditorUi.VERSION);
          });
          setTimeout(() => reject(new Error('the editor did not start')), 60000);
        })
    );
    await page.evaluate('(' + pageScript.toString() + ')()');
  };
  const fail = (name, message) => {
    failed += 1;
    fs.writeFileSync(path.join(outDir, name + '.error.txt'), message + '\n');
    process.stderr.write('FAIL ' + name + ': ' + message + '\n');
  };
  try {
    await open();
    if (mode === 'open') {
      const rows = fs
        .readFileSync(path.join(inDir, 'cases.tsv'), 'utf8')
        .split('\n')
        .filter((l) => l.trim().length > 0 && !l.startsWith('#'));
      for (const row of rows) {
        const [name, image, source, pageText, idsText] = row.split('\t');
        count += 1;
        const kind = image.endsWith('.png') ? 'png' : 'svg';
        const bytes = fs.readFileSync(path.join(inDir, image));
        const data = kind === 'png' ? bytes.toString('base64') : bytes.toString('utf8');
        const src = fs.readFileSync(path.join(inDir, source), 'utf8');
        const ids = idsText && idsText !== '-' ? idsText.split(',') : [];
        let result;
        try {
          result = await page.evaluate(
            (k, d, s, p, i) => window.__diagroveOpen(k, d, s, p, i),
            kind, data, src, parseInt(pageText, 10) || 0, ids
          );
        } catch (e) {
          result = {error: 'driver: ' + String(e.message || e)};
          await open();
        }
        if (result.error) {
          fail(name, result.error);
        } else {
          fs.writeFileSync(path.join(outDir, name + '.opened.xml'), result.opened);
          fs.writeFileSync(path.join(outDir, name + '.expected.xml'), result.expected);
        }
      }
    } else {
      for (const file of fs.readdirSync(inDir).sort()) {
        if (!file.endsWith('.drawio')) continue;
        const name = file.slice(0, -'.drawio'.length);
        count += 1;
        const xml = fs.readFileSync(path.join(inDir, file), 'utf8');
        let result;
        try {
          if (mode === 'export') {
            result = await page.evaluate((x) => window.__diagroveExport(x), xml);
          } else {
            result = await page.evaluate((x) => window.__diagroveResave(x), xml);
          }
        } catch (e) {
          result = {error: 'driver: ' + String(e.message || e)};
          await open();
        }
        if (result.error) {
          fail(name, result.error);
        } else if (mode === 'export') {
          const png = Buffer.from(result.png, 'base64');
          fs.writeFileSync(path.join(outDir, name + '.drawio.png'), png);
          fs.writeFileSync(path.join(outDir, name + '.drawio.svg'), result.svg);
          fs.writeFileSync(path.join(outDir, name + '.baseline.xml'), result.baseline);
          fs.writeFileSync(
            path.join(outDir, name + '.size.txt'),
            png.readUInt32BE(16) + 'x' + png.readUInt32BE(20) + '\n'
          );
        } else {
          fs.writeFileSync(path.join(outDir, name + '.resaved.xml'), result.xml);
        }
      }
    }
  } finally {
    await browser.close();
    fs.rmSync(userData, {recursive: true, force: true});
  }
  fs.writeFileSync(path.join(outDir, 'drawio-version.txt'), String(version) + '\n');
  process.stderr.write(count - failed + ' of ' + count + ' done by draw.io ' + version + '\n');
  process.exit(failed > 0 ? 1 : 0);
}

main().catch((e) => {
  console.error('driver failed:', e);
  process.exit(1);
});
