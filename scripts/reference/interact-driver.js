// Performs pointer and key scripts in real draw.io and reads the document back
// (docs/specs/12-evals.md, "Pointer interactions against draw.io").
//
// Runs inside the export container of the reference environment, with its
// headless Chrome, against the pinned draw.io web application, like
// edit-driver.js. For each case it loads the source file, shows the page the
// manifest names, takes the file as draw.io writes it unedited (the
// baseline), sets the view scale the script gives, and sends the script's
// events to draw.io's canvas as real browser input (puppeteer's mouse and
// keyboard, which go through Chrome's input pipeline, never synthetic DOM
// events and never model calls). Then it takes the file again.
//
// Usage: node interact-driver.js <cases-dir> <out-dir> [--resave] [--only NAME] [--shard K/N]
//   For every case of <cases-dir>/manifest.tsv, reads NAME.drawio and
//   NAME.script.json and writes NAME.baseline.xml and NAME.edited.xml to
//   <out-dir>, or NAME.error.txt. With --resave it instead loads every
//   NAME.expected.drawio and writes NAME.resaved.xml, the file as draw.io
//   writes it with no edit. <out-dir>/drawio-version.txt names the draw.io
//   version that ran. --only runs one case; --shard K/N runs every Nth case
//   from the Kth (from 0), so that N drivers can share the work.
//
// Timing. The script has no clock. After an event the driver waits until
// draw.io has acted on it: a move with no button held is followed by a rest
// of REST_HOVER ms, longer than any of draw.io's hover delays (its hover
// icons appear after 140 to 500 ms of rest), so that whatever draw.io shows
// on hover is showing before the next event; every other event is followed
// by REST_OTHER ms and two animation frames. A `down` with `count` 2 is the
// second press of a double click (the browser's click count).

const fs = require('fs');
const path = require('path');

const VIEWPORT = {width: 1600, height: 1000};
const REST_HOVER = 650;
const REST_OTHER = 40;
// Where the page origin is put in the canvas, in screen pixels from its
// top-left corner, before the first event.
const ORIGIN = 40;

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

// Everything below this line up to `END PAGE` runs in the page.
function pageScript() {
  const ui = window.__diagroveUi;

  function fileXml() {
    // forceXml, ignoreSelection, all pages, uncompressed.
    return ui.getFileData(true, null, null, null, true, false, null, null, null, true);
  }

  function pageOf(key) {
    const found = ui.pages.filter((p) => p.getId() === key);
    if (found.length !== 1) throw new Error('no single page with id ' + JSON.stringify(key));
    return found[0];
  }

  // Loads a file, visits every page so that each is written from its model,
  // and shows `pageId` (or the first page).
  window.__diagroveLoad = function (xml, pageId) {
    try {
      const graph0 = ui.editor.graph;
      if (graph0.isEditing()) graph0.stopEditing(true);
      ui.fileLoaded(new LocalFile(ui, xml, 'case.drawio', true));
      if (ui.pages == null || ui.pages.length === 0) throw new Error('draw.io opened no page');
      const first = ui.currentPage;
      for (const page of ui.pages.slice()) {
        if (page !== ui.currentPage) ui.selectPage(page, true);
      }
      const shown = pageId != null ? pageOf(pageId) : first;
      if (ui.currentPage !== shown) ui.selectPage(shown, true);
      ui.editor.graph.clearSelection();
      return {baseline: fileXml(), error: null};
    } catch (e) {
      return {baseline: null, error: String(e && e.message ? e.message : e)};
    }
  };

  // Sets the scale and puts the page origin ORIGIN pixels from the canvas
  // corner. Returns what the driver must check against the script.
  window.__diagroveView = function (scale, origin) {
    const graph = ui.editor.graph;
    graph.zoomTo(scale);
    const view = graph.view;
    view.validate();
    const c = graph.container;
    c.scrollLeft = Math.round(view.translate.x * view.scale - origin);
    c.scrollTop = Math.round(view.translate.y * view.scale - origin);
    return {
      scale: view.scale,
      grid: graph.isGridEnabled(),
      gridSize: graph.getGridSize(),
      guides: !!graph.graphHandler.guidesEnabled,
    };
  };

  // The client point of page point (x, y), and whether it is on the canvas.
  window.__diagroveToClient = function (x, y) {
    const graph = ui.editor.graph;
    const view = graph.view;
    const c = graph.container;
    const box = c.getBoundingClientRect();
    const cx = box.left + c.clientLeft - c.scrollLeft + (x + view.translate.x) * view.scale;
    const cy = box.top + c.clientTop - c.scrollTop + (y + view.translate.y) * view.scale;
    const inside =
      cx > box.left + c.clientLeft + 4 &&
      cy > box.top + c.clientTop + 4 &&
      cx < box.left + c.clientLeft + c.clientWidth - 4 &&
      cy < box.top + c.clientTop + c.clientHeight - 4;
    // The way back, as draw.io converts an event, to prove the mapping.
    const p = mxUtils.convertPoint(c, cx, cy);
    const back = {x: p.x / view.scale - view.translate.x, y: p.y / view.scale - view.translate.y};
    return {x: cx, y: cy, inside, back};
  };

  window.__diagroveSelect = function (ids) {
    const graph = ui.editor.graph;
    const cells = ids.map((id) => {
      const c = graph.model.getCell(id);
      if (c == null) throw new Error('select: no cell ' + JSON.stringify(id));
      return c;
    });
    graph.setSelectionCells(cells);
    return true;
  };

  window.__diagroveFinish = function () {
    const graph = ui.editor.graph;
    if (graph.isEditing()) {
      return {edited: null, error: 'the script ends with a label editor open'};
    }
    return {edited: fileXml(), error: null};
  };
}
// END PAGE

