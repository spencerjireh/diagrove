# 07 Excalidraw

Status: import built and judged (2026-12-28); look, fonts and export are later rounds

Covers D11, A8.

## Import

Input: `.excalidraw` JSON, and `.excalidraw.svg` / `.excalidraw.png` with an embedded scene.

| Excalidraw element | Native result |
|---|---|
| rectangle, ellipse, diamond | Shape with sketch style |
| line, arrow | Edge; bindings become connections; multi-point paths become waypoints |
| freedraw | Freehand path shape |
| text | Label, or a text shape when standalone; bound text becomes the container's label |
| image | Image shape; file data embedded |
| frame | Container |
| group | Group |
| embeddable, iframe | Placeholder with link |

Style mapping: stroke and background colour, fill style (hachure, cross-hatch, solid),
stroke width and style, roughness, roundness, opacity, font family and size, arrowheads.
The hand-drawn fonts need open-licensed equivalents shipped with the app.

The roughness seed of each element is kept so shapes do not change appearance between
renders or clients.

## Contract (M6, first round): import

This section is the whole agreement between the import (crate `excalidraw`, the
`from-excalidraw` command), the editor's entry and the judge. The judge is written from
this section and Excalidraw's published file format alone. Where this section and
Excalidraw differ, this section says what Diagrove does. Drawing the result in a
hand-drawn look, fonts, and the export are later rounds; this round fixes which
elements and style keys come out.

### Command

`diagrove from-excalidraw <file> [-o <out.drawio>]`

- Writes a `.drawio` file with one page to `<out.drawio>`, or to standard output
  without `-o` (with `-o`, standard output is empty). The page XML is written inline
  (not compressed).
- Standard error: one line per element left out or approximated (see "Notes"), in the
  order given there, and nothing else on success.
- Exit 0 when a file was written, with or without notes. Exit 1 when the input cannot
  be read (see "Input"); then no output file is written, standard output is empty and
  standard error holds one line.
- The same input bytes always give the same output bytes.
- Any input ends with exit 0 or 1; no input makes the command crash or run without end.

### Input

The form is found from the content, not the file name:

1. Bytes starting with the PNG signature: the scene is in the first `tEXt` chunk whose
   keyword is `application/vnd.excalidraw+json`. Each byte of the chunk's text is one
   character (Latin-1); the text is an envelope (below). No such chunk: unreadable.
2. Otherwise, UTF-8 text containing `payload-type:application/vnd.excalidraw+json`: the
   payload is the text between the first `<!-- payload-start -->` and the next
   `<!-- payload-end -->`, with surrounding white space removed, as base64. With
   `<!-- payload-version:1 -->`, or no version comment, the decoded bytes are UTF-8;
   with any other version each decoded byte is one character. The result is an
   envelope.
3. Otherwise the bytes are UTF-8 JSON: the scene itself.

An envelope is JSON. With a string member `encoded` it must also have
`"encoding": "bstring"`; each character of `encoded` is one byte (a character above
U+00FF: unreadable); with `"compressed": true` the bytes are a zlib stream whose
content is the scene as UTF-8, otherwise the bytes are the scene as UTF-8. Without
`encoded`, the envelope is the scene itself.

A scene is a JSON object with an array member `elements`. A member `type`, when
present, must be `"excalidraw"` or `"excalidraw/clipboard"`. `files` (an object) and
`appState.viewBackgroundColor` are the only other members read.

Unreadable (exit 1): not valid UTF-8 or JSON where required; JSON nested deeper than
128 levels; the top level is not an object, has no `elements` array or has another
`type`; a broken PNG, base64 or zlib stream; decompressed content above 256 MiB.

### Elements read

Elements are taken in array order ("scene order"). For each:

- Not an object, or no string `id`: left out, note `left out element <n>: no id`
  (`<n>` is its place in the array, from 1).
- `"isDeleted": true`: dropped without a note.
- An `id` already used by an earlier element that was not dropped for the reason
  above: left out, note `duplicate id`.
- `type` missing, not a string, or not one of rectangle, ellipse, diamond, stickynote,
  text, line, arrow, freedraw, image, frame, magicframe, embeddable, iframe: left out,
  note `unknown element type <type>` (`<type>` as given, `?` for a missing or
  non-string one; at most 40 characters).

