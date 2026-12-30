# 07 Excalidraw

Status: import, sketch drawing and fonts built (2026-12-28); export built and judged, shapes as images included (2026-12-30)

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

## Contract (M6, third round): export

This section is the whole agreement between the export (crate `excalidraw`, the
`to-excalidraw` command), the editor's entry and the judge. The judge is written from
this section, the import contract above, the `.drawio` format and Excalidraw's
published file format alone. The export is best effort: it keeps what Excalidraw can
hold and says what it could not. A shape with no equivalent is written as a rectangle
by this section, and as an image by the fourth round below (M6-9), which replaces
rule 9 here.

### Command

`diagrove to-excalidraw <file> [--page <n>] [-o <out.excalidraw>]`

- Writes page `n` of a `.drawio` file (pages count from 1; the default is 1) as an
  Excalidraw scene to `<out.excalidraw>`, or to standard output without `-o` (with
  `-o`, standard output is empty).
- Standard error: one line per cell left out or approximated (see "Notes"), and
  nothing else on success.
- Exit 0 when a scene was written. Exit 1 when the file cannot be read or the page
  does not exist; then no output file is written, standard output is empty and
  standard error holds one line.
- The same file and page always give the same output bytes.
- Any input ends with exit 0 or 1; no input makes the command crash or run without end.
- The crate: `diagrove_excalidraw::export(page)` gives the scene's text and the notes.

### The scene

The output is one JSON object in UTF-8 (member order and white space are not fixed):

- `"type": "excalidraw"`, `"version": 2`, `"source": "diagrove"`.
- `"elements"`: the elements, in the order given under "Order and IDs".
- `"appState"`: `{"viewBackgroundColor": <colour>, "gridSize": null}`, the colour
  being the page's background when it is a colour (colour rules below), else
  `#ffffff`.
- `"files"`: one member per image element (see "Images"), else empty.

Numbers are rounded to two decimals, `angle` to six (halves away from zero), and
written without an exponent; `-0` is `0`.

### What is exported

"Document order" is the order of the cells in the file. The root and the layers give
no element. A cell with `visible="0"`, and every cell below it (a layer's cells
included), is dropped without a note. Collapsed and locked change nothing. The style
of a cell is read as draw.io reads it: tokens without `=` first, later keys win.

A shape (vertex) is one of, by the first rule that fits:

1. **Edge label cell**: its parent is an edge. Left out, note
   `label cell of an edge is not exported`. Its own children are dropped without a
   note.
2. **Group cell**: its style has the token `group`. It gives no element; see "Groups
   and frames".
3. **Frame**: its style has `container=1`, its parent is a layer, and it has no
   `rotation`. Element `frame`.
4. **Text**: its style has the token `text`. Element `text`.
5. **Image**: its style has the token `image` or `shape=image`, and its `image` value
   has the form `data:<mime>,<data>` or `data:<mime>;base64,<data>` with `<mime>`
   matching `image/[a-z0-9.+-]+` and `<data>` non-empty and made of
   `A-Z a-z 0-9 + / =`. Element `image`. An image shape with any other `image` value
   is a rectangle with the note `image is not embedded`.
6. **Ellipse**: token `ellipse` or `shape=ellipse`. Element `ellipse`.
7. **Diamond**: token `rhombus` or `shape=rhombus`. Element `diamond`.
8. **Rectangle**: no `shape` key and none of the tokens `swimlane`, `triangle`,
   `hexagon`, `cylinder`, `cloud`, `actor`, `line`, `label`, `icon`. Element
   `rectangle`.
9. Anything else: element `rectangle`, note `shape <name> drawn as a rectangle`,
   `<name>` being the `shape` value, else the first of the tokens of rule 8 it has (at
   most 40 characters, control characters as `?`).

An edge is an element `arrow` when its start or end marker is not `none`, else `line`
(see "Edges"). An edge with no usable point at an end (below) is left out, note
`no points`.