function readManifest(dir) {
  const rows = [];
  const text = fs.readFileSync(path.join(dir, 'manifest.tsv'), 'utf8');
  const lines = text.split('\n');
  const head = lines[0].split('\t');
  for (const line of lines.slice(1)) {
    if (line.trim() === '') continue;
    const cols = line.split('\t');
    const row = {};
    head.forEach((h, i) => (row[h] = cols[i]));
    rows.push(row);
  }
  return rows;
}

function readCases(dir, resave, only) {
  const cases = [];
  for (const row of readManifest(dir)) {
    const name = row.case;
    if (only != null && name !== only) continue;
    const page = row.page && row.page !== '-' ? row.page : null;
    if (resave) {
      const file = path.join(dir, name + '.expected.drawio');
      if (!fs.existsSync(file)) continue;
      cases.push({name, page, xml: fs.readFileSync(file, 'utf8'), script: null});
    } else {
      let script;
      try {
        script = JSON.parse(fs.readFileSync(path.join(dir, name + '.script.json'), 'utf8'));
      } catch (e) {
        script = {error: 'the script is not JSON: ' + e.message};
      }
      cases.push({name, page, xml: fs.readFileSync(path.join(dir, name + '.drawio'), 'utf8'), script});
    }
  }
  return cases;
}

const MOD_KEYS = {shift: 'Shift', alt: 'Alt', ctrl: 'Control', meta: 'Meta'};

async function perform(page, c) {
  const s = c.script;
  if (s.error) throw new Error(s.error);
  const vp = s.viewport || {scale: 1, dx: 0, dy: 0};
  const view = await page.evaluate((scale, origin) => window.__diagroveView(scale, origin), vp.scale, ORIGIN);
  if (Math.abs(view.scale - vp.scale) > 1e-9) throw new Error('draw.io shows scale ' + view.scale);
  if (view.grid !== !!s.grid) {
    throw new Error('the script says grid ' + s.grid + ' but the file says ' + view.grid);
  }
  if (view.gridSize !== 10) throw new Error('the file has grid size ' + view.gridSize + ', not 10');

  const held = new Set();
  let buttons = 0;
  const setMods = async (mods) => {
    const want = new Set((mods || []).map((m) => {
      if (!MOD_KEYS[m]) throw new Error('unknown modifier ' + JSON.stringify(m));
      return MOD_KEYS[m];
    }));
    for (const k of [...held]) {
      if (!want.has(k)) {
        await page.keyboard.up(k);
        held.delete(k);
      }
    }
    for (const k of want) {
      if (!held.has(k)) {
        await page.keyboard.down(k);
        held.add(k);
      }
    }
  };
  const rest = async (ms) => {
    await page.evaluate(
      (ms) =>
        new Promise((resolve) =>
          setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(resolve)), ms)
        ),
      ms
    );
  };
  const at = async (e) => {
    const p = await page.evaluate((x, y) => window.__diagroveToClient(x, y), e.x, e.y);
    if (!p.inside) throw new Error('point (' + e.x + ', ' + e.y + ') is not on the canvas');
    if (Math.abs(p.back.x - e.x) > 1e-6 || Math.abs(p.back.y - e.y) > 1e-6) {
      throw new Error('point (' + e.x + ', ' + e.y + ') maps back to (' + p.back.x + ', ' + p.back.y + ')');
    }
    return p;
  };

  for (const [i, e] of s.events.entries()) {
    try {
      switch (e.type) {
        case 'down': {
          const p = await at(e);
          await setMods(e.mods);
          await page.mouse.move(p.x, p.y);
          await page.mouse.down({button: e.button || 'left', clickCount: e.count || 1});
          buttons += 1;
          await rest(REST_OTHER);
          break;
        }
        case 'move': {
          const p = await at(e);
          await setMods(e.mods);
          await page.mouse.move(p.x, p.y);
          await rest(buttons > 0 ? REST_OTHER : REST_HOVER);
          break;
        }
        case 'up': {
          const p = await at(e);
          await setMods(e.mods);
          await page.mouse.move(p.x, p.y);
          await page.mouse.up({button: e.button || 'left', clickCount: e.count || 1});
          buttons = Math.max(0, buttons - 1);
          await rest(REST_OTHER);
          break;
        }
        case 'key': {
          await setMods(e.mods);
          await page.keyboard.press(e.key);
          await rest(REST_OTHER);
          break;
        }
        case 'select':
          await page.evaluate((ids) => window.__diagroveSelect(ids), e.ids);
          await rest(REST_OTHER);
          break;
        default:
          throw new Error('unknown event type ' + JSON.stringify(e.type));
      }
    } catch (err) {
      throw new Error('event ' + (i + 1) + ': ' + (err && err.message ? err.message : err));
    }
  }
  await setMods([]);
  if (buttons > 0) throw new Error('the script ends with a button held');
  await rest(REST_HOVER);
}

