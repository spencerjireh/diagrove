# 04 draw.io compatibility

Status: draft

Covers D6, D7, D8. Reuse rules are in 01-licensing.

## File format

- Container: `<mxfile>` with one `<diagram>` per page.
- A diagram's content is either inline `<mxGraphModel>` XML or a compressed string
  (raw deflate, then base64, of URL-encoded XML). Both are read; export writes
  whichever form each page was read in, and uncompressed for new pages.
- Cells: `<mxCell>` with `id`, `parent`, `value`, `style`, `vertex` or `edge`, `source`,
  `target`, and an `<mxGeometry>` child. Cells may be wrapped in `<UserObject>` or
  `<object>` carrying custom properties and placeholders.
- Cells `0` and `1` are the root and default layer by convention.
- Embedded forms: `.drawio`, `.xml`, `.drawio.svg` (model in the `content`
  attribute), `.drawio.png` (model in a PNG text chunk). All are read and written; see
  "Editable images".

## Import

1. Parse container, decompress pages.
2. Build pages, layers, elements. Keep cell IDs.
3. Parse each style string into typed properties plus passthrough (03-document-model).
4. Resolve shape references: built-in shape, stencil (if the stencil pack is installed),
   image, or unknown.
5. Parse `value` as plain text or the HTML subset (05-rendering-and-text) depending on
   the `html` style flag.
6. Keep everything not understood as passthrough at the nearest level, and the
   source text of everything (see Export).

Unknown shape: render a labelled placeholder with the cell's bounds; keep all data.

## Export

Implemented in `crates/compat-drawio` (`export`, `export_with`) and exposed as
`diagrove convert <in.drawio> -o <out.drawio> [--pages keep|plain|compressed]
[--layout keep|pretty|compact]`. The defaults keep each page's encoding and the
file's whitespace.

- Diagrove-only content degrades on export (not built yet; M5 and M6):

  | Content | Exported as |
  |---|---|
  | Live Mermaid block | The block with its generated shapes as children and its source in the attribute `mermaid-source`; reading the file gives the block back (06, "File form"; being built). The generated shapes are outside the round-trip rule: changes made to them elsewhere are not kept |
  | Sketch shapes | draw.io shapes with `sketch=1` and matching rough-style keys |
  | Anything with no equivalent | Image cell, with source data in a custom property |

### How losslessness is achieved (decision DC5)

Import keeps the *source text* of everything it reads, in the passthrough bags of
the model, next to the interpreted data. Export writes that text back wherever the
model still says what the text says, and rewrites only what differs.

- A cell (`<mxCell>`, or a `UserObject` / `object` wrapper holding one) keeps its own
  text (`#raw`) and the text that preceded it inside `<root>` (`#lead`: whitespace,
  comments, processing instructions, elements that are not cells, cells that were
  ignored because they have no ID or repeat one). On export the cell is read again
  from `#raw`; if that gives exactly the cell in the model, the text is written
  unchanged. Otherwise only the attributes and geometry that differ are changed in
  that text; unknown attributes, unknown child elements (for example
  `<mxRectangle as="alternateBounds">`), and the literal spelling of every unchanged
  attribute stay as they were.
- The `<mxfile>`, `<diagram>`, `<mxGraphModel>` and `<root>` start and end tags are
  kept as text and handled the same way, together with what sits between them
  (`#prolog`, `#epilog`, `#tail`, `#model-pre`, `#model-post`, `#root-pre`,
  `#root-tail`, `#model-tail`, and for compressed pages `#packed-pre`,
  `#packed-post`).
- A cell, page or document without source text (made by the editor) is written from
  its fields by the same code, starting from an empty `<mxCell/>`.
