//! G2: the outline (09 "Outline (`outline 1`)"), compared byte for byte with
//! what the contract's rules give for documents written here. Every document
//! keeps what is hidden, and every free end of an edge, inside the box of its
//! visible shapes, so the size in the first line does not depend on how
//! edges are routed or on whether hidden elements count.

use super::fixtures::{self as fx, BOX_STYLE, EDGE_STYLE};
use super::{case, ensure, page_path, short, Case, Check, Ctx, Fail};

/// The outline of a page, with at most one final line end removed.
fn read(ctx: &Ctx, what: &str, text: &[u8], page: &str) -> Result<String, Fail> {
    let mut s = ctx.scene(what, text)?;
    let r = s.agent.get(&page_path(&s.doc, page, "outline"));
    ensure!(
        r.status == 200,
        "GET outline answered {} {}",
        r.status,
        short(&r)
    );
    let t = r.text_body();
    Ok(t.strip_suffix('\n').unwrap_or(&t).to_owned())
}

fn same(got: &str, want: &str) -> Check {
    if got == want {
        return Ok(());
    }
    let (g, w): (Vec<&str>, Vec<&str>) = (got.split('\n').collect(), want.split('\n').collect());
    let at = (0..g.len().max(w.len()))
        .find(|i| g.get(*i) != w.get(*i))
        .unwrap_or(0);
    Err(Fail::Mismatch(format!(
        "line {} of the outline is {:?} (expected {:?}); the whole outline: {:?}",
        at + 1,
        g.get(at).unwrap_or(&"(missing)"),
        w.get(at).unwrap_or(&"(nothing)"),
        got
    )))
}

fn one_page(name: &str, cells: &[String]) -> Vec<u8> {
    fx::file(&[fx::page("p1", name, &cells.concat())])
}

fn example(ctx: &Ctx) -> Check {
    let text = one_page(
        "Overview",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "a",
                "Receive order",
                BOX_STYLE,
                "1",
                (40.0, 40.0, 120.0, 60.0),
            ),
            fx::shape("g1", "", "group", "1", (200.0, 40.0, 300.0, 200.0)),
            fx::shape(
                "b",
                "Valid?",
                "rhombus;whiteSpace=wrap;html=1;",
                "g1",
                (20.0, 20.0, 100.0, 80.0),
            ),
            fx::edge("e1", "yes", EDGE_STYLE, "1", Some("a"), Some("b"), ""),
            fx::edge(
                "e2",
                "",
                EDGE_STYLE,
                "1",
                Some("b"),
                None,
                &fx::target_point(410.0, 200.0),
            ),
            fx::layer("notes", Some("Notes"), false),
            fx::shape(
                "n1",
                "Check with<br>finance",
                "shape=note;whiteSpace=wrap;html=1;",
                "notes",
                (300.0, 100.0, 120.0, 80.0),
            ),
        ],
    );
    let want = "outline 1 page p1 \"Overview\" 460x200\n\
layer 1\n\
\x20 shape a \"Receive order\" rect @40,40 120x60\n\
\x20 shape g1 \"\" group @200,40 300x200\n\
\x20   shape b \"Valid?\" rhombus @220,60 100x80\n\
\x20 edge e1 a -> b \"yes\"\n\
\x20 edge e2 b -> (410,200)\n\
layer notes \"Notes\" hidden\n\
\x20 shape n1 \"Check with\\nfinance\" note @300,100 120x80";
    same(&read(ctx, "g2 example", &text, "p1")?, want)
}