### Members of every element

- `id`: see "Order and IDs". `type`.
- `x`, `y`, `width`, `height`: for a shape, its geometry made absolute by adding the
  geometry offsets of its ancestors (a cell with no geometry counts as 0, 0, 0, 0; a
  negative width or height is made positive by moving `x` or `y`).
- `angle`: the `rotation` style value in degrees brought into [0, 360), times π / 180;
  0 without one, for an edge, and for a frame.
- `strokeColor`: the `strokeColor` style value; `backgroundColor`: `fillColor`.
  Colours: `none` is `transparent`; `#rgb` and `#rrggbb` (any case) become lower-case
  `#rrggbb`; a missing key, or `default`, is `#000000` for `strokeColor` and `#ffffff`
  for `backgroundColor`; any other value takes that default and the cell gets one note
  `colour not understood`.
- `fillStyle`: the `fillStyle` style value when it is `hachure`, `cross-hatch`,
  `zigzag` or `solid`; else `hachure` when the style has `sketch=1`, else `solid`.
- `strokeWidth`: the style value when it is a number above 0, else 1.
- `strokeStyle`: without `dashed=1`, `solid`; with it, `dotted` when `dashPattern`
  starts with a number below 4, else `dashed`.
- `roughness`: with `sketch=1`, the `jiggle` value when it is a number of 0 or more,
  else 1; without `sketch=1`, 0.
- `opacity`: the style value held to 0..100, 100 without one.
- `roundness`: see each element.
- `seed`: the cell's `excalidrawSeed` attribute when it is a whole number from 0 to
  2^53 written in digits only; else the 32-bit FNV-1a hash of the element's `id` in
  UTF-8, with 0 made 1.
- `version` 1, `versionNonce` 0, `isDeleted` false, `updated` 1, `locked` false,
  `index` null.
- `link`: the cell's `link` attribute when it starts with `http://`, `https://` or
  `mailto:`, else null.
- `groupIds`, `frameId`: see "Groups and frames". `boundElements`: an array, see
  "Text" and "Edges"; empty when nothing is bound.

A frame has `strokeColor` `#bbbbbb`, `backgroundColor` `transparent`, `fillStyle`
`solid`, `strokeWidth` 2, `strokeStyle` `solid`, `roughness` 0, `opacity` 100 and
`roundness` null whatever its style, and a member `name`: its text (below), or null
when that is empty.

`roundness` is `{"type": 3}` for a rectangle with `rounded=1`, `{"type": 2}` for a
diamond with `rounded=1`, and null for every other shape.

### Text

The text of a cell is found from its label as in 06, "Text", step 1 (tags and
references, only with `html=1`), then: control characters other than the line break
are removed (a tab is a space) and line breaks at the two ends are dropped. Nothing
else is changed. When step 1 removed a tag other than `br`, `div` and `p`, the cell
gets the note `label formatting is not kept`.

- A rectangle, ellipse or diamond with a non-empty text also gives a **bound text**:
  a `text` element right after it, with `containerId` the shape's `id`; the shape's
  `boundElements` has `{"id": <text id>, "type": "text"}`.
- An arrow with a non-empty text likewise gives a bound text right after it.
- A line with a non-empty text gives a text element right after it with `containerId`
  null.
- A frame's text is its `name`; an image's text is not exported, note
  `label of an image is not exported`.
- A text shape is itself the text element; with an empty text it is left out, note
  `empty text`.

Members of a text element, besides those of every element:

- `text` and `originalText`: the text. `lineHeight` 1.25. `autoResize`: false for a
  text shape with `whiteSpace=wrap`, else true.
- `fontSize`: the `fontSize` style value when it is a number above 0, else 12.
- `fontFamily`: from the `fontFamily` style value: `Virgil` 1, `Helvetica` 2,
  `Cascadia` 3, `Excalifont` 5, `Nunito` 6, `Lilita One` 7, `Comic Shanns` 8,
  `Liberation Sans` 9, `Assistant` 10; anything else, or none, 2.
