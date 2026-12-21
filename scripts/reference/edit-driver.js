// Performs edit scripts in real draw.io and reads the document back
// (docs/specs/12-evals.md, "Edited-document round trip").
//
// Runs inside the export container of the reference environment, with its
// headless Chrome, against the pinned draw.io web application. It opens the
// editor once, and for each case loads the source file, takes the file XML
// as draw.io writes it unedited (the baseline), applies the operations
// through the editor's own graph and page functions, and takes the XML again.
//
// Usage: node edit-driver.js <cases-dir> <out-dir> [--resave]
//   For every NAME.ops.json in <cases-dir> whose manifest.tsv row expects a
//   result, reads NAME.drawio and writes NAME.baseline.xml and NAME.edited.xml
//   to <out-dir>, or NAME.error.txt. With --resave it instead loads every
//   NAME.expected.drawio and writes NAME.resaved.xml: the file as draw.io
//   writes it with no edit. <out-dir>/drawio-version.txt names the draw.io
//   version that ran.
//
// Operations are in the JSON form of Diagrove's `Op` (externally tagged, Rust
// field names). The mapping from each operation to draw.io calls is the
// function `applyOp` below and is described in corpus/judge/edits/README.md.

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

// Everything below this line up to `END PAGE` runs in the page.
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
    // Visit every page so that each is written from its model, in the
    // baseline as in the result.
    const first = ui.currentPage;
    for (const page of ui.pages.slice()) {
      if (page !== ui.currentPage) ui.selectPage(page, true);
    }
    if (ui.currentPage !== first) ui.selectPage(first, true);
  }

  function pageOf(key) {
    const found = ui.pages.filter((p) => p.getId() === key);
    if (found.length !== 1) throw new Error('no single page with id ' + JSON.stringify(key));
    return found[0];
  }

  function show(key) {
    const page = pageOf(key);
    if (ui.currentPage !== page) ui.selectPage(page, true);
    return ui.editor.graph;
  }

  function point(p) {
    return new mxPoint(p.x, p.y);
  }

  function applyOp(op) {
    const kind = typeof op === 'string' ? op : Object.keys(op)[0];
    const a = typeof op === 'string' ? {} : op[kind];
    const graph = a.page !== undefined ? show(a.page) : ui.editor.graph;
    const model = graph.model;
    const cell = (id) => {
      const c = model.getCell(id);
      if (c == null) throw new Error('no cell ' + JSON.stringify(id));
      return c;
    };
    // The index a place names among the children of `parent`, once `moving`
    // (if it is one of them) has been taken out.
    const indexOf = (parent, place, moving) => {
      const kids = (parent.children || []).filter((k) => k !== moving);
      if (place === 'Top') return kids.length;
      if (place === 'Bottom') return 0;
      const above = place.Above !== undefined;
      const i = kids.indexOf(cell(above ? place.Above : place.Below));
      if (i < 0) throw new Error('the named sibling is not a child of the parent');
      return above ? i + 1 : i;
    };
    const setGeometry = (c, change) => {
      let geo = model.getGeometry(c);
      geo = geo != null ? geo.clone() : new mxGeometry();
      change(geo);
      model.setGeometry(c, geo);
    };
    const labelOf = (c) =>
      c.value != null && typeof c.value === 'object'
        ? c.value.getAttribute('label') || ''
        : c.value || '';

    // Page operations are their own model changes and replace the graph's
    // root; everything else is one update, as one user action is.
    const paged = ['AddPage', 'RemovePage', 'RenamePage', 'MovePage', 'SetPageSettings'].includes(kind);
    if (!paged) model.beginUpdate();
    try {
      switch (kind) {
        case 'CreateElement': {
          const init = a.init;
          let geo = null;
          if (init.geometry != null) {
            const g = init.geometry;
            geo = new mxGeometry(g.x, g.y, g.width, g.height);
            geo.relative = !!g.relative;
            if (g.offset != null) geo.offset = point(g.offset);
            if (g.source_point != null) geo.setTerminalPoint(point(g.source_point), true);
            if (g.target_point != null) geo.setTerminalPoint(point(g.target_point), false);
            if (g.points != null && g.points.length > 0) geo.points = g.points.map(point);
          }
          let value = init.label;
          if (init.properties.length > 0) {
            const node = mxUtils.createXmlDocument().createElement('UserObject');
            node.setAttribute('label', init.label);
            for (const [k, v] of init.properties) node.setAttribute(k, v);
            value = node;
          }
          const c = new mxCell(value, geo, init.style);
          if (init.kind === 'Shape') c.vertex = true;
          else if (init.kind === 'Edge') c.edge = true;
          else throw new Error('CreateElement of kind ' + init.kind + ' has no draw.io counterpart');
          if (a.id != null) c.id = a.id;
          c.visible = init.visible;
          c.connectable = init.connectable;
          c.collapsed = init.collapsed;
          const parent = cell(a.parent);
          graph.addCell(
            c,
            parent,
            indexOf(parent, a.place, null),
            init.source != null ? cell(init.source) : null,
            init.target != null ? cell(init.target) : null
          );
          break;
        }
        case 'DeleteElements':
          graph.removeCells(a.ids.map(cell), a.include_edges);
          break;
        case 'Move': {
          const c = cell(a.id);
          const geo = model.getGeometry(c);
          if (geo != null && geo.relative) {
            // draw.io has no call that sets the relative position alone; the
            // geometry is written directly.
            setGeometry(c, (g) => {
              g.x = a.to.x;
              g.y = a.to.y;
            });
          } else {
            const x = geo != null ? geo.x : 0;
            const y = geo != null ? geo.y : 0;
            graph.moveCells([c], a.to.x - x, a.to.y - y);
          }
          break;
        }
        case 'Resize':
          graph.resizeCell(cell(a.id), new mxRectangle(a.to.x, a.to.y, a.to.width, a.to.height));
          break;
        case 'Rotate':
          // What the Arrange panel's angle field calls.
          graph.setCellRotation(cell(a.id), a.degrees);
          break;
        case 'SetOffset':
          setGeometry(cell(a.id), (g) => {
            g.offset = a.offset != null ? point(a.offset) : null;
          });
          break;
        case 'SetStyle': {
          const c = cell(a.id);
          if (a.value === 'Token') {
            model.setStyle(c, mxUtils.addStylename(model.getStyle(c), a.key));
          } else if (a.value === 'Unset') {
            graph.setCellStyles(a.key, null, [c]);
            const style = model.getStyle(c);
            if (style != null && mxUtils.indexOfStylename(style, a.key) >= 0) {
              model.setStyle(c, mxUtils.removeStylename(style, a.key));
            }
          } else {
            graph.setCellStyles(a.key, a.value.Value, [c]);
          }
          break;
        }
        case 'ReplaceStyle':
          graph.setCellStyle(a.style, [cell(a.id)]);
          break;
        case 'SetLabel':
          graph.cellLabelChanged(cell(a.id), a.text, false);
          break;
        case 'SpliceLabel': {
          const c = cell(a.id);
          const chars = Array.from(labelOf(c));
          if (a.at + a.delete > chars.length) throw new Error('splice outside the label');
          chars.splice(a.at, a.delete, ...Array.from(a.insert));
          graph.cellLabelChanged(c, chars.join(''), false);
          break;
        }
        case 'Reparent': {
          const c = cell(a.id);
          const parent = cell(a.parent);
          if (a.keep_position && a.place === 'Top') {
            // What dropping a cell on a container calls.
            graph.moveCells([c], 0, 0, false, parent);
          } else {
            graph.cellsAdded([c], parent, indexOf(parent, a.place, c), null, null, !!a.keep_position);
          }
          break;
        }
        case 'Reorder': {
          const c = cell(a.id);
          if (a.place === 'Top') graph.orderCells(false, [c]);
          else if (a.place === 'Bottom') graph.orderCells(true, [c]);
          else {
            const parent = model.getParent(c);
            model.add(parent, c, indexOf(parent, a.place, c));
          }
          break;
        }
        case 'SetTerminal': {
          const edge = cell(a.edge);
          const isSource = a.end === 'Source';
          if (a.point != null) {
            setGeometry(edge, (g) => g.setTerminalPoint(point(a.point), isSource));
          }
          graph.connectCell(edge, a.terminal != null ? cell(a.terminal) : null, isSource);
          break;
        }
        case 'SetWaypoints':
          setGeometry(cell(a.edge), (g) => {
            g.points = a.points.length > 0 ? a.points.map(point) : null;
          });
          break;
        case 'Group': {
          const cells = graph.getCellsForGroup(mxUtils.sortCells(a.ids.map(cell), true));
          const group = graph.createGroupCell(cells);
          group.setStyle(a.style);
          if (a.group_id != null) group.id = a.group_id;
          graph.groupCells(group, 0, cells);
          break;
        }
        case 'Ungroup': {
          // The body of draw.io's ungroup action.
          const c = cell(a.id);
          graph.ungroupCells([c]);
          if (model.contains(c) && model.getChildCount(c) === 0 && model.isVertex(c)) {
            graph.setCellStyles('container', '0', [c]);
          }
          break;
        }
        case 'SetFlag': {
          const c = cell(a.id);
          if (a.flag === 'Visible') model.setVisible(c, a.value);
          else if (a.flag === 'Collapsed') graph.foldCells(a.value, false, [c], false);
          else if (a.flag === 'Connectable') c.setConnectable(a.value);
          else throw new Error('unknown flag ' + a.flag);
          break;
        }
        case 'SetProperty':
          graph.setAttributeForCell(cell(a.id), a.key, a.value != null ? a.value : null);
          break;
        case 'AddLayer': {
          const layer = new mxCell(a.name);
          if (a.id != null) layer.id = a.id;
          graph.addCell(layer, model.root);
          break;
        }
        case 'RemoveLayer':
          graph.removeCells([cell(a.id)], false);
          break;
        case 'AddPage': {
          const id = a.key != null ? a.key : ui.createPageId();
          ui.insertPage(ui.createPage(a.name, id), Math.min(a.index, ui.pages.length));
          break;
        }
        case 'RemovePage':
          ui.removePage(pageOf(a.page));
          break;
        case 'RenamePage':
          ui.editor.graph.model.execute(new RenamePage(ui, pageOf(a.page), a.name));
          break;
        case 'MovePage': {
          const from = ui.pages.indexOf(pageOf(a.page));
          ui.movePage(from, Math.min(a.index, ui.pages.length - 1));
          break;
        }
        case 'SetPageSettings': {
          const s = a.settings;
          if (s.page_width != null && s.page_height != null) {
            const now = graph.pageFormat;
            if (now.width !== s.page_width || now.height !== s.page_height) {
              ui.setPageFormat(new mxRectangle(0, 0, s.page_width, s.page_height), true);
            }
          }
          const background = s.background != null ? s.background : null;
          if ((graph.background || null) !== background) ui.setBackgroundColor(background);
          if (graph.isGridEnabled() !== s.grid) graph.setGridEnabled(s.grid);
          if (!!graph.shadowVisible !== s.shadow) graph.setShadowVisible(s.shadow);
          if (!!graph.mathEnabled !== s.math) ui.setMathEnabled(s.math);
          break;
        }
        default:
          throw new Error('unknown operation ' + kind);
      }
    } finally {
      if (!paged) model.endUpdate();
    }
  }

  window.__diagroveRun = function (xml, ops) {
    const out = {baseline: null, edited: null, error: null};
    try {
      load(xml);
      out.baseline = fileXml();
      if (ops.length > 0) {
        ops.forEach((op, i) => {
          try {
            applyOp(op);
          } catch (e) {
            throw new Error('operation ' + (i + 1) + ': ' + (e && e.message ? e.message : e));
          }
        });
        out.edited = fileXml();
      }
    } catch (e) {
      out.error = String(e && e.message ? e.message : e);
    }
    return out;
  };
}
// END PAGE