fn kinds(ctx: &Ctx) -> Check {
    let at = |i: usize| {
        (
            40.0 + 160.0 * (i % 4) as f64,
            40.0 + 100.0 * (i / 4) as f64,
            120.0,
            60.0,
        )
    };
    let text = one_page(
        "Kinds",
        &[
            fx::layer("1", None, true),
            fx::shape("k1", "one", "ellipse;whiteSpace=wrap;html=1;", "1", at(0)),
            fx::shape(
                "k2",
                "two",
                "shape=cylinder3;whiteSpace=wrap;html=1;boundedLbl=1;",
                "1",
                at(1),
            ),
            fx::shape("k3", "three", "swimlane;startSize=30;", "1", at(2)),
            fx::shape("k4", "four", "text;html=1;align=center;", "1", at(3)),
            fx::shape("k5", "five", "", "1", at(4)),
            fx::shape("k6", "six", "rounded=0;whiteSpace=wrap;", "1", at(5)),
            fx::shape(
                "k7",
                "seven",
                "ellipse;shape=cloud;whiteSpace=wrap;",
                "1",
                at(6),
            ),
            fx::shape("k8", "eight", "whiteSpace=wrap;triangle;", "1", at(7)),
        ],
    );
    let want = "outline 1 page p1 \"Kinds\" 600x160\n\
layer 1\n\
\x20 shape k1 \"one\" ellipse @40,40 120x60\n\
\x20 shape k2 \"two\" cylinder3 @200,40 120x60\n\
\x20 shape k3 \"three\" swimlane @360,40 120x60\n\
\x20 shape k4 \"four\" text @520,40 120x60\n\
\x20 shape k5 \"five\" rect @40,140 120x60\n\
\x20 shape k6 \"six\" rect @200,140 120x60\n\
\x20 shape k7 \"seven\" cloud @360,140 120x60\n\
\x20 shape k8 \"eight\" triangle @520,140 120x60";
    same(&read(ctx, "g2 kinds", &text, "p1")?, want)
}

fn escaping(ctx: &Ctx) -> Check {
    let text = one_page(
        "My \"page\" \\ 1",
        &[
            fx::layer("1", Some("back\\layer"), true),
            fx::shape(
                "q",
                "say \"hi\"",
                "whiteSpace=wrap;",
                "1",
                (40.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "s",
                "back\\slash",
                "whiteSpace=wrap;",
                "1",
                (200.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "n",
                "two\nlines",
                "whiteSpace=wrap;",
                "1",
                (360.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "u",
                "d\u{e9}j\u{e0} vu \u{2713}",
                "whiteSpace=wrap;",
                "1",
                (40.0, 140.0, 120.0, 60.0),
            ),
            fx::shape(
                "m",
                "\\n is not a break",
                "whiteSpace=wrap;",
                "1",
                (200.0, 140.0, 120.0, 60.0),
            ),
            fx::edge(
                "e",
                "a \"quoted\" edge",
                EDGE_STYLE,
                "1",
                Some("q"),
                Some("s"),
                "",
            ),
        ],
    );
    let want = "outline 1 page p1 \"My \\\"page\\\" \\\\ 1\" 440x160\n\
layer 1 \"back\\\\layer\"\n\
\x20 shape q \"say \\\"hi\\\"\" rect @40,40 120x60\n\
\x20 shape s \"back\\\\slash\" rect @200,40 120x60\n\
\x20 shape n \"two\\nlines\" rect @360,40 120x60\n\
\x20 shape u \"d\u{e9}j\u{e0} vu \u{2713}\" rect @40,140 120x60\n\
\x20 shape m \"\\\\n is not a break\" rect @200,140 120x60\n\
\x20 edge e q -> s \"a \\\"quoted\\\" edge\"";
    same(&read(ctx, "g2 escaping", &text, "p1")?, want)
}

fn truncation(ctx: &Ctx) -> Check {
    let text = one_page(
        "Long",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "l250",
                &"x".repeat(250),
                "whiteSpace=wrap;",
                "1",
                (40.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "l200",
                &"y".repeat(200),
                "whiteSpace=wrap;",
                "1",
                (200.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "l201",
                &"z".repeat(201),
                "whiteSpace=wrap;",
                "1",
                (360.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "lu",
                &"\u{e9}".repeat(250),
                "whiteSpace=wrap;",
                "1",
                (520.0, 40.0, 120.0, 60.0),
            ),
        ],
    );
    let want = format!(
        "outline 1 page p1 \"Long\" 600x60\n\
layer 1\n\
\x20 shape l250 \"{}\u{2026}\" rect @40,40 120x60\n\
\x20 shape l200 \"{}\" rect @200,40 120x60\n\
\x20 shape l201 \"{}\u{2026}\" rect @360,40 120x60\n\
\x20 shape lu \"{}\u{2026}\" rect @520,40 120x60",
        "x".repeat(200),
        "y".repeat(200),
        "z".repeat(200),
        "\u{e9}".repeat(200)
    );
    same(&read(ctx, "g2 truncation", &text, "p1")?, &want)
}

fn hidden(ctx: &Ctx) -> Check {
    let text = one_page(
        "Flags",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "frame",
                "",
                "whiteSpace=wrap;",
                "1",
                (0.0, 0.0, 600.0, 300.0),
            ),
            fx::shape_with(
                "h",
                "gone",
                "whiteSpace=wrap;",
                "1",
                (40.0, 40.0, 120.0, 60.0),
                " visible=\"0\"",
            ),
            fx::shape_with(
                "c",
                "folded",
                "swimlane;startSize=30;",
                "1",
                (200.0, 40.0, 120.0, 60.0),
                " collapsed=\"1\"",
            ),
            fx::shape_with(
                "ch",
                "both",
                "swimlane;startSize=30;",
                "1",
                (360.0, 40.0, 120.0, 60.0),
                " collapsed=\"1\" visible=\"0\"",
            ),
            fx::layer("l2", None, false),
            fx::shape(
                "in",
                "inside",
                "whiteSpace=wrap;",
                "l2",
                (40.0, 140.0, 120.0, 60.0),
            ),
            fx::layer("l3", Some("Named"), true),
        ],
    );
    let want = "outline 1 page p1 \"Flags\" 600x300\n\
layer 1\n\
\x20 shape frame \"\" rect @0,0 600x300\n\
\x20 shape h \"gone\" rect @40,40 120x60 hidden\n\
\x20 shape c \"folded\" swimlane @200,40 120x60 collapsed\n\
\x20 shape ch \"both\" swimlane @360,40 120x60 collapsed hidden\n\
layer l2 hidden\n\
\x20 shape in \"inside\" rect @40,140 120x60\n\
layer l3 \"Named\"";
    same(&read(ctx, "g2 hidden", &text, "p1")?, want)
}

fn unconnected(ctx: &Ctx) -> Check {
    let both = format!(
        "{}{}",
        fx::source_point(10.4, 19.6),
        fx::target_point(110.0, 120.0)
    );
    let text = one_page(
        "Ends",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "frame",
                "",
                "whiteSpace=wrap;",
                "1",
                (0.0, 0.0, 500.0, 400.0),
            ),
            fx::shape(
                "a",
                "A",
                "whiteSpace=wrap;",
                "1",
                (40.0, 200.0, 120.0, 60.0),
            ),
            fx::shape("g", "", "group", "1", (200.0, 200.0, 100.0, 100.0)),
            fx::edge("f1", "", EDGE_STYLE, "1", None, None, &both),
            fx::edge("f2", "", EDGE_STYLE, "1", None, None, ""),
            fx::edge("f3", "", EDGE_STYLE, "1", Some("a"), None, ""),
            fx::edge(
                "f4",
                "",
                EDGE_STYLE,
                "g",
                None,
                None,
                &format!(
                    "{}{}",
                    fx::source_point(10.0, 10.0),
                    fx::target_point(50.0, 60.0)
                ),
            ),
        ],
    );
    let want = "outline 1 page p1 \"Ends\" 500x400\n\
layer 1\n\
\x20 shape frame \"\" rect @0,0 500x400\n\
\x20 shape a \"A\" rect @40,200 120x60\n\
\x20 shape g \"\" group @200,200 100x100\n\
\x20   edge f4 (210,210) -> (250,260)\n\
\x20 edge f1 (10,20) -> (110,120)\n\
\x20 edge f2 (?) -> (?)\n\
\x20 edge f3 a -> (?)";
    same(&read(ctx, "g2 ends", &text, "p1")?, want)
}