A member that is missing, of the wrong JSON type, or a number above 1e9 in size, takes
its default: `x`, `y`, `width`, `height`, `angle` 0; `strokeColor` `#1e1e1e`;
`backgroundColor` `transparent`; `fillStyle` `solid`; `strokeWidth` 2; `strokeStyle`
`solid`; `roughness` 1; `opacity` 100; `roundness` null (but a legacy
`"strokeSharpness": "round"` counts as `{"type": 2}`); `groupIds` empty; `frameId`
null; `points` empty; `fontSize` 20; `fontFamily` 5; `text` and `originalText` the
other of the two, or empty; `autoResize` true; `startArrowhead` null; `endArrowhead`
`arrow` for an arrow and null for a line (a JSON null is null, not missing). Unknown
members are ignored.

### What each element becomes

| Element | Result |
|---|---|
| rectangle, stickynote | Shape; style `rounded=0`, or for a non-null `roundness` `rounded=1;absoluteArcSize=1;arcSize=<2r>` |
| ellipse | Shape; token `ellipse` |
| diamond | Shape; token `rhombus`; `rounded=1` for a non-null `roundness`, else `rounded=0` |
| text | The label of its container, or a shape with token `text` (see "Text") |
| line, arrow, freedraw | Edge (see "Edges") |
| image | Shape; `shape=image;imageAspect=0;image=<url>` (see "Images") |
| frame, magicframe | Container shape (see "Frames and groups") |
| embeddable, iframe | Shape; `rounded=0`; label: the element's `link` when it is a string, else empty; note `embed drawn as a box with its link` |

`r` for a rectangle: with `roundness.type` 3, `f` is `roundness.value` when it is a
positive number, else 32, and `r` is `f` when `min(width, height) > 4f`, else
`0.25 × min(width, height)`; with any other type `r` is `0.25 × min(width, height)`.

An ellipse with an object member `arc` is drawn whole; note
`ellipse arc drawn as a whole ellipse`.