async function main() {
  const args = process.argv.slice(2);
  const options = {resave: false, only: null, shard: [0, 1]};
  const positional = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--resave') options.resave = true;
    else if (args[i] === '--only') options.only = args[++i];
    else if (args[i] === '--shard') options.shard = args[++i].split('/').map(Number);
    else positional.push(args[i]);
  }
  const [casesDir, outDir] = positional;
  const [shard, shards] = options.shard;
  if (!casesDir || !outDir || !(shard >= 0 && shard < shards)) {
    console.error('usage: node interact-driver.js <cases-dir> <out-dir> [--resave] [--only NAME] [--shard K/N]');
    process.exit(2);
  }
  const base = process.env.DRAWIO_BASE_URL;
  if (!base) throw new Error('DRAWIO_BASE_URL is not set');
  const resave = options.resave;
  const cases = readCases(casesDir, resave, options.only).filter((c, i) => i % shards === shard);
  fs.mkdirSync(outDir, {recursive: true});
  const puppeteer = findPuppeteer();
  const browser = await puppeteer.launch({
    headless: 'chrome-headless-shell',
    args: ['--disable-gpu', '--no-sandbox', '--disable-setuid-sandbox', '--disable-dev-shm-usage'],
    userDataDir: '/tmp/diagrove-interact-driver-' + process.pid,
  });
  let failed = 0;
  let version = null;
  try {
    let page = null;
    const open = async () => {
      if (page != null) await page.close();
      page = await browser.newPage();
      await page.setViewport({...VIEWPORT, deviceScaleFactor: 1});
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
    for (const c of cases) {
      const out = (suffix) => path.join(outDir, c.name + suffix);
      let error = null;
      try {
        // A fresh page per case: no state of one gesture reaches the next.
        await open();
        const loaded = await page.evaluate((xml, pid) => window.__diagroveLoad(xml, pid), c.xml, c.page);
        if (loaded.error) throw new Error(loaded.error);
        if (resave) {
          fs.writeFileSync(out('.resaved.xml'), loaded.baseline);
        } else {
          await perform(page, c);
          const done = await page.evaluate(() => window.__diagroveFinish());
          if (done.error) throw new Error(done.error);
          fs.writeFileSync(out('.baseline.xml'), loaded.baseline);
          fs.writeFileSync(out('.edited.xml'), done.edited);
        }
      } catch (e) {
        error = String(e && e.message ? e.message : e);
      }
      if (error != null) {
        failed += 1;
        fs.writeFileSync(out('.error.txt'), error + '\n');
        process.stderr.write('FAIL ' + c.name + ': ' + error + '\n');
      }
    }
  } finally {
    await browser.close();
    fs.rmSync('/tmp/diagrove-interact-driver-' + process.pid, {recursive: true, force: true});
  }
  if (version != null) fs.writeFileSync(path.join(outDir, 'drawio-version.txt'), String(version) + '\n');
  process.stderr.write(cases.length - failed + ' of ' + cases.length + ' done by draw.io ' + version + '\n');
  process.exit(failed > 0 ? 1 : 0);
}

main().catch((e) => {
  console.error('interact-driver failed:', e);
  process.exit(1);
});