function readCases(dir, resave) {
  const expects = new Map();
  const manifest = path.join(dir, 'manifest.tsv');
  if (fs.existsSync(manifest)) {
    for (const line of fs.readFileSync(manifest, 'utf8').split('\n').slice(1)) {
      const cols = line.split('\t');
      if (cols.length > 1) expects.set(cols[0], cols[1]);
    }
  }
  const cases = [];
  for (const file of fs.readdirSync(dir).sort()) {
    if (resave) {
      if (!file.endsWith('.expected.drawio')) continue;
      const name = file.slice(0, -'.expected.drawio'.length);
      cases.push({name, xml: fs.readFileSync(path.join(dir, file), 'utf8'), ops: []});
    } else {
      if (!file.endsWith('.ops.json')) continue;
      const name = file.slice(0, -'.ops.json'.length);
      if (expects.get(name) === 'rejected') continue;
      let ops;
      try {
        ops = JSON.parse(fs.readFileSync(path.join(dir, file), 'utf8'));
      } catch (e) {
        ops = null;
      }
      cases.push({name, xml: fs.readFileSync(path.join(dir, name + '.drawio'), 'utf8'), ops});
    }
  }
  return cases;
}

async function main() {
  const args = process.argv.slice(2);
  const resave = args.includes('--resave');
  const [casesDir, outDir] = args.filter((a) => a !== '--resave');
  if (!casesDir || !outDir) {
    console.error('usage: node edit-driver.js <cases-dir> <out-dir> [--resave]');
    process.exit(2);
  }
  const base = process.env.DRAWIO_BASE_URL;
  if (!base) throw new Error('DRAWIO_BASE_URL is not set');
  const cases = readCases(casesDir, resave);
  fs.mkdirSync(outDir, {recursive: true});
  const puppeteer = findPuppeteer();
  const browser = await puppeteer.launch({
    headless: 'chrome-headless-shell',
    args: ['--disable-gpu', '--no-sandbox', '--disable-setuid-sandbox', '--disable-dev-shm-usage'],
    userDataDir: '/tmp/diagrove-edit-driver-' + process.pid,
  });
  let failed = 0;
  let version = null;
  try {
    let page = null;
    const open = async () => {
      if (page != null) await page.close();
      page = await browser.newPage();
      // Pinned so that runs are comparable: viewport, language, no plugins or
      // storage back ends.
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
    await open();
    for (const c of cases) {
      let result;
      if (c.ops == null) {
        result = {error: 'the operation script is not a JSON array'};
      } else {
        try {
          result = await page.evaluate((xml, ops) => window.__diagroveRun(xml, ops), c.xml, c.ops);
        } catch (e) {
          result = {error: 'driver: ' + String(e.message || e)};
          await open();
        }
      }
      const out = (suffix) => path.join(outDir, c.name + suffix);
      if (result.error) {
        failed += 1;
        fs.writeFileSync(out('.error.txt'), result.error + '\n');
        process.stderr.write('FAIL ' + c.name + ': ' + result.error + '\n');
      } else if (resave) {
        fs.writeFileSync(out('.resaved.xml'), result.baseline);
      } else {
        fs.writeFileSync(out('.baseline.xml'), result.baseline);
        fs.writeFileSync(out('.edited.xml'), result.edited != null ? result.edited : result.baseline);
      }
    }
  } finally {
    await browser.close();
    fs.rmSync('/tmp/diagrove-edit-driver-' + process.pid, {recursive: true, force: true});
  }
  fs.writeFileSync(path.join(outDir, 'drawio-version.txt'), String(version) + '\n');
  process.stderr.write(cases.length - failed + ' of ' + cases.length + ' done by draw.io ' + version + '\n');
  process.exit(failed > 0 ? 1 : 0);
}

main().catch((e) => {
  console.error('edit-driver failed:', e);
  process.exit(1);
});
