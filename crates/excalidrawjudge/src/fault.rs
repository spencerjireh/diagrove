//! The seeded faults: each bends one rule of the contract in the stand-in, and the
//! cases of its area must catch it.

pub struct Fault {
    pub name: &'static str,
    /// The area whose cases must catch it.
    pub area: &'static str,
    pub what: &'static str,
}

/// The fault the stand-in runs with.
#[derive(Clone, Copy, Debug, Default)]
pub struct Faulty(pub Option<&'static str>);

impl Faulty {
    pub fn on(&self, name: &str) -> bool {
        self.0 == Some(name)
    }

    pub fn named(name: &str) -> Option<Faulty> {
        all().find(|f| f.name == name).map(|f| Faulty(Some(f.name)))
    }
}

/// Every seeded fault: those of the import, then those of the export.
pub fn all() -> impl Iterator<Item = &'static Fault> {
    FAULTS.iter().chain(crate::xfault::XFAULTS)
}

pub(crate) const fn f(area: &'static str, name: &'static str, what: &'static str) -> Fault {
    Fault { name, area, what }
}

pub const FAULTS: &[Fault] = &[
    // Command
    f(
        "command",
        "stdout-with-o",
        "the file is also printed when -o is given",
    ),
    f(
        "command",
        "stdout-empty-without-o",
        "nothing is printed without -o",
    ),
    f("command", "exit-2-unreadable", "unreadable input exits 2"),
    f("command", "exit-1-with-notes", "a file with notes exits 1"),
    f(
        "command",
        "file-on-failure",
        "an empty output file is left on failure",
    ),
    f(
        "command",
        "stderr-two-lines-on-failure",
        "two lines on standard error on failure",
    ),
    f(
        "command",
        "stderr-empty-on-failure",
        "nothing on standard error on failure",
    ),
    f(
        "command",
        "stdout-on-failure",
        "the error is printed on standard output too",
    ),
    f(
        "command",
        "not-deterministic",
        "the file differs from run to run",
    ),
    f(
        "command",
        "compressed-page",
        "the page is written compressed",
    ),
    f("command", "two-pages", "the file has a second page"),
    f(
        "command",
        "missing-file-exit-0",
        "a missing input file exits 0",
    ),
    f(
        "command",
        "notes-on-stdout",
        "the notes go to standard output",
    ),
    f(
        "command",
        "success-chatter",
        "a summary line on standard error on success",
    ),
    // Input forms
    f(
        "forms",
        "form-by-extension",
        "the form is taken from the file name",
    ),
    f(
        "forms",
        "png-any-text-chunk",
        "the first tEXt chunk is taken whatever its keyword",
    ),
    f(
        "forms",
        "png-last-chunk",
        "the last matching tEXt chunk is taken",
    ),
    f(
        "forms",
        "png-utf8-text",
        "the chunk's text is read as UTF-8",
    ),
    f(
        "forms",
        "png-no-chunk-empty",
        "a PNG without the chunk gives an empty page",
    ),
    f(
        "forms",
        "png-ztxt",
        "a zTXt or iTXt chunk with the keyword is taken",
    ),
    f(
        "forms",
        "svg-v2-utf8",
        "payload version 2 is decoded as UTF-8",
    ),
    f(
        "forms",
        "svg-v1-bytes",
        "payload version 1 is decoded one byte per character",
    ),
    f(
        "forms",
        "svg-no-version-v2",
        "a payload without version comment is read as version 2",
    ),
    f(
        "forms",
        "svg-v3-refused",
        "a payload version other than 1 and 2 is refused",
    ),
    f(
        "forms",
        "svg-no-trim",
        "white space around the payload is not removed",
    ),
    f(
        "forms",
        "svg-last-payload",
        "the last payload-start is taken",
    ),
    f(
        "forms",
        "envelope-encoding-unchecked",
        "any `encoding` is accepted",
    ),
    f(
        "forms",
        "compressed-flag-ignored",
        "`encoded` is always inflated",
    ),
    f("forms", "never-inflated", "`encoded` is never inflated"),
    f(
        "forms",
        "high-char-low-byte",
        "a character above U+00FF in `encoded` is cut to its low byte",
    ),
    f(
        "forms",
        "legacy-envelope-refused",
        "an envelope without `encoded` is refused",
    ),
    f(
        "forms",
        "plain-envelope-accepted",
        "a plain JSON file that is an envelope is opened",
    ),
    f("forms", "type-unchecked", "any scene `type` is accepted"),
    f(
        "forms",
        "clipboard-refused",
        "`excalidraw/clipboard` is refused",
    ),
    f(
        "forms",
        "elements-missing-empty",
        "a scene without `elements` gives an empty page",
    ),
    f(
        "forms",
        "top-array-accepted",
        "a top-level array is taken as the elements",
    ),
    f(
        "forms",
        "depth-unlimited",
        "nesting deeper than 128 is accepted",
    ),
    f("forms", "depth-64", "nesting deeper than 64 is refused"),
    f(
        "forms",
        "bomb-unlimited",
        "decompressed content above 256 MiB is accepted",
    ),
    f(
        "forms",
        "bomb-limit-small",
        "decompressed content above 1 MiB is refused",
    ),
    f(
        "forms",
        "trailing-garbage-accepted",
        "text after the JSON value is ignored",
    ),
    f(
        "forms",
        "invalid-utf8-lossy",
        "invalid UTF-8 is replaced instead of refused",
    ),
    f(
        "forms",
        "truncated-zlib-accepted",
        "a zlib stream cut short gives what was inflated",
    ),
    f(
        "forms",
        "forms-differ",
        "the PNG form writes another host attribute",
    ),
    f(
        "forms",
        "surrogate-refused",
        "a lone surrogate escape makes the scene unreadable",
    ),
    f(
        "forms",
        "surrogate-dropped",
        "a lone surrogate escape is removed",
    ),
    f(
        "forms",
        "png-crc-unchecked",
        "a wrong CRC before or on the scene chunk is accepted",
    ),
    f(
        "forms",
        "png-checks-after-scene",
        "a broken chunk after the scene chunk makes the file unreadable",
    ),
    f(
        "forms",
        "png-needs-iend",
        "a PNG that ends after the scene chunk is unreadable",
    ),
    f(
        "forms",
        "png-needs-ihdr",
        "a PNG without IHDR is unreadable",
    ),
    f(
        "forms",
        "svg-marker-fallback-json",
        "a marker without payload falls back to plain JSON",
    ),
    f(
        "forms",
        "base64-inner-space-refused",
        "white space inside the payload is refused",
    ),
    f(
        "forms",
        "base64-padding-required",
        "a payload without padding is refused",
    ),
    f(
        "forms",
        "base64-urlsafe-accepted",
        "the URL-safe alphabet is accepted",
    ),
    f("forms", "depth-127", "128 levels are unreadable"),
    f("forms", "depth-129", "129 levels are read"),
    // Elements read
    f(
        "elements",
        "no-id-silent",
        "an element without id is dropped without a note",
    ),
    f(
        "elements",
        "no-id-zero-based",
        "the place of an element without id counts from 0",
    ),
    f(
        "elements",
        "no-id-number-accepted",
        "a numeric id is used as an id",
    ),
    f(
        "elements",
        "deleted-noted",
        "a deleted element gets a left-out line",
    ),
    f("elements", "deleted-kept", "isDeleted is ignored"),
    f(
        "elements",
        "deleted-truthy",
        "`isDeleted: 1` counts as deleted",
    ),
    f(
        "elements",
        "duplicate-kept",
        "a duplicate id gives a second cell",
    ),
    f(
        "elements",
        "duplicate-after-deleted",
        "the id of a deleted element counts as used",
    ),
    f(
        "elements",
        "duplicate-silent",
        "a duplicate id is dropped without a note",
    ),
    f(
        "elements",
        "unknown-type-silent",
        "an unknown type is dropped without a note",
    ),
    f(
        "elements",
        "unknown-type-untruncated",
        "the type in the note is not cut to 40 characters",
    ),
    f(
        "elements",
        "unknown-type-missing-word",
        "a missing type is written `undefined`",
    ),
    f(
        "elements",
        "unknown-type-rectangle",
        "an unknown type is drawn as a rectangle",
    ),
    f(
        "elements",
        "stickynote-unknown",
        "stickynote is not a known type",
    ),
    f(
        "elements",
        "magicframe-unknown",
        "magicframe is not a known type",
    ),
    f(
        "elements",
        "default-stroke-black",
        "the default strokeColor is #000000",
    ),
    f(
        "elements",
        "default-fill-style-hachure",
        "the default fillStyle is hachure",
    ),
    f(
        "elements",
        "default-stroke-width-1",
        "the default strokeWidth is 1",
    ),
    f(
        "elements",
        "default-roughness-0",
        "the default roughness is 0",
    ),
    f(
        "elements",
        "default-opacity-0",
        "a wrong-typed opacity is 0",
    ),
    f(
        "elements",
        "default-font-size-16",
        "the default fontSize is 16",
    ),
    f(
        "elements",
        "default-font-family-virgil",
        "the default fontFamily is 1",
    ),
    f(
        "elements",
        "default-end-arrowhead-line",
        "a line's default endArrowhead is `arrow`",
    ),
    f(
        "elements",
        "default-end-arrowhead-none",
        "an arrow's default endArrowhead is null",
    ),
    f(
        "elements",
        "null-arrowhead-default",
        "a JSON null endArrowhead counts as missing",
    ),
    f(
        "elements",
        "wrong-type-number-parsed",
        "a number given as a string is parsed",
    ),
    f("elements", "huge-number-kept", "a number above 1e9 is kept"),
    f(
        "elements",
        "sharpness-ignored",
        "the legacy strokeSharpness is ignored",
    ),
    f(
        "elements",
        "text-no-fallback",
        "a missing `text` does not fall back to `originalText`",
    ),
    f(
        "elements",
        "auto-resize-default-false",
        "the default autoResize is false",
    ),
    f(
        "elements",
        "unknown-type-controls-kept",
        "control characters of an unknown type are written as they are",
    ),
    f(
        "elements",
        "empty-type-empty",
        "an empty type is written as nothing",
    ),
    f(
        "elements",
        "sharpness-over-null",
        "the legacy strokeSharpness counts over a null roundness",
    ),
    f(
        "elements",
        "sharpness-missing-only",
        "the legacy strokeSharpness does not count beside a wrong-typed roundness",
    ),
    // Shapes
    f(
        "shapes",
        "rect-rounded-relative",
        "a rounded rectangle lacks absoluteArcSize",
    ),
    f("shapes", "arc-size-r", "arcSize is r, not 2r"),
    f(
        "shapes",
        "adaptive-always-fixed",
        "roundness type 3 always uses the fixed radius",
    ),
    f(
        "shapes",
        "adaptive-default-16",
        "the fixed radius defaults to 16",
    ),
    f(
        "shapes",
        "adaptive-cutoff-2f",
        "the fixed radius applies from min > 2f",
    ),
    f(
        "shapes",
        "proportional-as-adaptive",
        "roundness type 2 is read as type 3",
    ),
    f(
        "shapes",
        "adaptive-value-any",
        "a negative roundness value is used",
    ),
    f(
        "shapes",
        "rect-rounded-key-missing",
        "a sharp rectangle has no `rounded` key",
    ),
    f(
        "shapes",
        "ellipse-rounded-key",
        "an ellipse has `rounded=0`",
    ),
    f(
        "shapes",
        "ellipse-token-shape",
        "an ellipse is written `shape=ellipse`",
    ),
    f(
        "shapes",
        "diamond-arc-size",
        "a rounded diamond has the arc size keys",
    ),
    f(
        "shapes",
        "diamond-never-rounded",
        "a diamond always has `rounded=0`",
    ),
    f(
        "shapes",
        "diamond-token-missing",
        "a diamond has no `rhombus` token",
    ),
    f(
        "shapes",
        "negative-size-kept",
        "a negative width is written as it is",
    ),
    f(
        "shapes",
        "negative-size-abs-only",
        "a negative size is made positive without moving",
    ),
    f("shapes", "embed-sketch", "an embed has the sketch keys"),
    f("shapes", "embed-no-note", "an embed has no note"),
    f("shapes", "embed-label-empty", "an embed's label is empty"),
    f("shapes", "embed-rounded", "an embed takes its roundness"),
    f("shapes", "arc-no-note", "an ellipse arc has no note"),
    f("shapes", "html-missing", "shapes lack `html=1`"),
    f("shapes", "wrap-missing", "shapes lack `whiteSpace=wrap`"),
    f(
        "shapes",
        "geometry-rounded-whole",
        "geometry is rounded to whole numbers",
    ),
    f(
        "shapes",
        "radius-raw-sizes",
        "the radius uses the sizes before they are made positive",
    ),
    // Style keys
    f(
        "style",
        "colour-case-kept",
        "the case of a hex colour is kept",
    ),
    f("style", "colour-short-kept", "#rgb is not widened"),
    f(
        "style",
        "colour-alpha-kept",
        "the alpha of #rrggbbaa is kept",
    ),
    f("style", "colour-short-alpha-bad", "#rgba is not understood"),
    f(
        "style",
        "transparent-kept",
        "`transparent` is written as it is",
    ),
    f(
        "style",
        "bad-colour-silent",
        "a colour not understood gets no note",
    ),
    f(
        "style",
        "bad-colour-kept",
        "a colour not understood is written as it is",
    ),
    f(
        "style",
        "bad-colour-two-notes",
        "one note per colour not understood",
    ),
    f(
        "style",
        "bad-colour-none",
        "a colour not understood becomes none",
    ),
    f(
        "style",
        "number-three-decimals",
        "numbers keep three decimals",
    ),
    f("style", "number-half-even", "halves are rounded to even"),
    f(
        "style",
        "number-trailing-zeros",
        "numbers are written with two fixed decimals",
    ),
    f("style", "number-truncated", "numbers are cut, not rounded"),
    f(
        "style",
        "fill-style-always",
        "fillStyle is written without a fill",
    ),
    f("style", "fill-style-missing", "fillStyle is never written"),
    f(
        "style",
        "fill-style-other-solid",
        "an unknown fillStyle is solid",
    ),
    f("style", "zigzag-as-hachure", "zigzag is written hachure"),
    f(
        "style",
        "cross-hatch-spelling",
        "cross-hatch is written crosshatch",
    ),
    f("style", "dash-no-fix", "dashed strokes lack fixDash"),
    f(
        "style",
        "dash-pattern-fixed",
        "the dash pattern ignores the stroke width",
    ),
    f(
        "style",
        "dotted-as-dashed",
        "dotted is written with the dashed pattern",
    ),
    f("style", "dash-on-solid", "solid strokes have `dashed=0`"),
    f("style", "jiggle-fixed", "jiggle is always 1"),
    f(
        "style",
        "sketch-off-at-zero",
        "roughness 0 has no sketch keys",
    ),
    f("style", "curve-fitting-missing", "curveFitting is missing"),
    f("style", "opacity-always", "opacity is written at 100"),
    f(
        "style",
        "opacity-unclamped",
        "opacity is not held to 0..100",
    ),
    f(
        "style",
        "opacity-fraction",
        "opacity is written from 0 to 1",
    ),
    f(
        "style",
        "rotation-radians",
        "rotation is written in radians",
    ),
    f(
        "style",
        "rotation-not-wrapped",
        "rotation is not brought into [0, 360)",
    ),
    f("style", "rotation-zero-written", "`rotation=0` is written"),
    f(
        "style",
        "stroke-width-missing",
        "strokeWidth is left out at its default",
    ),
    f(
        "style",
        "unused-colour-noted",
        "a colour not understood in a member the result does not use gives the note",
    ),
    // Text
    f(
        "text",
        "label-noncharacters-kept",
        "U+FFFE and U+FFFF stay in labels",
    ),
    f(
        "text",
        "bound-text-own-cell",
        "a bound text also makes a cell",
    ),
    f(
        "text",
        "bound-text-uses-text",
        "a bound label comes from `text`",
    ),
    f(
        "text",
        "second-text-overwrites",
        "a second text on a container replaces the first",
    ),
    f(
        "text",
        "second-text-dropped",
        "a second text on a container vanishes",
    ),
    f("text", "bound-to-line", "a text binds to a line"),
    f("text", "bound-to-embed", "a text binds to an embed"),
    f(
        "text",
        "bound-later-only",
        "a text binds only to an earlier container",
    ),
    f(
        "text",
        "bound-font-missing",
        "the container lacks fontFamily",
    ),
    f(
        "text",
        "bound-font-size-missing",
        "the container lacks fontSize",
    ),
    f(
        "text",
        "bound-align-missing",
        "a shape container lacks align and verticalAlign",
    ),
    f(
        "text",
        "bound-default-align-left",
        "a bound text's default align is left",
    ),
    f(
        "text",
        "bound-valign-default-top",
        "a bound text's default verticalAlign is top",
    ),
    f(
        "text",
        "arrow-label-align",
        "an arrow with a label has align keys",
    ),
    f(
        "text",
        "arrow-label-background-missing",
        "an arrow label lacks labelBackgroundColor",
    ),
    f(
        "text",
        "arrow-label-background-white",
        "an arrow label ignores the page background",
    ),
    f(
        "text",
        "text-has-stroke",
        "a text shape has its colour as strokeColor",
    ),
    f(
        "text",
        "text-token-missing",
        "a text shape lacks the `text` token",
    ),
    f(
        "text",
        "text-default-align-center",
        "a text shape's default align is center",
    ),
    f(
        "text",
        "text-valign-middle",
        "a text shape's default verticalAlign is middle",
    ),
    f("text", "text-wrap-always", "a text shape always wraps"),
    f("text", "text-wrap-never", "a text shape never wraps"),
    f(
        "text",
        "text-label-original-always",
        "a text shape's label is always originalText",
    ),
    f(
        "text",
        "text-label-text-always",
        "a text shape's label is always `text`",
    ),
    f(
        "text",
        "font-family-number",
        "fontFamily is written as its number",
    ),
    f(
        "text",
        "font-unknown-helvetica",
        "an unknown fontFamily is Helvetica",
    ),
    f(
        "text",
        "font-table-shifted",
        "fontFamily 6 and 7 are swapped",
    ),
    f("text", "font-colour-missing", "fontColor is missing"),
    f(
        "text",
        "label-not-escaped",
        "`&`, `<` and `>` are not escaped in labels",
    ),
    f(
        "text",
        "label-newline-kept",
        "line breaks are kept in labels",
    ),
    f("text", "label-crlf-double", "`\\r\\n` gives two breaks"),
    f("text", "label-cr-dropped", "a lone `\\r` is removed"),
    f(
        "text",
        "label-controls-kept",
        "control characters become spaces in labels",
    ),
    f(
        "text",
        "label-quote-escaped",
        "quotes are written `&quot;` in the label's HTML",
    ),
    f(
        "text",
        "text-opacity-missing",
        "a text shape has no opacity",
    ),
    // Edges
    f(
        "edges",
        "points-not-offset",
        "points are not moved by x and y",
    ),
    f(
        "edges",
        "points-not-turned",
        "points are not turned by the angle",
    ),
    f(
        "edges",
        "points-turned-about-origin",
        "points are turned about x, y",
    ),
    f(
        "edges",
        "points-turned-backwards",
        "points are turned the other way",
    ),
    f("edges", "edge-rotation-key", "an edge has `rotation`"),
    f(
        "edges",
        "single-point-left-out",
        "an edge with one point is left out",
    ),
    f(
        "edges",
        "no-points-empty-edge",
        "an edge without points is written",
    ),
    f(
        "edges",
        "no-points-silent",
        "an edge without points is dropped without a note",
    ),
    f(
        "edges",
        "bad-point-zero",
        "an entry that is not two numbers becomes 0, 0",
    ),
    f(
        "edges",
        "waypoints-include-ends",
        "the ends are among the waypoints",
    ),
    f("edges", "waypoints-dropped", "waypoints are left out"),
    f(
        "edges",
        "ends-swapped",
        "source and target points are swapped",
    ),
    f(
        "edges",
        "curved-two-points",
        "a rounded line with two points is curved",
    ),
    f("edges", "curved-elbowed", "an elbowed arrow is curved"),
    f(
        "edges",
        "curved-sharp",
        "a line without roundness is curved",
    ),
    f(
        "edges",
        "curved-freedraw-missing",
        "a freedraw is never curved",
    ),
    f(
        "edges",
        "freedraw-width-plain",
        "a freedraw's strokeWidth is not scaled",
    ),
    f("edges", "freedraw-sketch", "a freedraw has the sketch keys"),
    f(
        "edges",
        "freedraw-arrowheads-missing",
        "a freedraw lacks the arrow keys",
    ),
    f(
        "edges",
        "line-sketch-missing",
        "a line lacks the sketch keys",
    ),
    f("edges", "edge-rounded-missing", "an edge lacks `rounded=0`"),
    f("edges", "edge-fill-colour", "an edge has fillColor"),
    f("edges", "arrowhead-bar-block", "`bar` is drawn as a block"),
    f("edges", "arrowhead-dot-hollow", "`dot` is not filled"),
    f(
        "edges",
        "arrowhead-outline-filled",
        "outline arrowheads are filled",
    ),
    f(
        "edges",
        "arrowhead-triangle-open",
        "`triangle` is drawn open",
    ),
    f(
        "edges",
        "arrowhead-unknown-none",
        "an unknown arrowhead gives no marker",
    ),
    f(
        "edges",
        "arrowhead-crowfoot-unknown",
        "the crowfoot names are not known",
    ),
    f(
        "edges",
        "arrowhead-er-swapped",
        "zero-or-one and zero-or-many are swapped",
    ),
    f(
        "edges",
        "arrowhead-exactly-one",
        "exactly-one is drawn as one",
    ),
    f(
        "edges",
        "arrowhead-ends-swapped",
        "start and end arrowheads are swapped",
    ),
    f(
        "edges",
        "arrowhead-fill-missing",
        "startFill and endFill are missing",
    ),
    f(
        "edges",
        "binding-ignored",
        "bindings give no source or target",
    ),
    f("edges", "binding-to-edge", "a binding to an edge is kept"),
    f(
        "edges",
        "binding-to-bound-text",
        "a binding to a bound text names its container",
    ),
    f(
        "edges",
        "binding-snaps",
        "a bound end moves to the shape's centre",
    ),
    f(
        "edges",
        "binding-ends-swapped",
        "startBinding gives the target",
    ),
    f(
        "edges",
        "line-binding-ignored",
        "a line's bindings are ignored",
    ),
    f(
        "edges",
        "freedraw-binding",
        "a freedraw's bindings are read",
    ),
    f("edges", "line-fill-no-note", "a filled line has no note"),
    f(
        "edges",
        "arrow-fill-note",
        "an arrow with a background gets the fill note",
    ),
    f(
        "edges",
        "line-fill-two-points",
        "a filled line with two points gets the note",
    ),
    f(
        "edges",
        "huge-point-kept",
        "a points entry above 1e9 is kept",
    ),
    f(
        "edges",
        "point-extra-members-kept",
        "a points entry with three members is kept",
    ),
    f(
        "edges",
        "freedraw-dash-scaled",
        "a freedraw's dash pattern uses the scaled width",
    ),
    f(
        "edges",
        "line-background-unjudged",
        "a line's backgroundColor is not judged as a colour",
    ),
    // Images
    f("images", "image-url-base64-kept", "the URL keeps `;base64`"),
    f("images", "image-mime-any", "any MIME type is accepted"),
    f(
        "images",
        "image-mime-upper",
        "an upper-case MIME type is accepted",
    ),
    f("images", "image-empty-data", "empty data is accepted"),
    f(
        "images",
        "image-data-loose",
        "data with other characters is accepted",
    ),
    f(
        "images",
        "image-missing-empty-cell",
        "an image without data gives an empty cell",
    ),
    f(
        "images",
        "image-missing-wording",
        "the note says `image file missing`",
    ),
    f("images", "image-aspect-missing", "imageAspect is missing"),
    f(
        "images",
        "image-flip-ignored",
        "a negative scale gives no flip",
    ),
    f(
        "images",
        "image-flips-swapped",
        "flipH and flipV are swapped",
    ),
    f("images", "image-crop-no-note", "a crop has no note"),
    f(
        "images",
        "image-crop-applied",
        "a crop changes the geometry",
    ),
    f("images", "image-has-stroke", "an image has strokeColor"),
    f("images", "image-wrap", "an image has `whiteSpace=wrap`"),
    f(
        "images",
        "image-rotation-missing",
        "an image has no rotation",
    ),
    f(
        "images",
        "image-shape-token",
        "an image lacks `shape=image`",
    ),
    // Frames and groups
    f(
        "frames",
        "frame-own-style",
        "a frame takes its own strokeColor",
    ),
    f("frames", "frame-rotated", "a frame takes its angle"),
    f("frames", "frame-opacity", "a frame takes its opacity"),
    f(
        "frames",
        "frame-name-default",
        "a frame without name is labelled `Frame`",
    ),
    f(
        "frames",
        "frame-not-container",
        "a frame lacks `container=1`",
    ),
    f(
        "frames",
        "frame-collapsible",
        "a frame lacks `collapsible=0`",
    ),
    f(
        "frames",
        "frame-label-position",
        "a frame lacks the label position keys",
    ),
    f("frames", "frame-font", "a frame has fontSize 12"),
    f(
        "frames",
        "frame-child-absolute",
        "a frame's children keep absolute geometry",
    ),
    f("frames", "frame-child-not-parented", "frameId is ignored"),
    f("frames", "frame-in-frame", "a frame's own frameId is read"),
    f(
        "frames",
        "frame-id-any",
        "a frameId naming a rectangle parents to it",
    ),
    f("frames", "frame-in-group", "a frame is a group member"),
    f(
        "frames",
        "group-innermost",
        "the first entry of groupIds is kept",
    ),
    f("frames", "group-nested", "inner groups are kept too"),
    f(
        "frames",
        "group-single-kept",
        "a group with one member is kept",
    ),
    f(
        "frames",
        "group-counts-bound-text",
        "bound texts count as members",
    ),
    f(
        "frames",
        "group-box-first-member",
        "the group box is its first member's box",
    ),
    f(
        "frames",
        "group-box-turned",
        "the group box uses the turned boxes of shapes",
    ),
    f(
        "frames",
        "group-box-edge-raw",
        "an edge's box in a group ignores its points",
    ),
    f("frames", "group-connectable", "a group cell is connectable"),
    f(
        "frames",
        "group-style-extra",
        "a group cell's style has more than `group`",
    ),
    f("frames", "group-has-id", "a group cell has an excalidrawId"),
    f(
        "frames",
        "group-parent-layer",
        "a group cell is never inside a frame",
    ),
    f(
        "frames",
        "group-member-frame-parent",
        "a group member in a frame is parented to the frame",
    ),
    f(
        "frames",
        "group-frame-last-member",
        "a group's frame comes from its last member",
    ),
    f(
        "frames",
        "member-geometry-absolute",
        "group members keep absolute geometry",
    ),
    f(
        "frames",
        "edge-in-frame-absolute",
        "an edge in a frame keeps absolute points",
    ),
    // Order, IDs, attributes, page
    f(
        "order",
        "order-kind-first",
        "shapes are written before edges",
    ),
    f(
        "order",
        "order-frame-own-place",
        "a frame's place is its own position",
    ),
    f(
        "order",
        "order-group-last-member",
        "a group's place is its last member's",
    ),
    f(
        "order",
        "order-children-after-all",
        "children are written after all top-level cells",
    ),
    f("order", "order-reversed", "siblings are written last first"),
    f("order", "ids-from-zero", "IDs start at x0"),
    f("order", "ids-prefix", "IDs are written e1, e2"),
    f(
        "order",
        "ids-elements-first",
        "group cells are numbered after the elements",
    ),
    f("order", "seed-missing", "excalidrawSeed is missing"),
    f(
        "order",
        "seed-any-number",
        "a seed that is not an integer is written",
    ),
    f(
        "order",
        "seed-after-link",
        "excalidrawSeed is written after link",
    ),
    f("order", "link-any", "any string link is written"),
    f("order", "link-missing", "link is missing"),
    f(
        "order",
        "link-mailto-missing",
        "a mailto link is not written",
    ),
    f("order", "page-name", "the page is named `Page 1`"),
    f(
        "order",
        "background-missing",
        "the page background is missing",
    ),
    f(
        "order",
        "background-transparent",
        "a transparent background is written",
    ),
    f(
        "order",
        "background-raw",
        "the page background is not normalised",
    ),
    f("order", "plain-cells", "cells are not wrapped in `object`"),
    f("order", "layer-missing", "the layer cell is missing"),
    f(
        "order",
        "id-attribute-name",
        "the id attribute is written `excalidrawid`",
    ),
    f(
        "order",
        "seed-float-refused",
        "a whole seed written with a fraction part is refused",
    ),
    f("order", "seed-1e9-rule", "a seed above 1e9 is dropped"),
    f(
        "order",
        "seed-2-53-dropped",
        "a seed of exactly 2^53 in size is dropped",
    ),
    f(
        "order",
        "seed-above-2-53-kept",
        "a seed above 2^53 in size is kept",
    ),
    f(
        "order",
        "id-controls-kept",
        "control characters stay in excalidrawId",
    ),
    f(
        "order",
        "link-controls-kept",
        "control characters stay in link",
    ),
    // Notes
    f(
        "notes",
        "notes-kind-order",
        "left-out lines come before approximated ones",
    ),
    f(
        "notes",
        "notes-inner-order",
        "`colour not understood` comes first for an element",
    ),
    f(
        "notes",
        "notes-reversed",
        "the notes are in reverse scene order",
    ),
    f(
        "notes",
        "note-wording-left-out",
        "left-out lines start with `skipped`",
    ),
    f(
        "notes",
        "note-wording-approximated",
        "approximated lines start with `approximate`",
    ),
    f(
        "notes",
        "note-id-controls-kept",
        "control characters of an id are written as spaces",
    ),
    f("notes", "note-id-quoted", "the id is written in quotes"),
    f(
        "notes",
        "left-out-also-approximated",
        "a left-out element keeps its other notes",
    ),
    f(
        "notes",
        "note-colour-spelling",
        "the note says `color not understood`",
    ),
    f(
        "notes",
        "note-arc-wording",
        "the arc note says `drawn as an ellipse`",
    ),
    f(
        "notes",
        "note-crop-wording",
        "the crop note says `image crop not kept`",
    ),
    f(
        "notes",
        "note-fill-wording",
        "the fill note says `line fill is not kept`",
    ),
    f(
        "notes",
        "note-embed-wording",
        "the embed note says `embed drawn as a box`",
    ),
    f(
        "notes",
        "note-no-points-wording",
        "the note says `no point`",
    ),
    f(
        "notes",
        "note-colon-missing",
        "the colon after the id is missing",
    ),
    f(
        "notes",
        "notes-deduplicated",
        "equal reasons are written once for the whole scene",
    ),
    // What holds
    f(
        "holds",
        "holds-vanish",
        "an image without data vanishes without a line",
    ),
    f(
        "holds",
        "holds-twice",
        "a duplicate id gets two left-out lines",
    ),
    f(
        "holds",
        "holds-cell-and-line",
        "an edge with one point gets a cell and a left-out line",
    ),
    f(
        "holds",
        "holds-xml-raw",
        "`<` in a label is not escaped in the XML",
    ),
    f(
        "holds",
        "holds-bad-parent",
        "group members name a parent that does not exist",
    ),
    f("holds", "holds-duplicate-cell-id", "two cells share an ID"),
    f(
        "holds",
        "holds-dangling-source",
        "an edge's source names no cell",
    ),
    // Robustness
    f(
        "robust",
        "robust-abort-deep",
        "deep nesting ends the process with a signal",
    ),
    f("robust", "robust-exit-101-utf8", "invalid UTF-8 exits 101"),
    f(
        "robust",
        "robust-hang-zlib",
        "a broken zlib stream never returns",
    ),
    f(
        "robust",
        "robust-abort-png",
        "a PNG chunk longer than the file ends the process with a signal",
    ),
    f(
        "robust",
        "robust-exit-0-garbage",
        "invalid JSON exits 0 with nothing written",
    ),
    f(
        "robust",
        "robust-flood",
        "a broken base64 payload prints many lines",
    ),
    f(
        "robust",
        "robust-slow-long-array",
        "a very long array never returns",
    ),
    f(
        "robust",
        "robust-exit-3-exponent",
        "a number with a huge exponent exits 3",
    ),
    f(
        "robust",
        "robust-abort-surrogate",
        "a lone surrogate escape ends the process with a signal",
    ),
    f(
        "robust",
        "robust-stdout-on-error",
        "the error of a truncated input goes to standard output",
    ),
    f(
        "robust",
        "robust-file-on-error",
        "a partial file is left when the input is cut short",
    ),
    f(
        "robust",
        "robust-abort-nul",
        "a NUL byte ends the process with a signal",
    ),
];
