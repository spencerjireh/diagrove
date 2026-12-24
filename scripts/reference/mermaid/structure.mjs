// The M1 oracle (docs/specs/12-evals.md, "Mermaid"): parses every source of
// corpus/judge/mermaid with upstream Mermaid's own parser and writes what it extracts
// in the JSON form of docs/specs/06-mermaid.md ("Structure") to expected/<name>.json.
//
// Upstream is run here only, in a container (run.sh), never by Diagrove. This file is
// the adapter from upstream's parse result to the contract's form. Where upstream's
// model and the contract's wording differ the contract's wording is followed; each
// such place is marked "Contract:" below and listed in the judge's README.
//
// Usage: node structure.mjs <corpus dir> [--check]
//   --check  writes nothing; fails when a committed file differs from what would be
//            written.

import fs from 'node:fs';
import path from 'node:path';
import mermaid from 'mermaid';

const corpus = process.argv[2];
const check = process.argv.includes('--check');
if (!corpus) {
  console.error('usage: node structure.mjs <corpus dir> [--check]');
  process.exit(64);
}

const BREAK = /<br\s*\/?>/gi;
const NAMED = { quot: '"', amp: '&', lt: '<', gt: '>', apos: "'", nbsp: ' ' };

/** Contract: `<br>` forms become a line feed and entity codes are decoded. Upstream
 *  keeps the `<br>` as written and turns `#35;` into `&#35;`. */
