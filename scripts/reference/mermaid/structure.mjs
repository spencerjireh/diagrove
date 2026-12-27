// The M1 oracle (docs/specs/12-evals.md, "Mermaid"): parses every source of
// corpus/judge/mermaid with upstream Mermaid's own parser and writes what it extracts
// in the JSON form of docs/specs/06-mermaid.md ("Structure", and the third round's
// "Structure: class diagram", "state diagram" and "ER diagram") to
// expected/<name>.json.
//
// Upstream is run here only, in a container (run.sh), never by Diagrove. This file is
// the adapter from upstream's parse result to the contract's form. Where upstream's
// model and the contract's wording differ the contract's wording is followed; each
// such place is marked "Contract:" below and listed in the judge's README.
//
// It also reads the sources of M5 (export/sources.json) and writes what upstream makes
// of each to export/upstream.json.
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
 *  keeps the `<br>` as written and turns `#35;` into `&#35;`. The codes are decoded
 *  in one pass, so what a code gives is not decoded again (`#38;amp;` is `&amp;`). */
function text(s) {
  return s
    .replace(BREAK, '\n')
    .replace(/&#(\d+);|&([a-z]+);/g, (all, n, name) =>
      n !== undefined ? String.fromCodePoint(Number(n)) : name in NAMED ? NAMED[name] : all,
    );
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

/** `~T~` written `<T>` (06, "Structure: class diagram"). */
function generic(s) {
  let open = false;
  return s.replace(/~/g, () => ((open = !open) ? '<' : '>'));
}

/** Contract: `style` is resolved from `classDef default`, the classes in order, then
 *  the `style` statements. Upstream resolves it when it draws. */
function resolve(defs, classes, own) {
  const style = {};
  const split = (list) => (list ?? []).flatMap((e) => e.split(',')).filter((e) => e.trim() !== '');
  if (defs.has('default')) addStyles(style, split(defs.get('default')));
  for (const c of classes) if (defs.has(c)) addStyles(style, split(defs.get(c)));
  addStyles(style, split(own));
  return sorted(style);
}

const CLASS_ENDS = { none: 1, extension: 1, composition: 1, aggregation: 1, dependency: 1, lollipop: 1 };

function classDiagram(model, ast, source, notes) {
  // The members in source order, from the tree: the model keeps attributes and
  // methods apart.
  const raw = new Map(); // member id of the tree -> its text as written
  const order = new Map(); // class id -> member ids in source order
  const own = new Map(); // class id -> the declarations of its `style` statements
  const walk = (node) => {
    for (const child of node.children ?? []) {
      if (child.type === 'Class' || child.type === 'MemberStatement') {
        const id = child.type === 'Class' ? child.classId : child.children.find((c) => c.type === 'ClassRef').classId;
        for (const m of child.children.filter((c) => c.type === 'Member')) {
          raw.set(m.id, m.text);
          if (!order.has(id)) order.set(id, []);
          order.get(id).push(m.id);
        }
      } else if (child.type === 'Style') {
        for (const target of child.styleSource.targets) {
          if (!own.has(target)) own.set(target, []);
          own.get(target).push(...child.styleSource.declarations);
        }
      } else if (child.type === 'Namespace') {
        walk(child);
      }
    }
  };
  walk(ast);
  const defs = new Map(model.styleClasses.map((c) => [c.id, c.styles]));
  const classes = model.classes.map((c) => {
    const parsed = new Map([...c.attributes, ...c.methods].map((m) => [m.ast, m]));
    const members = (order.get(c.id) ?? []).map((id) => {
      const m = parsed.get(id);
      if (!m) throw new Error(`member ${id} of the tree is not in the model`);
      // Contract: `text` is the member as written without its visibility and its
      // classifier. Upstream splits it into a name, parameters and a return type;
      // the kind, the visibility and the classifier are upstream's.
      let t = raw.get(id).trim();
      if (m.visibility !== '') {
        if (t[0] !== m.visibility) throw new Error(`member ${id}: the visibility is not the first character`);
        t = t.slice(1);
      }
      if (m.classifier !== '') {
        const close = t.lastIndexOf(')');
        if (m.kind === 'method' && t[close + 1] === m.classifier) t = t.slice(0, close + 1) + t.slice(close + 2);
        else if (t.endsWith(m.classifier)) t = t.slice(0, -1);
        else throw new Error(`member ${id}: the classifier is not where the contract reads it`);
      }
      return {
        kind: known({ attribute: 'attribute', method: 'method' }, m.kind, 'member kind'),
        visibility: m.visibility === '' ? null : m.visibility,
        text: generic(t).trim(),
        classifier: known({ '': null, '*': 'abstract', $: 'static' }, m.classifier, 'classifier'),
      };
    });
    if (members.length !== c.attributes.length + c.methods.length) throw new Error(`class ${c.id}: members of the tree and of the model differ`);
    // Contract: `click` and its kin are read and ignored. Upstream adds the class
    // `clickable`, and lists `default` first.
    const names = c.classes.filter((n) => n !== 'default' && n !== 'clickable');
    return {
      id: c.id,
      label: text(c.type ? `${c.label}<${generic(c.type)}>` : c.label),
      annotations: c.annotations,
      members,
      namespace: c.parent ?? null,
      classes: names,
      style: resolve(defs, names, own.get(c.id)),
    };
  });
  if (model.interfaces.length) throw new Error('upstream reads a lollipop as an interface, not as a class');
  return {
    type: 'class',
    direction: model.direction,
    classes,
    relations: model.relations.map((r) => ({
      from: r.start.id,
      to: r.end.id,
      line: known({ solid: 'solid', dotted: 'dotted' }, r.line, 'line'),
      from_end: (known(CLASS_ENDS, r.start.type, 'end'), r.start.type),
      to_end: (known(CLASS_ENDS, r.end.type, 'end'), r.end.type),
      from_cardinality: r.start.multiplicity ?? null,
      to_cardinality: r.end.multiplicity ?? null,
      label: r.label === undefined ? null : text(r.label),
    })),
    namespaces: model.namespaces.map((n) => ({ id: n.id, classes: n.classes })),
    notes: model.notes.map((n) => ({ for: n.class ?? null, text: text(n.text) })),
  };
}

function stateDiagram(model, ast, source, notes) {
  // From the tree: the composite of each state's first appearance, and which of a
  // state's texts is the one of `state "Text" as Name`.
  const first = new Map(); // state name -> the composite of its first appearance, or null
  const named = new Map(); // state name -> the text of `state "Text" as Name`
  const lines = new Map(); // state name -> the texts of its description lines
  const walk = (node, owner) => {
    for (const child of node.children ?? []) {
      if (child.type === 'Composite' || child.type === 'State') {
        if (child.name !== '[*]' && !first.has(child.name)) first.set(child.name, owner);
        if (child.description !== undefined) {
          const written = source.slice(child.range.start).trimStart();
          if (/^state\s/.test(written)) named.set(child.name, child.description);
          else {
            if (!lines.has(child.name)) lines.set(child.name, []);
            lines.get(child.name).push(child.description);
          }
        }
      }
      walk(child, child.type === 'Composite' ? child.name : owner);
    }
  };
  walk(ast, null);
  if (model.regions.length) throw new Error('upstream reads concurrent regions');
  const defs = new Map(model.classes.map((c) => [c.id, c.styles]));
  const states = model.states.map((s) => {
    const marker = s.kind === 'start' || s.kind === 'end';
    const described = lines.get(s.id) ?? [];
    const as = named.get(s.id);
    if (s.descriptions.length !== described.length + (as === undefined ? 0 : 1)) {
      throw new Error(`state ${s.id}: descriptions of the tree and of the model differ`);
    }
    // Contract: `label` is the text of `state "Text" as Name`; else the one
    // description line; else the id. Upstream keeps all of them as descriptions.
    let label = s.id;
    let descriptions = described;
    if (marker) label = '';
    else if (as !== undefined) label = as;
    else if (described.length === 1) [label, descriptions] = [described[0], []];
    // Contract: `parent` is the composite of the first appearance. Upstream keeps
    // the last body the state is written in.
    const parent = marker ? (s.parent ?? null) : first.get(s.id);
    if (parent === undefined) throw new Error(`state ${s.id} is not in the tree`);
    if (parent !== (s.parent ?? null)) notes.push(`state ${s.id}: upstream's parent is ${s.parent ?? null}, the last body; the contract's ${parent}, the first`);
    return {
      id: s.id,
      label: text(label),
      descriptions: descriptions.map(text),
      kind: known({ plain: 'state', start: 'start', end: 'end', choice: 'choice', fork: 'fork', join: 'join', composite: 'composite' }, s.kind, 'state kind'),
      parent,
      classes: s.classes,
      style: resolve(defs, s.classes, s.styles),
    };
  });
  return {
    type: 'state',
    direction: model.direction,
    states,
    transitions: model.transitions.map((t) => ({ from: t.from, to: t.to, label: t.label === '' ? null : text(t.label) })),
    notes: model.notes.map((n) => ({ state: n.target, placement: known({ left: 'left', right: 'right' }, n.side, 'note side'), text: text(n.text) })),
  };
}

const CARDINALITY = { onlyOne: 'exactly_one', zeroOrOne: 'zero_or_one', oneOrMore: 'one_or_more', zeroOrMore: 'zero_or_more' };

function erDiagram(model, ast, source, notes) {
  const defs = new Map(model.classes.map((c) => [c.name, c.styles]));
  if (model.subgraphs.length) throw new Error('upstream reads subgraphs');
  return {
    type: 'er',
    direction: model.direction,
    entities: model.entities.map((e) => ({
      id: e.name,
      label: e.alias === '' ? e.name : text(e.alias),
      attributes: e.attributes.map((a) => ({
        type: a.type,
        name: a.name,
        keys: a.keys,
        comment: a.comment === '' ? null : text(a.comment),
      })),
      classes: e.classes,
      style: resolve(defs, e.classes, e.styles),
    })),
    relationships: model.relationships.map((r, i) => {
      // Contract: with `""` the label is null. Upstream keeps the empty text.
      if (r.label === '') notes.push(`relationship ${i}: upstream keeps the empty label`);
      return {
        from: r.from.name,
        to: r.to.name,
        from_cardinality: known(CARDINALITY, r.from.cardinality, 'cardinality'),
        to_cardinality: known(CARDINALITY, r.to.cardinality, 'cardinality'),
        identifying: r.identifying,
        label: r.label === '' ? null : text(r.label),
      };
    }),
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
  if (prepared.diagramType === 'classDiagram' || prepared.diagramType === 'class') {
    return { structure: classDiagram(model, ast, source, notes), notes };
  }
  if (prepared.diagramType === 'stateDiagram' || prepared.diagramType === 'state') {
    return { structure: stateDiagram(model, ast, source, notes), notes };
  }
  if (prepared.diagramType === 'er') {
    return { structure: erDiagram(model, ast, source, notes), notes };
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

// The sources upstream cannot be the oracle of (contract-only.json, name to reason):
// the contract accepts, refuses or reads them and upstream 13.0.0 does otherwise. The
// expected file of an accepted one is written by hand from the contract and kept
// here as it is; what upstream makes of it is recorded beside the reason.
const onlyAt = path.join(corpus, 'contract-only.json');
const contractOnly = fs.existsSync(onlyAt) ? JSON.parse(fs.readFileSync(onlyAt, 'utf8')) : {};
const usedOnly = new Set();

for (const dir of ['flowchart', 'sequence', 'class', 'state', 'er']) {
  for (const [name, source] of names(dir)) {
    if (name in contractOnly) {
      usedOnly.add(name);
      const at = path.join(corpus, 'expected', `${name}.json`);
      if (!fs.existsSync(at)) {
        fail(`${dir}/${name}: contract-only, and expected/${name}.json is not written`);
        continue;
      }
      written.set(`${name}.json`, fs.readFileSync(at, 'utf8'));
      let upstreamSays;
      try {
        const { structure, other } = await read(source);
        const same = structure && JSON.stringify(structure, null, 1) + '\n' === written.get(`${name}.json`);
        if (same) fail(`${dir}/${name}: contract-only, but upstream gives the same structure`);
        upstreamSays = structure ? 'upstream reads another structure' : `upstream reads a ${other} diagram`;
      } catch (e) {
        upstreamSays = `upstream refuses it or the adapter cannot place it: ${(e.shortMessage ?? e.message).split('\n')[0]} (line ${e.line ?? '?'})`;
      }
      differences[name] = [`by the contract alone: ${contractOnly[name]}`, upstreamSays];
      continue;
    }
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
    if (name in contractOnly) usedOnly.add(name);
    let type = null;
    try {
      type = mermaid.detectType(source);
    } catch {
      type = null;
    }
    try {
      await mermaid.prepare(source);
      upstream[name] = { refused: false, type };
      if (dir === 'invalid' && !(name in contractOnly)) fail(`invalid/${name}: upstream accepts it`);
    } catch (e) {
      upstream[name] = { refused: true, type, code: e.code ?? null, line: e.line ?? null };
      if (dir === 'unsupported' && type === null) fail(`unsupported/${name}: upstream has no such type`);
    }
  }
}
for (const name of Object.keys(contractOnly)) if (!usedOnly.has(name)) fail(`contract-only.json: ${name} has no source`);
written.set('upstream-refusals.json', JSON.stringify(upstream, null, 1) + '\n');
written.set('upstream-differences.json', JSON.stringify(differences, null, 1) + '\n');

// M5 (the export of native shapes): export/sources.json holds the source the contract
// gives for every page the judge exports, written by `diagrove-mermaidjudge
// export-sources`. What upstream reads from each goes to export/upstream.json; a
// source upstream refuses is recorded as such, and the judge reports it.
const exportedAt = path.join(corpus, 'export', 'sources.json');
const upstreamAt = path.join(corpus, 'export', 'upstream.json');
let exportedBody = null;
let exportedRefused = 0;
if (fs.existsSync(exportedAt)) {
  const sources = JSON.parse(fs.readFileSync(exportedAt, 'utf8'));
  const result = {};
  for (const name of Object.keys(sources).sort()) {
    try {
      const { structure, other } = await read(sources[name]);
      if (structure && structure.type === 'flowchart') {
        result[name] = structure;
      } else {
        result[name] = { refused: `upstream reads a ${other ?? structure.type} diagram` };
        exportedRefused += 1;
      }
    } catch (e) {
      result[name] = { refused: (e.shortMessage ?? e.message).split('\n')[0] };
      exportedRefused += 1;
    }
  }
  exportedBody = JSON.stringify(result, null, 1) + '\n';
  console.log(`${Object.keys(result).length} exported sources, ${exportedRefused} that upstream refuses`);
}

const out = path.join(corpus, 'expected');
if (exportedBody !== null) {
  if (check) {
    if (!fs.existsSync(upstreamAt) || fs.readFileSync(upstreamAt, 'utf8') !== exportedBody) fail('export/upstream.json is not what upstream gives');
  } else {
    fs.writeFileSync(upstreamAt, exportedBody);
  }
}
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