- Keys that start with `#` are reserved for this. An XML attribute name cannot start
  with `#`, so they cannot collide with attributes of the file. All other passthrough
  entries are attributes: of `<mxfile>` on the document, of `<mxGraphModel>` on the
  page (all except the six page settings), of `<mxCell>` on the element (all except
  the eleven interpreted ones). Attribute names are stored as written, prefix
  included, and namespace declarations are stored like any other attribute.
- Consequences: deleting a cell deletes the comments and ignored elements in front of
  it; a cell moved to another document keeps unknown attributes whose namespace
  prefix may not be declared there; memory holds each cell's text as well as its
  fields.

The source text is read by a lossless tokenizer (`raw.rs`) after `roxmltree` has
checked that the file is well-formed and has no DTD. The tokenizer keeps start tags,
attribute value literals, comments, processing instructions, CDATA sections and
whitespace byte for byte. Neither reading, writing nor freeing the tree recurses over
its depth, so nesting depth is bounded only by the file size.

### Format details relied on

- **Container.** `<mxfile>` with one `<diagram>` per page, or a bare `<mxGraphModel>`
  as the root. A bare model is written back bare (and is never compressed).
  Attributes of `<mxfile>` (`host`, `agent`, `version`, `etag`, `modified`, `type`,
  `compressed`, `pages`, anything else) are not interpreted and are written back.
  A `<diagram>` has `id` and `name`; a missing `name` reads as `Page-N` and is not
  added on export. Other diagram attributes are kept in the start tag text.
- **Page encoding.** A diagram holds either an `<mxGraphModel>` element or text:
  `base64(deflate-raw(encodeURIComponent(xml)))`. Standard base64 alphabet with
  padding; whitespace inside the payload is ignored on read. Export escapes with the
  `encodeURIComponent` set (everything except `A-Z a-z 0-9 - _ . ! ~ * ' ( )` is
  percent-encoded as UTF-8) and deflates at the default level. Deflate output
  differs between implementations, so a page whose content is unchanged is written
  with the payload it was read with (kept under `#compressed`); only a changed or
  newly compressed page gets a new payload. A diagram with
  neither a model nor text is an empty page: it is imported with a warning and
  written back as it was.
- **Converting encodings** (`--pages`). Compressed to plain: the decoded model is
  placed inside the diagram; an XML declaration inside the payload is dropped because
  it cannot appear there. Plain to compressed: namespace declarations in scope from
  `<mxfile>` and `<diagram>` are copied onto `<mxGraphModel>` so that the payload is
  a document on its own, and text beside the model is dropped because a document
  cannot have text outside its root. Comments and processing instructions are kept in
  both directions.
- **Attribute values on read.** As XML defines: `&lt; &gt; &amp; &quot; &apos;` and
  numeric character references are decoded; a literal tab, line feed or carriage
  return becomes a space (CR LF becomes one space); a character reference to one of
  them (`&#10;`, `&#xa;`) stays that character. Line breaks in labels are therefore
  only real when written as references, which is how draw.io writes them.
- **Attribute values on write** (only for attributes that changed or are new;
  unchanged ones keep their literal, quotes included). Double quotes; `&` `<` `>` `"`
  become `&amp; &lt; &gt; &quot;`; line feed, tab and carriage return become `&#xa;`
  `&#x9;` `&#xd;`; characters XML 1.0 cannot represent (C0 controls other than those
  three, U+FFFE, U+FFFF) are dropped. Nothing else is escaped: non-ASCII text is
  written as UTF-8. The same rule applies to `value`, `style` and every other
  attribute; `style` is otherwise an opaque string whose segments `crates/style`
  keeps exactly, including empty segments and a missing trailing `;`.
- **`value` and `label`.** The label is the cell's `value`, or the wrapper's `label`
  when the wrapper has one. With `html=1` the value is HTML that was escaped once as
  an attribute; Diagrove does not parse and re-serialise that HTML for export, so
  `&amp;lt;` in the file stays `&amp;lt;`.