function text(s) {
  return s
    .replace(BREAK, '\n')
    .replace(/&#(\d+);/g, (_, n) => String.fromCodePoint(Number(n)))
    .replace(/&([a-z]+);/g, (all, n) => (n in NAMED ? NAMED[n] : all));
}

/** `["fill:#f9f", " stroke : #333"]` to `{fill: "#f9f", stroke: "#333"}`, later wins. */
function addStyles(into, list) {
  for (const entry of list ?? []) {
    const at = entry.indexOf(':');
    if (at < 0) throw new Error(`a style without a colon: ${entry}`);
    into[entry.slice(0, at).trim()] = entry.slice(at + 1).trim();
  }
}

function sorted(styles) {
  return Object.fromEntries(Object.entries(styles).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
}

const SHAPES = {
  undefined: 'rect',
  square: 'rect',
  round: 'round',
  stadium: 'stadium',
  subroutine: 'subroutine',
  cylinder: 'cylinder',
  circle: 'circle',
  doublecircle: 'double_circle',
  odd: 'asymmetric',
  diamond: 'diamond',
  hexagon: 'hexagon',
  lean_right: 'lean_right',
  lean_left: 'lean_left',
  trapezoid: 'trapezoid',
  inv_trapezoid: 'inv_trapezoid',
};

const ENDS = {
  arrow_point: ['none', 'arrow'],
  arrow_open: ['none', 'none'],
  arrow_circle: ['none', 'circle'],
  arrow_cross: ['none', 'cross'],
  double_arrow_point: ['arrow', 'arrow'],
  double_arrow_circle: ['circle', 'circle'],
  double_arrow_cross: ['cross', 'cross'],
};

function known(table, key, what) {
  if (!(String(key) in table)) throw new Error(`upstream ${what} ${key} has no place in the contract`);
  return table[String(key)];
}

function flowchart(model, ast, source, notes) {
  // The tree of the source: subgraphs in the order of their keywords, what is
  // directly inside each, and where each node name appears first.
  const order = []; // subgraph names, by keyword
  const inside = new Map(); // subgraph name -> names of the subgraphs directly inside
  const firstIn = new Map(); // node name -> name of the innermost subgraph of its first appearance, or null
  const seen = []; // node names by first appearance
  const walk = (node, owner) => {
    for (const child of node.children ?? []) {
      if (child.type === 'Subgraph') {
        order.push(child.name);
        inside.set(child.name, []);
        if (owner !== null) inside.get(owner).push(child.name);
        walk(child, child.name);
      } else if (child.type === 'Node') {
        if (!firstIn.has(child.name)) {
          firstIn.set(child.name, owner);
          seen.push(child.name);
        }
      } else {
        walk(child, owner);
      }
    }
  };
  walk(ast, null);
  const upstreamIds = new Set(model.subgraphs.map((s) => s.id));
  for (const name of order) if (!upstreamIds.has(name)) throw new Error(`subgraph ${name} is not in the model`);
  if (order.length !== model.subgraphs.length) throw new Error('subgraphs of the tree and of the model differ');

  // Contract: a subgraph without an id and with a title of several words is
  // `subGraph<n>`, n counting such subgraphs from 0. Upstream counts every subgraph,
  // in the order of their `end`.
  const rename = new Map();
  let anonymous = 0;
  for (const name of order) {
    if (/^subGraph\d+$/.test(name)) {
      const to = `subGraph${anonymous++}`;
      if (to !== name) notes.push(`subgraph id ${name} upstream is ${to} by the contract`);
      rename.set(name, to);
    }
  }
  const id = (name) => rename.get(name) ?? name;

  // Contract: an edge may end at a subgraph; the subgraph is then not also a node.
  // Upstream lists a vertex with the subgraph's id as well.
  const vertices = model.vertices.filter((v) => !upstreamIds.has(v.id));
  const nodeOrder = seen.filter((name) => !upstreamIds.has(name));
  const modelOrder = vertices.map((v) => v.id);
  if (JSON.stringify(nodeOrder) !== JSON.stringify(modelOrder)) {
    throw new Error(`nodes by first appearance ${nodeOrder} are not the model's ${modelOrder}`);
  }

  const classes = new Map(model.classes.map((c) => [c.id, c]));
  const clicked = new Set([
    ...(model.links ?? []).map((l) => l.id),
    ...(model.tooltips ?? []).map((t) => t[0]),
    ...(model.callbacks ?? []).map((c) => c.id ?? c[0]),
  ]);
  const nodes = vertices.map((v) => {
    if (v.labelType !== 'text' && v.labelType !== 'string') {
      throw new Error(`node ${v.id} has a ${v.labelType} label: not a source for M1`);
    }
    if (Object.keys(v.props ?? {}).length) throw new Error(`node ${v.id} has properties: not a source for M1`);
    // Contract: a click line is read and ignored. Upstream adds the class `clickable`.
    const own = v.classes.filter((c) => !(c === 'clickable' && clicked.has(v.id)));
    const style = {};
    const apply = (c) => {
      const def = classes.get(c);
      if (def) {
        addStyles(style, def.styles);
        addStyles(style, def.textStyles);
      }
    };
    apply('default');
    own.forEach(apply);
    addStyles(style, v.styles);
    return { id: v.id, label: text(v.text), shape: known(SHAPES, v.type, 'shape'), classes: own, style: sorted(style) };
  });

  // Contract: `style` holds the properties as written. Upstream adds `fill:none` to
  // an edge that a `linkStyle` names.
  const wroteFill = /^\s*linkStyle\b.*\bfill\s*:/m.test(source);
  const edges = model.edges.map((e) => {
    if (e.labelType !== 'text' && e.labelType !== 'string') {
      throw new Error(`edge ${e.id} has a ${e.labelType} label: not a source for M1`);
    }
    const [start, end] = known(ENDS, e.type, 'edge type');
    const style = {};
    addStyles(style, model.defaultStyle);
    addStyles(style, e.style);
    if (!wroteFill && style.fill === 'none') delete style.fill;
    return {
      from: id(e.start),
      to: id(e.end),
      label: e.text === '' ? null : text(e.text),
      line: known({ normal: 'normal', thick: 'thick', dotted: 'dotted', invisible: 'invisible' }, e.stroke, 'stroke'),
      start,
      end,
      length: e.length,
      style: sorted(style),
    };
  });

  const byId = new Map(model.subgraphs.map((s) => [s.id, s]));
  const subgraphs = order.map((name) => {
    const s = byId.get(name);
    if (s.labelType !== 'text' && s.labelType !== 'string') {
      throw new Error(`subgraph ${name} has a ${s.labelType} title: not a source for M1`);
    }
    // Contract: a node belongs to the innermost subgraph where it first appears.
    // Upstream lists every node a subgraph mentions, wherever it appeared first.
    const mine = nodeOrder.filter((n) => firstIn.get(n) === name);
    const theirs = s.nodes.filter((n) => !upstreamIds.has(n));
    if (JSON.stringify([...mine].sort()) !== JSON.stringify([...theirs].sort())) {
      notes.push(`subgraph ${id(name)}: upstream lists ${theirs.join(',') || 'no node'}; the contract ${mine.join(',') || 'no node'}`);
    }
    return {
      id: id(name),
      title: text(s.title),
      direction: s.dir ?? null,
      nodes: mine,
      subgraphs: inside.get(name).map(id),
    };
  });
  // Contract: `subgraphs` in the order of their keywords. Upstream: of their `end`.
  if (JSON.stringify(model.subgraphs.map((s) => s.id)) !== JSON.stringify(order)) {
    notes.push('upstream lists the subgraphs in the order of their end');
  }

  return { type: 'flowchart', direction: model.direction, nodes, edges, subgraphs };
}

const ARROWS = {
  solid_open: ['solid', 'none'],
  dotted_open: ['dotted', 'none'],
  solid: ['solid', 'arrow'],
  dotted: ['dotted', 'arrow'],
  solid_cross: ['solid', 'cross'],
  dotted_cross: ['dotted', 'cross'],
  solid_point: ['solid', 'open'],
  dotted_point: ['dotted', 'open'],
  bidirectional_solid: ['solid', 'both'],
  bidirectional_dotted: ['dotted', 'both'],
};

function sequence(model, ast, source, notes) {
  let autonumber = false;
  const items = (statements) => {
    const out = [];
    for (const s of statements) {
      switch (s.kind) {
        case 'autonumber':
          // Contract: `autonumber` is one flag of the diagram. Upstream keeps it as a
          // statement in its place.
          autonumber = autonumber || s.visible !== false;
          break;
        case 'message': {
          const [line, head] = known(ARROWS, s.arrow, 'arrow');
          out.push({
            message: {
              from: s.from,
              to: s.to,
              text: text(s.text),
              line,
              head,
              activate: s.activation === 'activate',
              deactivate: s.activation === 'deactivate',
            },
          });
          break;
        }
        case 'note':
          out.push({ note: { placement: s.placement, participants: s.participants, text: text(s.text) } });
          break;
        case 'activation':
          out.push(s.active ? { activate: s.participant } : { deactivate: s.participant });
          break;
        case 'fragment':
          known({ loop: 1, alt: 1, opt: 1, par: 1, critical: 1, break: 1 }, s.fragment, 'block');
          out.push({
            block: {
              kind: s.fragment,
              sections: s.sections.map((sec) => ({ label: text(sec.label), items: items(sec.statements) })),
            },
          });
          break;
        case 'rect':
          // Contract: a `rect` is a block of one section whose label is the colour.
          out.push({ block: { kind: 'rect', sections: [{ label: s.color, items: items(s.statements) }] } });
          break;
        default:
          throw new Error(`upstream statement ${s.kind} has no place in the contract`);
      }
    }
    return out;
  };
  const list = items(model.statements);

  const boxNodes = (ast.children ?? []).filter((c) => c.type === 'Box');
  if (boxNodes.length !== model.boxes.length) throw new Error('boxes of the tree and of the model differ');
  const boxes = model.boxes.map((b, i) => {
    const head = source.slice(boxNodes[i].range.start).split('\n')[0];
    if (!/^box\b/.test(head)) throw new Error(`box ${i} is not where the tree says: ${head}`);
    let color = b.color ?? null;
    // Contract: a first word `transparent` is the colour. Upstream reads it and
    // keeps no colour.
    if (color === null && /^box\s+transparent\b/.test(head)) {
      color = 'transparent';
      notes.push(`box ${i}: upstream keeps no colour for transparent`);
    }
    return { label: b.label ? text(b.label) : null, color, participants: b.participants };
  });

  return {
    type: 'sequence',
    participants: model.participants.map((p) => ({ id: p.id, label: text(p.label), kind: p.kind })),
    boxes,
    autonumber,
    items: list,
  };
}

async function read(source) {
  const prepared = await mermaid.prepare(source);
  const { model, ast } = prepared.parse;
  const notes = [];
  if (prepared.diagramType === 'flowchart-v2' || prepared.diagramType === 'flowchart') {
    return { structure: flowchart(model, ast, source, notes), notes };
  }
  if (prepared.diagramType === 'sequence') {
    return { structure: sequence(model, ast, source, notes), notes };
  }
  return { other: prepared.diagramType, notes };
}

function names(dir) {
  const at = path.join(corpus, dir);
  if (!fs.existsSync(at)) return [];
  return fs
    .readdirSync(at)
    .filter((f) => f.endsWith('.mmd'))
    .sort()
    .map((f) => [f.slice(0, -4), fs.readFileSync(path.join(at, f), 'utf8')]);
}

let failed = 0;
const fail = (message) => {
  failed += 1;
  console.error(message);
};
const written = new Map();
const differences = {};

for (const dir of ['flowchart', 'sequence']) {
  for (const [name, source] of names(dir)) {
    try {
      const { structure, other, notes } = await read(source);
      if (!structure) {
        fail(`${dir}/${name}: upstream reads a ${other} diagram`);
        continue;
      }
      if (structure.type !== dir) fail(`${dir}/${name}: upstream reads a ${structure.type}`);
      written.set(`${name}.json`, JSON.stringify(structure, null, 1) + '\n');
      if (notes.length) differences[name] = notes;
    } catch (e) {
      fail(`${dir}/${name}: upstream refuses it or the adapter cannot place it: ${e.shortMessage ?? e.message} (line ${e.line ?? '?'})`);
    }
  }
}

// The sources Diagrove must refuse: what upstream makes of each. An `invalid` one must
// be refused by upstream too; an `unsupported` one is something upstream has.
const upstream = {};
for (const dir of ['invalid', 'unsupported']) {
  for (const [name, source] of names(dir)) {
    let type = null;
    try {
      type = mermaid.detectType(source);
    } catch {
      type = null;
    }
    try {
      await mermaid.prepare(source);
      upstream[name] = { refused: false, type };
      if (dir === 'invalid') fail(`invalid/${name}: upstream accepts it`);
    } catch (e) {
      upstream[name] = { refused: true, type, code: e.code ?? null, line: e.line ?? null };
      if (dir === 'unsupported' && type === null) fail(`unsupported/${name}: upstream has no such type`);
    }
  }
}
written.set('upstream-refusals.json', JSON.stringify(upstream, null, 1) + '\n');
written.set('upstream-differences.json', JSON.stringify(differences, null, 1) + '\n');

const out = path.join(corpus, 'expected');
if (check) {
  for (const [file, body] of written) {
    const at = path.join(out, file);
    if (!fs.existsSync(at) || fs.readFileSync(at, 'utf8') !== body) fail(`expected/${file} is not what upstream gives`);
  }
  for (const file of fs.readdirSync(out)) if (!written.has(file)) fail(`expected/${file} has no source`);
} else {
  fs.mkdirSync(out, { recursive: true });
  for (const file of fs.readdirSync(out)) if (!written.has(file)) fs.rmSync(path.join(out, file));
  for (const [file, body] of written) fs.writeFileSync(path.join(out, file), body);
}
console.log(`${written.size - 2} structures, ${Object.keys(upstream).length} refusals, ${failed} problems`);
process.exit(failed ? 1 : 0);