- `strokeColor`: the `fontColor` style value by the colour rules (default `#000000`).
  `backgroundColor` `transparent`, `fillStyle` `solid`, `strokeWidth` 1,
  `strokeStyle` `solid`, `roughness` 0, `roundness` null.
- `textAlign`: the `align` style value when it is `left`, `center` or `right`; else
  `center`, but `left` for a text shape. `verticalAlign`: `top`, `middle` or `bottom`
  from the style; else `middle`, but `top` for a text shape.
- `opacity`, `angle`, `groupIds`, `frameId`: those of the cell it comes from (for the
  text of an edge, `angle` 0).
- A text shape has its own geometry. Any other text has `width` = 0.6 × `fontSize` ×
  the number of characters of its longest line and `height` = 1.25 × `fontSize` × the
  number of lines, and is centred on the centre of its shape's box, or for an edge on
  the point at half the length of its path.

### Edges

The path of an edge is its source end, its waypoints (the `points` array of its
geometry) and its target end, each made absolute by adding the geometry offsets of
the edge's ancestors.

An end is **attached** when the edge's `source` (or `target`) names a shape of the
page that gives an element other than a frame. An attached end is the point where
the straight line from the centre of that shape's box to the neighbouring point of the
path leaves the box (the box is the element's `x`, `y`, `width`, `height`, not
rotated); when the neighbouring point is inside the box or is its centre, the end is
the centre. The neighbouring point of an end is the nearest waypoint, or without
waypoints the other end: its box centre when that end is attached, else its point. An
end that is not attached is the `sourcePoint` (or `targetPoint`) of the geometry; with
none, the edge is left out (`no points`).

- `x`, `y`: the first point of the path. `points`: every point of the path relative to
  it, the first being `[0, 0]`. `width`, `height`: the size of the box around the
  points.
- `strokeColor`, `strokeWidth`, `strokeStyle`, `roughness`, `opacity` as above;
  `backgroundColor` `transparent`; `fillStyle` `solid`.
- `roundness`: `{"type": 2}` with `curved=1` and three points or more, else null.
- `elbowed` false. `lastCommittedPoint` null.
- `startArrowhead` from `startArrow` (default `none`) and `startFill` (default 1),
  `endArrowhead` from `endArrow` (default `classic`) and `endFill` (default 1):

| Marker | Fill 1 | Fill 0 |
|---|---|---|
| `none` | null | null |
| `open`, `openThin` | `arrow` | `arrow` |
| `classic`, `classicThin`, `block`, `blockThin` | `triangle` | `triangle_outline` |
| `oval` | `circle` | `circle_outline` |
| `diamond`, `diamondThin` | `diamond` | `diamond_outline` |
| `baseDash`, `dash` | `bar` | `bar` |
| `ERone` | `crowfoot_one` | `crowfoot_one` |
| `ERmany` | `crowfoot_many` | `crowfoot_many` |
| `ERoneToMany` | `crowfoot_one_or_many` | `crowfoot_one_or_many` |
| `ERmandOne` | `cardinality_exactly_one` | `cardinality_exactly_one` |
| `ERzeroToOne` | `cardinality_zero_or_one` | `cardinality_zero_or_one` |
| `ERzeroToMany` | `cardinality_zero_or_many` | `cardinality_zero_or_many` |
| any other | `arrow` | `arrow` |

  A marker of the last row gives the note `arrowhead <name> drawn as an arrow`
  (`<name>` at most 40 characters, control characters as `?`), once per end.
- An arrow's attached end has `startBinding` (or `endBinding`)
  `{"elementId": <id>, "focus": 0, "gap": 1}`, and that element's `boundElements` has
  `{"id": <arrow id>, "type": "arrow"}` (once, also when both ends are attached to
  it); any other end has null. A line has both null.