- **Cell attributes interpreted:** `id`, `parent`, `value`, `style`, `vertex`, `edge`,
  `source`, `target`, `visible`, `connectable`, `collapsed`. Written for a changed
  flag: `vertex="1"` / `edge="1"` (the other removed), `connectable="0"`,
  `visible="0"`, `collapsed="1"`, and the attribute removed for the default. Flag
  spellings draw.io does not write (`visible="false"`, `vertex="true"`) are read as
  not set and kept as text.
- **Wrappers.** `<UserObject>` and `<object>` with an `<mxCell>` child. The wrapper's
  `id` wins over the cell's; every wrapper attribute other than `id` and `label` is a
  custom property (placeholders, `link`, `tooltip`, `placeholders="1"` included), in
  order. A cell that gains custom properties without having a wrapper is wrapped in
  `<object>`. Wrappers without a cell, wrappers nested in wrappers and unknown
  elements under `<root>` are not cells: they are kept as text in front of the next
  cell and reported as import warnings.
- **Geometry.** `<mxGeometry as="geometry">` with `x`, `y`, `width`, `height`
  (missing means 0, and 0 is not written for new geometry, as draw.io does),
  `relative="1"`, child `<mxPoint as="sourcePoint|targetPoint|offset">`, and
  `<Array as="points">` of `<mxPoint>`. Only the first `<mxGeometry>` of a cell is
  read; when a role repeats, the last point wins. Numbers are kept as written while
  unchanged (`10.0`, `1e2`, ` 7 `, `-0`); a changed number is written in the shortest
  form that reads back to the same value. Anything else inside the geometry
  (`alternateBounds`, other arrays, extra attributes) is kept as text.
- **Model attributes interpreted:** `pageWidth`, `pageHeight`, `background`, `grid`,
  `shadow`, `math`. All others (`dx`, `dy`, `gridSize`, `guides`, `tooltips`,
  `connect`, `arrows`, `fold`, `page`, `pageScale`, anything else) are passthrough.
- **Layout options.** `pretty` and `compact` drop whitespace-only text that has an
  element, comment or processing instruction as a sibling, and write start tags with
  one space between attributes. An element that holds any other text is written
  exactly as it was, so text content never changes. Structure nested more than 128
  levels deep is left as it was.

## Round-trip guarantee

For a file opened and exported without edits, with the default options:

- **Byte equality**: the output is the input. This is stronger than D7 asks and
  follows from keeping the source text; a compressed page whose content is unchanged
  keeps its payload text too.
- **Semantic equality (required)**, which is what remains once options or edits are
  involved: after decoding compressed pages, the XML trees are equal, ignoring only
  attribute order, quote style and entity spelling, and whitespace-only text beside
  elements. Element and attribute names, namespaces, every attribute value, text,
  comments, processing instructions and their order are the same, and each page
  keeps its encoding.
- **Render equality (required)**: both files render identically in draw.io.
- **Idempotence**: exporting the import of an export reproduces that export, under
  every option.

With `--pages` or `--layout` set, semantic equality holds apart from the page
encoding, and apart from the two conversions described above (an inner XML
declaration, text beside an inline model).

What "normalising" allows is defined exactly in 12-evals, "Round-trip equivalence", and
measured by `diagrove roundtrip`. One point is narrower there than the wording above: the
bytes of a compressed page are free, but a page stays compressed or plain as it was.

For an edited file, the guarantee applies to every cell that was not touched.

What lossless does not cover:

- Files the importer rejects are not converted at all: not well-formed XML, a DTD
  (rejected on purpose), invalid UTF-8, a root other than `<mxfile>` or
  `<mxGraphModel>`, a compressed page that does not decode or exceeds 64 MiB, and a
  compressed page whose payload is not an `<mxGraphModel>`. UTF-16 files are not read.
- The XML declaration's `encoding` is kept as written but the output is always UTF-8.
- The compressed payload's bytes once a page has been edited or re-encoded (see page
  encoding above).