Shapes: geometry `x`, `y`, `width`, `height` of the element (a negative width or
height is made positive by moving `x` or `y`), relative to the parent (see "Frames and
groups"). Every shape and edge made from an element has `html=1`; rectangle, stickynote,
ellipse, diamond and embeds also have `whiteSpace=wrap`.

#### Style keys

Colours: `#rgb`, `#rgba`, `#rrggbb` and `#rrggbbaa` (any case) become lower-case
`#rrggbb` (alpha dropped); `transparent` becomes `none`. Any other value takes the
default of its member and the element gets one note `colour not understood`.

Numbers in styles, geometry and notes are rounded to two decimals (halves away from
zero) and written without trailing zeros, without a trailing point and without an
exponent; `-0` is `0`.

Rectangle, stickynote, ellipse, diamond and embeds have:

- `strokeColor`, `fillColor` (from `backgroundColor`), `strokeWidth`.
- `fillStyle=` `hachure`, `cross-hatch`, `zigzag` or `solid` as the element's
  `fillStyle` (any other value: `hachure`), only when `fillColor` is not `none`.
- `strokeStyle` `dashed`: `dashed=1;fixDash=1;dashPattern=8 <8 + strokeWidth>`;
  `dotted`: `dashed=1;fixDash=1;dashPattern=1.5 <6 + strokeWidth>`; else no dash keys.
- `sketch=1;curveFitting=1;jiggle=<roughness>` (embeds: none of the three).
- `opacity=<n>` when `opacity`, held to 0..100, is below 100.
- `rotation=<degrees>` when `angle × 180 / π`, brought into [0, 360), does not round
  to 0 or 360.

A style holds exactly the tokens and keys this section gives for the element; their
order is not fixed.

#### Text

A text element is bound when its `containerId` names an element that becomes a
rectangle, stickynote, ellipse, diamond or arrow and that has not already taken an
earlier text. A bound text makes no cell: its `originalText` is the container's label
and the container gets `fontSize`, `fontColor` (the text's `strokeColor`) and
`fontFamily`; a shape container also gets `align` (the text's `textAlign`: `left`,
`center` or `right`; default `center`) and `verticalAlign` (`top`, `middle`, `bottom`;
default `middle`); an arrow gets `labelBackgroundColor`, the page background or
`#ffffff` when there is none.

Any other text is a shape with token `text` and `strokeColor=none;fillColor=none`,
`fontSize`, `fontColor`, `fontFamily`, `align` (default `left`), `verticalAlign`
(default `top`), `opacity` and `rotation` as above, and `whiteSpace=wrap` when
`autoResize` is false. Its label is `originalText` when `autoResize` is false, else
`text`.

`fontFamily`: 1 `Virgil`, 2 `Helvetica`, 3 `Cascadia`, 5 `Excalifont`, 6 `Nunito`,
7 `Lilita One`, 8 `Comic Shanns`, 9 `Liberation Sans`, 10 `Assistant`; anything else
`Excalifont`.

Labels are HTML: `&` is written `&amp;`, `<` `&lt;`, `>` `&gt;`, a line break (`\n`,
`\r\n` or `\r`) `<br>`; other control characters are removed.

#### Edges

The absolute points of a line, arrow or freedraw are `(x + px, y + py)` for each
`[px, py]` of `points` (entries that are not two numbers are skipped), turned by
`angle` about the centre of their bounding box. No points: left out, note `no points`.
One point: it is both ends. The edge's geometry has the first point as source point,
the last as target point and the others as waypoints, relative to the parent's
top-left corner; an edge has no `rotation`.

Style: `rounded=0`, `strokeColor`, `strokeWidth` (freedraw: 2.5 × its `strokeWidth`),
dash keys, `opacity` as above; `curved=1` for a freedraw with three points or more, or
a line or arrow with a non-null `roundness`, three points or more and not
`"elbowed": true`; `sketch=1;curveFitting=1;jiggle=<roughness>` for line and arrow
only; `startArrow`, `startFill`, `endArrow`, `endFill` from `startArrowhead` and
`endArrowhead` (freedraw: both null):

| Arrowhead | Marker | Fill |
|---|---|---|
| null | `none` | 0 |
| `arrow`, and any value not listed | `open` | 0 |
| `bar` | `baseDash` | 0 |
| `circle`, `dot` | `oval` | 1 |
| `circle_outline` | `oval` | 0 |
| `triangle` | `block` | 1 |
| `triangle_outline` | `block` | 0 |
| `diamond` | `diamond` | 1 |
| `diamond_outline` | `diamond` | 0 |
| `cardinality_one`, `crowfoot_one` | `ERone` | 0 |
| `cardinality_many`, `crowfoot_many` | `ERmany` | 0 |
| `cardinality_one_or_many`, `crowfoot_one_or_many` | `ERoneToMany` | 0 |
| `cardinality_exactly_one` | `ERmandOne` | 0 |
| `cardinality_zero_or_one` | `ERzeroToOne` | 0 |
| `cardinality_zero_or_many` | `ERzeroToMany` | 0 |

Bindings (line and arrow): when `startBinding.elementId` names another element that
becomes a shape, the edge's source is that shape; `endBinding` likewise gives the
target. The points stay as they are. Where on the shape the end was fixed is not kept.

A line with three points or more whose `backgroundColor` is not `none` loses its fill;
note `fill of a line is not kept`.

#### Images

`files[<fileId>].dataURL` must have the form `data:<mime>;base64,<data>` with `<mime>`
matching `image/[a-z0-9.+-]+` and `<data>` non-empty and made of `A-Z a-z 0-9 + / =`.
Then `<url>` is `data:<mime>,<data>`. Otherwise the image is left out, note
`image data missing`. Also `flipH=1` when `scale[0]` is negative, `flipV=1` when
`scale[1]` is negative, `opacity` and `rotation` as above. An object member `crop` is
ignored; note `image crop is not kept`.

#### Frames and groups

A frame is a shape with `rounded=0`, `whiteSpace=wrap`, `container=1`, `collapsible=0`,
`fillColor=none`, `strokeColor=#bbbbbb`, `strokeWidth=2`, `align=left`,
`verticalAlign=bottom`, `labelPosition=center`, `verticalLabelPosition=top`,
`fontColor=#999999` and `fontSize=14`, its
`name` as label (empty when not a string), and nothing from its own stroke, fill,
angle or opacity. A frame's parent is the layer; its own `frameId` and `groupIds` are
not read.

Groups: only an element's outermost group, the last entry of `groupIds`, is kept.
Elements that become cells (bound texts and frames do not count) and share an outermost
group are that group's members. A group with two members or more becomes a group cell:
a shape whose whole style is `group`, with an empty label, not connectable, and as geometry the
smallest box around its members' boxes (a shape's box is its geometry before rotation;
an edge's box is the bounding box of its points). A group with one member is not
kept; that element counts as ungrouped.

Parents:

- A group member's parent is its group cell. A group cell's parent is the frame named
  by the `frameId` of its first member in scene order, when that names a frame; else
  the layer.
- An ungrouped element whose `frameId` names a frame: that frame.
- Otherwise the layer.

Geometry is relative to the parent's top-left corner (the layer's is the origin).

#### Order and IDs

The page has the root cell `0`, one layer `1`, and then the cells. Each cell's place
is the smallest scene position among the element it comes from and everything below
it; cells are written parent first, then its children, siblings by place. IDs are
`x1`, `x2`, ... in the order written.

A cell made from an element is written as
`<object label="…" excalidrawId="<id>" …><mxCell …/></object>` with, after
`excalidrawId`, `excalidrawSeed="<seed>"` when `seed` is an integer, and `link="<link>"`
when the element's `link` is a string starting with `http://`, `https://` or
`mailto:`. Group cells have no such attributes.

The page is named `Page-1`. Its background is `appState.viewBackgroundColor` when that
is a colour other than `transparent` (colour rules above; no note), else none.

### Notes

One line each: `left out <id>: <reason>` or `approximated <id>: <reason>` (the element
without an id has its own form, above). `<id>` is the element's id with control
characters written as `?`. Lines come in scene order of their elements; for one
element in this order: `ellipse arc drawn as a whole ellipse`,
`embed drawn as a box with its link`, `image crop is not kept`,
`fill of a line is not kept`, `colour not understood`. An element that is left out has
only its `left out` line.

### What holds

- Each element that is not dropped gives exactly one of: a cell with its
  `excalidrawId`, a label on its container, or a `left out` line.
- The output reads back: `diagrove info` accepts it, and `diagrove convert` of it
  succeeds.
- The JSON, SVG and PNG forms of one scene give the same output and notes.
- Not kept, by design: `locked`, `version`, `index`, `customData`, text
  `lineHeight`, where an arrow end was fixed on its shape, inner groups, freedraw
  pressure.

### Editor

Opening a file in the editor accepts the three input forms, found by content: the
scene opens as a new local document named after the file with the extension replaced
by `.drawio`, and the notes are shown to the user. Pasting text that is a scene (a JSON
object with an `elements` array and `type` `excalidraw/clipboard` or `excalidraw`)
inserts its cells as the paste of copied shapes does, with fresh IDs. An unreadable
file shows an error and changes nothing.

### Settled before integration (2026-12-28)

Rulings on points raised by the sessions; they are part of the contract.

1. Control characters, everywhere this section names them, are U+0000 to U+001F and
   U+007F to U+009F. A `\u` escape in the JSON that is half of a surrogate pair on its
   own is read as U+FFFD.
2. Broken PNG: chunks are walked from the signature until the scene chunk is found. A
   chunk on the way (the scene chunk included) that runs past the end of the file or
   has a wrong CRC makes the file unreadable. Nothing after the scene chunk is
   checked; `IHDR` and `IEND` are not required.
3. `<type>` in `unknown element type <type>` is cut to 40 characters, then its control
   characters are written as `?`.
4. A `roundness` that is JSON null is null. The legacy `strokeSharpness` counts only
   when `roundness` is missing, or is neither an object nor null.
5. A `points` entry holding a number above 1e9 in size is skipped.
6. `colour not understood` is given only for a string that is not a colour (a value of
   another JSON type takes the default without a note), and only for members the
   result uses: `strokeColor` of rectangle, stickynote, ellipse, diamond, embeds, text
   (bound or not; the note carries the text's id), line, arrow and freedraw;
   `backgroundColor` of rectangle, stickynote, ellipse, diamond, embeds and line. None
   for image and frame.
7. A freedraw's dash pattern uses the element's own `strokeWidth`, not the 2.5 times
   value.
8. JSON depth: an array or object at the top level is level 1; 128 levels are read,
   129 are unreadable.
9. `seed` is an integer when its value is whole and at most 2^53 in size (`12.0`
   counts, and is written `12`); the 1e9 rule does not apply to it.
10. In `excalidrawId` and `link`, control characters, U+FFFE and U+FFFF are written as
    `?`. In labels they are removed (tab included; line breaks become `<br>` as said
    above).
11. Editor: the editor had no paste of copied shapes, so paste of a scene is defined
    here. It acts on pasted text for which the import's scene test holds (a `type`
    may be absent), and not while a text field has the keyboard. The cells get fresh
    IDs with parents and terminals remapped, go on top of the first visible unlocked
    layer, are selected, and make one undo step; their bounding box is centred on the
    visible area, rounded to whole units. Read-only documents refuse the paste. The
    scene's page background is ignored. Notes go to the Notes panel's import
    warnings; an unreadable scene shows in the error banner and changes nothing.
    Other pasted text does nothing, as before. An opened scene counts as modified.

12. Input that contains the SVG payload-type marker but no `payload-start` and
    `payload-end` pair after it is unreadable, even if it would parse as JSON.
13. The SVG payload's base64: ASCII white space inside it is ignored and padding may
    be missing; anything else that is not base64 is unreadable.
14. Plain JSON that is an envelope (it has `encoded` and no `elements`) is unreadable:
    form 3 is the scene itself. A scene `type` that is not a string is unreadable.
15. An empty `type` is written `?` in the note, like a missing one.
16. The radius `r` uses the sizes after they are made positive.
17. A `points` entry with more than two members is skipped, like any entry that is
    not exactly two numbers.
18. The `backgroundColor` of a line is judged for `colour not understood` whatever
    its number of points. Members the result does not use never give the note.
19. `roundness` that is an object without a usable `type` (for example `{}`) is
    non-null with "any other type". A text may be bound to a container that comes
    later in scene order. A binding may name any element that becomes a shape,
    frames and standalone texts included; a bound text is not a shape.
20. Points turn clockwise on screen: `x' = cx + dx cos a - dy sin a`,
    `y' = cy + dx sin a + dy cos a`.
21. Left open to the writer: whether a group cell is a plain `mxCell` or an `object`
    without `excalidrawId`; whether a page without background has no attribute or
    `none`; geometry attributes that are 0 may be absent.

22. Also left open to the writer: a missing `label` on the `object` wrapper (or
    `value` on a plain `mxCell`) means an empty label; the order of attributes is not
    fixed.
23. A `seed` is taken as the double its JSON number reads as: `9007199254740993`
    reads as 2^53, is kept and is written `9007199254740992`; the next double above
    is not kept.

## Export (best effort)

Native sketch-style shapes map back to Excalidraw elements. Content with no equivalent
(stencils, HTML labels, live blocks) is exported as images. Export is not lossless and
the UI says so.

## Not supported

Excalidraw libraries (`.excalidrawlib`) on first release; live collaboration with
Excalidraw clients; its end-to-end encrypted share links.

## Open questions

- EX1 (settled 2026-12-28): the sketch renderer matches draw.io's sketch output for
  the same file (D6). An imported scene then looks as it would in draw.io; closeness to
  Excalidraw's own rendering is not a separate target.
- EX2 (settled 2026-12-28): the seven families the import names besides Helvetica and
  Liberation Sans (Excalifont, Virgil, Cascadia Code, Nunito, Lilita One, Comic Shanns,
  Assistant) are shipped from their official sources, six under the SIL Open Font
  License 1.1 and Comic Shanns under MIT. Files, sources and versions:
  01-licensing, "Bundled fonts"; how they resolve: 05-rendering-and-text, "Fonts".