fn label_cell(ctx: &Ctx) -> Check {
    let text = one_page(
        "Labels",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "frame",
                "",
                "whiteSpace=wrap;",
                "1",
                (0.0, 0.0, 500.0, 200.0),
            ),
            fx::shape("a", "A", "whiteSpace=wrap;", "1", (40.0, 40.0, 120.0, 60.0)),
            fx::shape(
                "b",
                "B",
                "whiteSpace=wrap;",
                "1",
                (300.0, 40.0, 120.0, 60.0),
            ),
            fx::edge("e", "", EDGE_STYLE, "1", Some("a"), Some("b"), ""),
            fx::edge_label("l1", "maybe", "e"),
        ],
    );
    let got = read(ctx, "g2 label cell", &text, "p1")?;
    let lines: Vec<&str> = got.split('\n').collect();
    let head = "outline 1 page p1 \"Labels\" 500x200\n\
layer 1\n\
\x20 shape frame \"\" rect @0,0 500x200\n\
\x20 shape a \"A\" rect @40,40 120x60\n\
\x20 shape b \"B\" rect @300,40 120x60\n\
\x20 edge e a -> b";
    ensure!(
        lines.len() == 7,
        "the outline has {} lines (expected 7): {got:?}",
        lines.len()
    );
    same(&lines[..6].join("\n"), head)?;
    // The label cell's box depends on how the edge is routed: the line is
    // judged up to its position.
    let prefix = "    shape l1 \"maybe\" edgeLabel @";
    let line = lines[6];
    ensure!(
        line.starts_with(prefix),
        "the label cell's line is {line:?} (expected it to start {prefix:?}: a shape line indented under its edge)"
    );
    let rest = &line[prefix.len()..];
    let ok = rest.split_once(' ').is_some_and(|(pos, size)| {
        let ints = |s: &str, sep: char| {
            s.split_once(sep)
                .is_some_and(|(a, b)| a.parse::<i64>().is_ok() && b.parse::<i64>().is_ok())
        };
        ints(pos, ',') && ints(size, 'x')
    });
    ensure!(
        ok,
        "the label cell's line ends {rest:?} (expected `<x>,<y> <w>x<h>` in whole numbers)"
    );
    Ok(())
}