- An editable PNG or SVG is read for its diagram only; exporting it writes a
  `.drawio` file (writing the image again is `diagrove-export`'s job, which draws a new
  picture).

Checked by `crates/compat-drawio/tests`: `corpus.rs` (every file of every tier on
disk, all nine option combinations), `cases.rs` (hand-written hostile files, and
that the comparison notices differences), `properties.rs` (documents built in
memory, generated hostile files, damaged files, edits). The comparison in
`tests/common` uses `roxmltree` only and shares no code with the exporter.

## Editable images

draw.io's "Include a copy of my diagram" writes the file XML into the exported image,
and draw.io opens such an image as the diagram. `diagrove_compat_drawio::embed` reads
and writes both forms, ported from `Editor.writeGraphModelToPng`,
`Editor.extractGraphModelFromPng`, `EditorUi.parsePng` and `Editor.extractGraphModel`
at the pinned commit. `import` (bytes) opens a PNG; `import` and `import_str` open an
SVG; `Import::source` says which form was read. The pictures themselves, and which
XML goes into them, are 05-rendering-and-text, "Image export".

### PNG

- Written (`write_png_diagram`) as the export dialog writes it: a `tEXt` chunk,
  keyword `mxfile`, holding `encodeURIComponent` of the file XML (so the chunk is
  ASCII), inserted right before the first `IDAT`. Optionally (`PngChunk::Compressed`)
  a `zTXt` chunk, keyword `mxfile`, compression method 0, zlib stream of the same
  text. A DPI other than 100 adds a `pHYs` chunk before `IDAT` as well
  (`write_png_dpi`, dots per metre rounded as `Math.round(dpi / 0.0254)`).
- Read (`png_diagram`) as draw.io reads it: chunks after the signature and `IHDR`,
  CRCs not checked, until `IDAT` or `IEND` or a chunk of length 0. The first `zTXt`
  or `tEXt` with keyword `mxfile` or `mxGraphModel` wins. `zTXt` data after the
  keyword's NUL and the method byte is inflated as zlib, or as a raw deflate stream
  when that fails (draw.io's export server and older command-line versions write raw
  deflate), read as UTF-8, and `+` becomes a space; an empty or undecodable `zTXt` is
  skipped. `tEXt` data is the text between the first and second NUL, read as
  Latin-1. Text starting with `%` is URL-decoded, and again if it still starts with
  `%`; a malformed escape is an error (`EmbedError::BadEncoding`), as
  `decodeURIComponent` throws.
- Limits: an inflated chunk is capped at 64 MiB (`EmbedError::TooLarge`); a PNG with
  no diagram chunk is `ImportError::NoDiagram`.

### SVG

- Written by `diagrove-export` as `EditorUi.exportSvg` writes it: the file XML in the
  `content` attribute of the root `<svg>`, escaped as the browser's serialiser
  escapes attributes (`&amp; &lt; &gt; &quot;`, and `&#10; &#13; &#9;` for line feed,
  carriage return and tab). The XML declaration and the SVG 1.1 document type come
  first. draw.io's comment line "Do not edit this file with editors other than ..."
  is not written: it names draw.io, and nothing reads it.
- Read: an SVG root's `content` is the XML when it starts with `<`, URL-encoded when
  it starts with `%`, otherwise base64 of text whose `%XX` and `%uXXXX` escapes are
  undone (`unescape(atob(...))`, the oldest form). The XML may be an `<mxfile>` or a
  bare `<mxGraphModel>`; compressed pages inside it are read as in any file.