- An edge whose style has an `edgeStyle` key and whose path has only its two ends
  gets the note `route drawn straight`.

### Images

An image element has `fileId` equal to its `id`, `status` `saved`,
`scale` `[sx, sy]` with `sx` -1 for `flipH=1` and `sy` -1 for `flipV=1` (else 1),
`crop` null, `roundness` null, `strokeColor` `transparent`, `backgroundColor`
`transparent`, `fillStyle` `solid`, `strokeWidth` 1, `strokeStyle` `solid` and
`roughness` 0. `files` has under the same id
`{"id": <id>, "mimeType": <mime>, "dataURL": "data:<mime>;base64,<data>", "created": 1}`.

### Groups and frames

- A **group** is a shape that is not a frame, not an edge label cell and not dropped,
  and that has at least one cell below it giving an element. Its group id is its cell
  ID. The `groupIds` of an element are the group ids of the groups among its cell's
  ancestors, nearest first; a group that itself gives an element (a container shape
  that is not a group cell) has its own group id first in its own `groupIds`, and so
  has its bound text.
- `frameId` is the `id` of the frame among the cell's ancestors, else null. A frame
  has `groupIds` empty and `frameId` null.

### Order and IDs

Elements are written in document order of their cells, depth first (a cell, its bound
text, then the cells below it), with one exception: every frame is written after the
last element whose `frameId` names it.

The `id` of an element made from a cell is the cell's `excalidrawId` attribute when it
has one that is not empty; else the cell's ID. The `id` of a bound text, and of the
text of a line, is that id followed by `-label`. Ids are given in the order the
elements are written, texts after their shape or edge; an id already given gets `-2`,
`-3`, ... added, the first that is free.

### Notes

One line each: `left out <id>: <reason>` or `approximated <id>: <reason>`, `<id>`
being the cell's ID in the file with control characters written as `?`. `left out`:
`label cell of an edge is not exported`, `no points`, `empty text`. Every other note
is `approximated`. Lines come in document order of their cells; for one cell in this
order: `shape <name> drawn as a rectangle`, `image is not embedded`,
`label of an image is not exported`, `label formatting is not kept`,
`arrowhead <name> drawn as an arrow` (start, then end), `route drawn straight`,
`colour not understood`. A cell that is left out has only its `left out` line.

### What holds

- Every cell of the page that is not the root, a layer or dropped gives exactly one
  of: one element (with or without a text bound to it), a group id only, or a
  `left out` line.
- The scene reads back: `diagrove from-excalidraw` accepts the output, with exit 0.
- Every `containerId`, `frameId`, binding `elementId`, `boundElements` id and `fileId`
  names an element or file of the scene; ids are unique.
- Round trip from Excalidraw: for a scene S whose elements are rectangles, ellipses,
  diamonds, texts, lines, arrows, images and frames, without groups nested in groups
  and without the members the import does not keep, the export of the import of S
  has an element for every element of S, with the same `id`, `type`, `seed` (when S
  had a whole one), `strokeColor`, `backgroundColor` (shapes; where the import keeps
  it), `strokeWidth`, `strokeStyle`, `roughness`, `opacity`, `fillStyle` (where
  the background is not transparent), `text`, `fontSize`, `fontFamily`,
  `containerId`, `frameId`, outermost group membership, arrowheads up to the two
  tables, `link`, the same box within 0.01 and the same `angle` within 0.0002; an
  edge end that is not attached within 0.01. A freedraw of S comes back as a line.
- Round trip to Excalidraw: importing the export of a page P and exporting that
  again gives the same elements as the first export, except `id`s that the first
  export had to change and attached ends within 0.01.
- Not kept, by design: the routes of edges, label cells of edges, HTML formatting,
  shapes other than the four kinds (pictures by the fourth round), gradients,
  shadows, where a label sits (`labelPosition`, `spacing`), `locked`, collapsed
  state, hidden cells, other pages.