fn quoted_ids(ctx: &Ctx) -> Check {
    let text = one_page(
        "Ids",
        &[
            fx::layer("lay 1", None, true),
            fx::shape(
                "my id",
                "L",
                "whiteSpace=wrap;",
                "lay 1",
                (40.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "n(1)",
                "M",
                "whiteSpace=wrap;",
                "lay 1",
                (300.0, 40.0, 120.0, 60.0),
            ),
            fx::shape(
                "q\"x",
                "N",
                "whiteSpace=wrap;",
                "lay 1",
                (40.0, 140.0, 120.0, 60.0),
            ),
            fx::shape(
                "plain-id_2.x",
                "O",
                "whiteSpace=wrap;",
                "lay 1",
                (300.0, 140.0, 120.0, 60.0),
            ),
            fx::edge(
                "e 1",
                "",
                EDGE_STYLE,
                "lay 1",
                Some("my id"),
                Some("n(1)"),
                "",
            ),
        ],
    );
    let want = "outline 1 page p1 \"Ids\" 380x160\n\
layer \"lay 1\"\n\
\x20 shape \"my id\" \"L\" rect @40,40 120x60\n\
\x20 shape \"n(1)\" \"M\" rect @300,40 120x60\n\
\x20 shape \"q\\\"x\" \"N\" rect @40,140 120x60\n\
\x20 shape plain-id_2.x \"O\" rect @300,140 120x60\n\
\x20 edge \"e 1\" \"my id\" -> \"n(1)\"";
    same(&read(ctx, "g2 ids", &text, "p1")?, want)
}

fn order(ctx: &Ctx) -> Check {
    // In the file `inner` and `deep` come after their later siblings.
    let text = one_page(
        "Order",
        &[
            fx::layer("1", None, true),
            fx::shape(
                "first",
                "1",
                "whiteSpace=wrap;",
                "1",
                (0.0, 0.0, 600.0, 400.0),
            ),
            fx::shape("outer", "", "group", "1", (40.0, 40.0, 300.0, 300.0)),
            fx::shape(
                "last",
                "9",
                "whiteSpace=wrap;",
                "1",
                (400.0, 40.0, 120.0, 60.0),
            ),
            fx::shape("inner", "", "group", "outer", (10.0, 10.0, 200.0, 200.0)),
            fx::shape(
                "sib",
                "s",
                "whiteSpace=wrap;",
                "outer",
                (220.0, 10.0, 60.0, 60.0),
            ),
            fx::shape(
                "deep",
                "d",
                "whiteSpace=wrap;",
                "inner",
                (5.0, 5.0, 50.0, 50.0),
            ),
            fx::layer("top", Some("Top"), true),
            fx::shape(
                "t",
                "t",
                "whiteSpace=wrap;",
                "top",
                (400.0, 140.0, 120.0, 60.0),
            ),
        ],
    );
    let want = "outline 1 page p1 \"Order\" 600x400\n\
layer 1\n\
\x20 shape first \"1\" rect @0,0 600x400\n\
\x20 shape outer \"\" group @40,40 300x300\n\
\x20   shape inner \"\" group @50,50 200x200\n\
\x20     shape deep \"d\" rect @55,55 50x50\n\
\x20   shape sib \"s\" rect @260,50 60x60\n\
\x20 shape last \"9\" rect @400,40 120x60\n\
layer top \"Top\"\n\
\x20 shape t \"t\" rect @400,140 120x60";
    same(&read(ctx, "g2 order", &text, "p1")?, want)
}

fn rounding(ctx: &Ctx) -> Check {
    let text = one_page(
        "Round",
        &[
            fx::layer("1", None, true),
            fx::shape("z", "", "whiteSpace=wrap;", "1", (-50.0, 0.0, 300.0, 200.0)),
            fx::shape(
                "f",
                "frac",
                "whiteSpace=wrap;",
                "1",
                (-20.4, 10.6, 120.3, 59.7),
            ),
        ],
    );
    let want = "outline 1 page p1 \"Round\" 300x200\n\
layer 1\n\
\x20 shape z \"\" rect @-50,0 300x200\n\
\x20 shape f \"frac\" rect @-20,11 120x60";
    same(&read(ctx, "g2 rounding", &text, "p1")?, want)
}

fn empty_page(ctx: &Ctx) -> Check {
    let got = read(ctx, "g2 empty", &fx::basic(), "p3")?;
    same(&got, "outline 1 page p3 \"Empty\" 0x0\nlayer 1")
}

fn transport(ctx: &Ctx) -> Check {
    let mut s = ctx.scene("g2 transport", &fx::basic())?;
    let r = s.agent.get(&page_path(&s.doc, "p1", "outline"));
    ensure!(r.status == 200, "GET outline answered {}", r.status);
    let kind = r
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase()
        .replace(' ', "");
    ensure!(
        kind == "text/plain;charset=utf-8",
        "the outline's Content-Type is {:?} (expected text/plain; charset=utf-8)",
        r.header("content-type")
    );
    ensure!(
        r.header("x-diagrove-state").is_some_and(|s| !s.is_empty()),
        "the outline has no X-Diagrove-State"
    );
    let t = String::from_utf8(r.body.clone())
        .map_err(|_| Fail::Mismatch("the outline is not UTF-8".into()))?;
    ensure!(!t.contains('\r'), "the outline has carriage returns");
    ensure!(
        !t.split('\n').any(|l| l.ends_with(' ')),
        "a line of the outline ends with a space"
    );
    let want = "outline 1 page p1 \"Page-1\" 380x60\n\
layer 1\n\
\x20 shape a \"A\" rect @40,40 120x60\n\
\x20 shape b \"B\" rect @300,40 120x60\n\
\x20 edge e a -> b";
    same(t.strip_suffix('\n').unwrap_or(&t), want)
}

pub fn cases() -> Vec<Case> {
    let c = |area, name: &str, cites, run: fn(&Ctx) -> Check| case("G2", area, name, cites, run);
    vec![
        c("format", "layers, shapes, a group, edges and a hidden layer, as the contract's example", "09 Outline: One line per element", example),
        c("format", "the kind is the style's shape= value, else its first bare token, else rect", "09 Outline: `kind` is the style's `shape=` value", kinds),
        c("format", "strings are quoted with backslash, quote and line break escaped", "09 Outline: Strings are double-quoted with `\\\\`, `\\\"` and `\\n` escaped", escaping),
        c("format", "strings are cut to 200 characters followed by an ellipsis", "09 Outline: cut to 200 characters followed by `…`", truncation),
        c("format", "hidden and collapsed are marked on layers and shapes", "09 Outline: ` hidden` when it is not visible; ` collapsed` and ` hidden` when they apply", hidden),
        c("format", "unconnected ends are points in page coordinates, or (?) without a point", "09 Outline: an end is the terminal's id or `(<x>,<y>)` for an unconnected end", unconnected),
        c("format", "a label cell on an edge is a shape line indented under the edge", "09 Outline: A label cell on an edge is a `shape` line indented under the edge", label_cell),
        c("format", "ids with a space, a quote or a parenthesis are written as quoted strings", "09 Outline: Ids are written bare; an id that contains a space, a quote or a parenthesis", quoted_ids),
        c("order", "layers in paint order, each followed by its descendants depth-first, two spaces per level", "09 Outline: Then the layers in paint order, each followed by its descendants", order),
        c("format", "positions and sizes are bounds rounded to whole numbers, negative ones included", "09 Outline: position and size are `bounds`, rounded to whole numbers", rounding),
        c("format", "an empty page is 0x0 with its layer", "09 Outline: `0x0` for an empty page", empty_page),
        c("format", "text/plain in UTF-8, \\n line ends, no trailing spaces, the state header", "09 Outline: UTF-8, `\\n` line ends, no trailing spaces", transport),
    ]
}