- An SVG may declare a document type (draw.io's do), so the SVG is parsed with
  document types allowed, but only when the declaration has no internal subset: a
  `[` inside `<!DOCTYPE ...>` means entity definitions, and such a file is refused as
  any other file with a DTD is. No external DTD is ever fetched. An SVG without a
  `content` diagram is `ImportError::NoDiagram`.

### Checked

Unit tests in `embed.rs` (chunk layout, CRC, every read form including the export
server's, double encoding, bad escapes, `pHYs`, the three `content` encodings);
`crates/export/tests/export.rs` (every unit, feature and real file through both image
forms back to the same cells; property tests over arbitrary labels and chunk text;
damaged and random PNGs; an SVG with an internal subset; an 80 MiB `zTXt`);
`fuzz/fuzz_targets/image.rs`. Against real draw.io: `scripts/export-check/check.sh`
(results in the tracker's change log).

## Clipboard

`crates/compat-drawio/src/clipboard.rs` (tracker M2-10, format half; no UI). Ported from
upstream's `Graph.encodeCells`, `mxGraph.cloneCells`, `EditorUi.copyXml` / `copyCells`,
`EditorUi.pasteCells`, `EditorUi.importXml` and `Graph.importGraphModel`.

### What draw.io puts on the clipboard

A bare `<mxGraphModel>` on one line: `<root>`, cell `0`, layer `1`, then the copies.

- The copied set is the selection without cells that have a selected ancestor, in
  document order, each with everything below it.
- Copies get new IDs `2`, `3`, ... parents before children. A top-level copy has parent
  `1`; inside a copy, parents are the new IDs.
- A top-level copy is made absolute: a shape's `x`, `y` have the page position of its
  old parent added; an edge's free end points and waypoints likewise. Geometry below a
  top-level copy is unchanged (it is relative to a parent that is also copied).
- An edge terminal that is in the copied set is kept under its new ID. A terminal that
  is not copied is dropped, and that end gets a free point where the edge was drawn to
  end, rounded to whole numbers.
- A shape with relative geometry copied without its parent (an edge label on its own)
  becomes an absolute shape at the place it was drawn, without its offset.
- With the native clipboard the text is that XML (`copyXml`); through the hidden text
  field it is `encodeURIComponent` of it (`copyCells`).

`clipboard::encode(page, ids, view)` writes the first form and `encode_uri` the second.
Cells are written by the exporter, so a copied cell keeps its unknown attributes, its
wrapper and custom properties and unknown children (DC5); only ID, parent, terminals
and the changed geometry are patched.

Two of the rules need to know where things were drawn. The caller supplies that through
the `View` trait (origin of a parent, end point of an edge, position of a shape).
`ModelView` answers from geometry alone: exact for parents that are shapes with absolute
geometry; an edge end is taken as the centre of the terminal rather than the point on
its perimeter, and a child placed along an edge is put on the straight line between the
edge's ends. A caller that has the routed scene should implement `View` from it; the
editor shell does not yet.

### What is accepted on paste

`clipboard::decode(text, fresh_id)` reads, after removing characters XML cannot hold and
trimming:

| Form | Accepted by draw.io on paste |
|---|---|
| `<mxGraphModel>...` | yes |
| The same URL-encoded (`%3CmxGraphModel%3E...`); anything after the last `%3E` is cut | yes |
| `<mxfile>` with one `<diagram>`, inline or compressed; a lone `<diagram>` | yes |
| A URL-encoded file | yes |
| A compressed page on its own (base64 of deflate of URL-encoded XML) | no; accepted here because it is the same data |
| `<mxfile>` with several pages | draw.io adds the pages; here `ClipboardError::Pages`, use `import` |

The result is a `Paste`: the cells in tree order (parents first, back to front among
siblings), every one with a new ID from the caller's generator.

- One layer in the text: its content is returned with `parent: None`, to go into the
  layer pasted into, as draw.io merges it into the current layer. Several layers: they
  are returned as layers to add, with their content under them.
- Parents and edge terminals among the pasted cells are remapped to the new IDs. A
  terminal that names anything else (a cell that was not copied, a layer) is dropped;
  the edge keeps that end's free point if it has one.
- Cells that are not below the root (missing parent, parent cycle) are left out and
  counted in `Paste::dropped`; draw.io's decoder does not attach them either.
- Everything else about a cell is kept, including its source text, so a pasted cell
  exports with its unknown attributes and children under the new ID.
- `Paste::bounds` (upstream `getBoundingBoxFromGeometry` with edges) and
  `Paste::translate` (`translateCell`) give the two placements draw.io uses: offset by
  the paste counter times the grid size, or bounding box moved to the pointer.

Hardening is the importer's: the text goes through the same parser, so a DTD is
rejected (no entity expansion), and text over 64 MiB or a page that inflates past
64 MiB is refused before parsing. A `%` not followed by two hex digits, or bytes that
are not UTF-8 after decoding, are refused as `decodeURIComponent` refuses them.

### Not covered

- The `text/html` clipboard flavours: XML inside an HTML fragment or a `<span>`, the
  `data-mxgraph` embed, Lucidchart data. Only the text forms above are read.
- Pasting images, plain text as a new text cell, or text into the selected cell's label.
- `copyId` and `restoreRelativeChildren`: draw.io remembers, in memory, the edge an
  orphaned label was copied from and puts it back on that edge when pasted into the
  same diagram. Here such a label pastes as an absolute shape.
- `updateInheritedLabelValues`: draw.io writes the font styles an orphaned edge label
  inherited from its edge into the copy's style. Not done.
- `updateCustomLinks`: links between cells (`data:action/json` links naming cell IDs)
  are not rewritten to the new IDs. Page links are not remapped.
- The cut variant (`getCutCells`) and where to paste (insert point, paste counter,
  grid snap): the caller's business.
- Exact edge ends and label positions need a `View` backed by the scene; with
  `ModelView` they are the approximations described above.
- A multi-page file as pages.

### Checked

`crates/compat-drawio/tests/clipboard.rs`: the exact text for a small selection; every
accepted form decoding to the same cells; terminals, nesting, relative geometry,
unknown attributes and children; hostile input (DTD, entity expansion, external
entity, oversize, inflating payload, malformed escapes, foreign XML); every page of
`corpus/unit`, `feature` and `real` copied whole and pasted (1,078 cells on 174 pages:
equal data under the ID mapping, and the pasted cells copy to the same text again);
property tests over generated pages and random selections, damaged text and arbitrary
text. `fuzz/fuzz_targets/clipboard.rs` is the fuzz target. Against real draw.io:
`scripts/clipboard-spot-check.sh` (results in the change log of the tracker).

## Fidelity scope

Ordered by how early they are needed for parity. Each row becomes tracker tasks.

1. Basic shapes (rectangle, ellipse, rhombus, and the rest of the general set), fills,
   strokes, dashes, gradients, shadows, opacity, rounded corners, rotation, flips.
2. Edges: straight, orthogonal, elbow, entity-relation, curved, isometric; waypoints;
   fixed and floating connection points; arrowhead set; jumps at crossings.
3. Labels: plain text, alignment, spacing, overflow, word wrap, label position, edge labels.
4. Containers, groups, collapsed state, swimlanes, tables, layers, visibility.
5. HTML labels (subset).
6. Stencil interpreter and the stencil libraries.
7. Code-defined shape libraries (flowchart, UML, BPMN, ER, arrows, and so on).
8. Sketch (rough) style.
9. Placeholders, custom properties, links, tooltips.
10. Math labels, embedded images, page backgrounds.

## Out of scope

- draw.io plugins, custom JS in diagrams, storage integrations, the VSDX and Lucidchart
  importers.

## Open questions

- DC1: Exact list of style keys; generate it from the upstream source at the pinned commit.
- DC2: Which HTML constructs appear in real files; measure across the corpus before
  fixing the subset.
- DC3: Math label rendering (upstream uses MathJax); likely deferred past M1.
- DC4: How to track upstream changes: pin a commit, review diffs on a schedule.