### Settled before integration (2026-12-30)

These rulings are part of the contract. Where one differs from the text above, the
ruling holds.

Reading a page:

1. A layer is any direct child of the root. A cell that does not hang from a layer
   (no root, a missing parent, a ring of parents) is dropped without a note. A cell
   that is neither a shape nor an edge is dropped without a note, with everything
   below it.
2. The geometry offsets of ancestors are the `x`, `y` of every ancestor's geometry as
   written: layers and edges included, `relative` not looked at, and not moved for a
   negative size.
3. A flag (`container`, `html`, `dashed`, `sketch`, `rounded`, `curved`, `flipH`,
   `flipV`) is set only by the exact value `1`. A number in a style is what a usual
   decimal float reader takes after trimming white space, when finite (`1e2`, `+3`
   and `.5` are numbers; `12px` is not). `startFill` and `endFill` are 0 only when
   they are a number equal to 0. `dashPattern` starts with its first part separated
   by white space.
4. A frame has no `rotation` key at all; `rotation=0` makes the shape not a frame.
5. In rule 9, without a `shape` key, `<name>` is the first token in the order rule 8
   lists them.
6. The page background `none`, `default`, or anything that is not a colour gives
   `#ffffff`, without a note.

Text and notes:

7. Control characters are U+0000 to U+001F and U+007F to U+009F, as in the import's
   ruling 1.
8. `label formatting is not kept`: a comment or a declaration counts as a removed
   tag, and a closing tag counts by its name (so `li` and `h1` to `h6` give the
   note). The note is given also when the text ends up empty. An image and a group
   cell never get it; an image gets `label of an image is not exported` only when its
   text is not empty.
9. `colour not understood` is given only for members the result uses: `strokeColor`
   and `fillColor` of a rectangle, ellipse or diamond; `strokeColor` of an edge;
   `fontColor` only when a text element is made from the cell. A frame and an image
   never get it.
10. A marker with an empty name is of the last row of the table; its note is
    `arrowhead  drawn as an arrow`, with the two spaces.
11. A text shape with an empty text that has cells below it giving elements has its
    `left out` line and is still a group. A group cell with nothing below it that
    gives an element gives nothing.
12. The size of a text that is not a text shape uses the rounded `fontSize`;
    characters are Unicode scalar values.
13. A bound text, and the text of a line, has as `seed` the hash of its own `id` and
    `link` null. In `boundElements` the text comes first, then the arrows in the
    order they are written.

Edges:

14. The points of a path and the boxes of shapes are rounded to two decimals first;
    attached ends are computed from the rounded values and rounded again; `points`
    are the rounded absolute points less the first. "Inside the box" is strictly
    inside: a neighbouring point on the border gives that border point.

What holds:

15. The first bullet of "What holds" has the exception of ruling 11.
16. Round trip from Excalidraw is narrowed:
    - A text bound in S comes back as a text with `containerId` its container's `id`
      and the same `text`, `fontSize`, `fontFamily` and `strokeColor`; its own `id`,
      `seed`, `link`, `opacity`, `angle` and box are not kept. A text of S with an
      empty text does not come back. A text whose `containerId` names a line comes
      back free.
    - `strokeWidth`, `strokeStyle` and `roughness` are compared for rectangles,
      ellipses, diamonds, lines and arrows only; `strokeColor` for those and texts.
    - An arrow of S with both heads null comes back as a `line`, and a line of S with
      a head as an `arrow`.
    - A turned line or arrow comes back with `angle` 0 and its points turned; it is
      compared by its absolute points.
    - Boxes and points agree within 0.03, not 0.01.
    - A negative `seed` is not kept. Scenes in which the members of one group have
      different `frameId`s are outside the rule.
17. Round trip to Excalidraw is narrowed: the two exports are compared as sets by
    `id`, not by order, and the order inside `boundElements` is not compared. Not
    compared: `groupIds` beyond which elements share an outermost group of two
    members or more; `fillStyle` where the background is transparent; `textAlign` and
    `verticalAlign` of an arrow's text; `angle` beyond 0.0002. Pages with numbers
    above 1e9 or IDs holding control characters are outside the rule.

### Editor

The editor offers "Export as Excalidraw" for the current page: it saves the scene as
a local file named after the document with the extension `.excalidraw`, shows the
notes to the user, and says that the export is not lossless. Copying the selection for
Excalidraw is not part of this round.

## Contract (M6, fourth round): shapes as images

This section changes the export contract above and is part of it. It is the whole
agreement between the export, the editor's entry and the judge for shapes that
Excalidraw has no element for. Where it differs from the third round or its rulings,
this section holds. Everything it does not name stays as the third round says.

### Which shapes

Rule 9 of "What is exported" becomes: anything else is a **drawn shape**. A drawn
shape whose width and height (after rounding to two decimals) are both above 0 gives
an element `image` holding a picture of the shape, with the note
`shape <name> drawn as an image` (`<name>` as before, ruling 5 included). A drawn
shape with a width or height that is not above 0 stays an element `rectangle` with
the note `shape <name> drawn as a rectangle`, as in the third round.

Rules 1 to 8 are unchanged: an image shape whose `image` value is not embedded is
still a rectangle with `image is not embedded`.

### The picture

- The picture shows the cell alone, as the SVG export (10) draws it at scale 1 on a
  transparent background: its outline, fill, and its own label where the SVG export
  draws one. Cells below it, edges and other cells are not in it. Flips are drawn
  into the picture. The turn is not: the picture is drawn as if the cell had no
  `rotation`, and the element carries the `angle`. No shadow is drawn.
- The picture is one SVG document: a root `svg` element in the SVG namespace with
  `width`, `height` and `viewBox` attributes; `width` and `height` are plain numbers
  equal to the element's `width` and `height` (within 0.01), and the `viewBox` has
  that same width and height. It is well-formed XML in UTF-8.
- It stands alone: no `script`, no `foreignObject`, no event attributes (names
  starting with `on`), and no reference that leaves the document. Every `href`,
  `xlink:href` and `url(...)` either starts with `#` and names an `id` of the
  picture, or is a `data:` URL.
- It draws something: at least one of `path`, `rect`, `ellipse`, `circle`, `line`,
  `polyline`, `polygon`, `text` or `image`.
- Its size is at most 2 MB before encoding. A picture that would be larger is not
  written: the shape is then a rectangle with the note
  `shape <name> drawn as a rectangle`.

### The element

- The element's box contains the cell's box (each side within 0.01 or outside it),
  and is no more than 4096 wider or higher than it. It is larger where the picture
  needs room for the stroke or for a label that sits outside the shape. The box is
  the box before turning; `angle` is the cell's `rotation` as for other shapes, and
  the centre of the turn is the centre of the cell's box. When the element's box is
  not centred on the cell's box, `x` and `y` are moved so that the picture, turned
  about the centre of the element's box, lies where the cell's turned picture lies.
- Members as "Images" gives them, with `scale` always `[1, 1]`. `fileId` equals the
  element's `id`. `files` has under that id
  `{"id": <id>, "mimeType": "image/svg+xml", "dataURL":
  "data:image/svg+xml;base64,<the picture in base64 with padding>", "created": 1}`.
- `opacity`, `link`, `seed`, `groupIds`, `frameId` and `locked` as for any shape.
  `strokeColor` and `backgroundColor` are `transparent`; a drawn shape never gets
  `colour not understood`.
- A drawn shape has no bound text and no text element of its own: its label is in
  the picture or is not exported. It never gets `label formatting is not kept`.
  When its label is not empty and the picture does not show it, it gets
  `label of an image is not exported`.
- An edge attached to a drawn shape is clipped at the cell's box, not the element's
  box, and binds to the image element like to any shape.
- A drawn shape with cells below it that give elements is a group as before, with
  its own group id first in its own `groupIds`.

### Notes

For one cell the order of the lines is that of the third round with
`shape <name> drawn as an image` in the place of
`shape <name> drawn as a rectangle`.

### What holds

- The third round's "What holds" holds with drawn shapes counted as image elements.
- The same file and page give the same bytes, pictures included.
- Round trip to Excalidraw (ruling 17) holds for pages with drawn shapes: the second
  export has for each drawn shape an image element with the same `id`, the same box
  within 0.03, the same `angle` within 0.0002 and the same `files` entry, without the
  note `shape <name> drawn as an image` (the cell is by then an image shape).
- Round trip from Excalidraw (ruling 16) is not changed: a scene of Excalidraw's own
  elements never gives a drawn shape.
- Not kept, by design: the label of a drawn shape as text that can be edited, and
  the shape as a shape that can be restyled; an imported picture stays a picture.

### Settled before integration (2026-12-30, fourth round)

These rulings are part of the contract. Where one differs from the text above, the
ruling holds.

1. "Width and height above 0" is the size as the file has it: a negative width or
   height stays a rectangle.
2. Rule 8 asks for no `shape` key, so a cell with any `shape` value that rules 1 to 7
   do not take (`shape=rectangle`, `shape=Ellipse`, an empty value) is a drawn shape.
   An empty name gives `shape  drawn as an image`, with the two spaces.
3. "2 MB" is 2,000,000 bytes. A drawn shape whose label is longer than 2,000,000
   bytes is not drawn at all and is a rectangle. The command's time limit holds for
   such pages as for any other.
4. A drawn shape whose picture would need a box more than 4096 wider or higher than
   the cell's box, or that the SVG export cannot draw, is a rectangle with
   `shape <name> drawn as a rectangle` and everything the third round gives a
   rectangle. From outside this cannot be told for every cell: where a number in the
   cell's style is above 1000 or below -1000, or its label is longer than 100,000
   characters, either answer is right; for every other drawn shape the image is.
5. The sentence about moving `x` and `y` is withdrawn. When the element has an
   `angle` other than 0, its box is centred on the cell's box (grown on both sides as
   needed), so the turn about the centre of the element's box is the cell's turn.
   Without an angle the box need not be centred.
6. The element's box is the picture's area joined with the cell's box. The picture's
   root is written without an XML declaration and without a DOCTYPE.
7. A cell that paints nothing still gives a picture, holding one `rect` over the
   cell's box with no fill and no stroke.
8. The cell's `opacity` is carried by the element and is not in the picture.
   `fillOpacity`, `strokeOpacity` and `textOpacity` stay in the picture.
9. "The label is not empty" means the cell's text as the third round reads it is not
   empty (ruling 8 of the third round); "the picture shows it" means the SVG export
   drew at least one glyph of it. A label of spaces only, or `noLabel=1` with a text,
   gives `label of an image is not exported`.
10. "The cell alone": the cell is drawn on a page of its own at its absolute box,
    with no parent and no cells below it. A live Mermaid block is drawn as the block
    cell itself.
11. Round trip to Excalidraw: the ends, points and boxes of edges attached to a drawn
    shape, and the places of their texts, are not compared (the second export clips
    at the image's larger box). Everything else of ruling 17 holds, with the image's
    box within 0.03.

12. Rules 6 and 7 of "What is exported" are narrowed, as draw.io lets the `shape`
    key win over a token: the token `ellipse` makes an ellipse only when the cell has
    no `shape` key or `shape=ellipse`, and the token `rhombus` a diamond only with no
    `shape` key or `shape=rhombus`. So `ellipse;shape=cloud` (draw.io's own cloud) is
    a drawn shape named `cloud`. Rules 4 and 5 are unchanged.

### Editor

"Export as Excalidraw" writes drawn shapes as images in the same way and shows the
same notes.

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
