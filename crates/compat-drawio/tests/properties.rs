//! Property tests: documents built in memory, generated hostile files, and edits.

mod common;

use common::{check_round_trip, deflate, ENCODINGS, LAYOUTS};
use diagrove_compat_drawio::{export, export_with, import_str, ExportOptions};
use diagrove_geom::Point;
use diagrove_model::{Document, Element, ElementKind, Geometry, Page, PageSettings};
use diagrove_style::Style;
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Model helpers. Everything that depends on the shape of `diagrove_model` in this
// file is in this section.

/// The document's data without the source text kept for export, as text that can be
/// compared. The root ID is left out: import derives it from the cells.
fn snapshot(doc: &Document) -> String {
    let own = |bag: &[(String, String)]| -> Vec<(String, String)> {
        bag.iter()
            .filter(|(k, _)| !k.starts_with('#'))
            .cloned()
            .collect()
    };
    let mut out = format!("{:?}\n", own(&doc.passthrough));
    for page in &doc.pages {
        out += &format!(
            "page {:?} {:?} {:?} {:?}\n",
            page.id,
            page.name,
            page.settings,
            own(&page.passthrough)
        );
        for e in page.elements() {
            let wrapper = source_text(e, "#wrapper").to_owned();
            let mut e = e.clone();
            e.passthrough = own(&e.passthrough);
            out += &format!("  {e:?} wrapper {wrapper:?}\n");
        }
    }
    out
}

fn rebuild(page: &Page, elements: Vec<Element>) -> Page {
    let mut out = Page::new(page.id.clone(), page.name.clone());
    out.settings = page.settings.clone();
    out.passthrough = page.passthrough.clone();
    out.root = page.root.clone();
    for e in elements {
        assert!(out.push(e), "duplicate id in a test document");
    }
    out
}

fn source_text<'a>(e: &'a Element, key: &str) -> &'a str {
    e.passthrough
        .iter()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// Case count: `PROPTEST_CASES` when set, for long local runs.
fn cases(default: u32) -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

// ---------------------------------------------------------------------------
// Documents built in memory.

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "a", "Z", "0", " ", "  ", "&", "<", ">", "\"", "'", "\n", "\t", "\r", "\r\n", "&amp;",
            "&#10;", "é", "日本", "😀", ";", "=", "%", "<b>x</b>", "\u{a0}", "]]>", "<!--",
        ]),
        0..6,
    )
    .prop_map(|v| v.concat())
}

fn finite() -> impl Strategy<Value = f64> {
    prop_oneof![
        (-2000i32..2000).prop_map(f64::from),
        (-4000i32..4000).prop_map(|v| f64::from(v) / 8.0),
        prop::num::f64::NORMAL,
        Just(-0.0),
    ]
}

fn point() -> impl Strategy<Value = Point> {
    (finite(), finite()).prop_map(|(x, y)| Point::new(x, y))
}

fn geometry() -> impl Strategy<Value = Geometry> {
    (
        (finite(), finite(), finite(), finite(), any::<bool>()),
        prop::option::of(point()),
        prop::option::of(point()),
        prop::option::of(point()),
        prop::collection::vec(point(), 0..4),
        prop::option::of((finite(), finite(), finite(), finite())),
    )
        .prop_map(
            |(
                (x, y, width, height, relative),
                offset,
                source_point,
                target_point,
                points,
                alternate,
            )| {
                Geometry {
                    x,
                    y,
                    width,
                    height,
                    relative,
                    offset,
                    source_point,
                    target_point,
                    points,
                    alternate_bounds: alternate
                        .map(|(x, y, w, h)| diagrove_geom::Rect::new(x, y, w, h)),
                }
            },
        )
}

fn attrs(pool: &'static [&'static str]) -> impl Strategy<Value = Vec<(String, String)>> {
    (
        prop::sample::subsequence(pool, 0..=pool.len()),
        prop::collection::vec(text(), pool.len()),
    )
        .prop_map(|(names, values)| {
            names
                .into_iter()
                .zip(values)
                .map(|(n, v)| (n.to_owned(), v))
                .collect()
        })
}

fn element() -> impl Strategy<Value = Element> {
    (
        (
            prop::option::of(text()),
            prop::sample::select(vec![
                ElementKind::Structural,
                ElementKind::Shape,
                ElementKind::Edge,
            ]),
            text(),
            text(),
            prop::option::of(geometry()),
        ),
        (
            prop::option::of(text()),
            prop::option::of(text()),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        ),
        prop::option::of((
            prop::sample::select(vec!["object", "UserObject"]),
            attrs(&[
                "link",
                "tooltip",
                "placeholders",
                "name",
                "k-1",
                "Label",
                "ID",
            ]),
        )),
        attrs(&["foo", "data-a", "tags", "Value", "x.y"]),
    )
        .prop_map(
            |(
                (parent, kind, label, style, geometry),
                (source, target, visible, connectable, collapsed),
                wrapper,
                mut passthrough,
            )| {
                let mut metadata = Vec::new();
                if let Some((name, meta)) = wrapper {
                    passthrough.push(("#wrapper".to_owned(), name.to_owned()));
                    metadata = meta;
                }
                Element {
                    id: String::new(),
                    parent,
                    kind,
                    label,
                    style: Style::parse(&style),
                    geometry,
                    source,
                    target,
                    visible,
                    connectable,
                    collapsed,
                    metadata,
                    passthrough,
                }
            },
        )
}

fn page() -> impl Strategy<Value = Page> {
    (
        (text(), text()),
        (
            prop::option::of(finite()),
            prop::option::of(finite()),
            prop::option::of(text()),
            any::<bool>(),
            any::<bool>(),
            any::<bool>(),
        ),
        attrs(&[
            "dx",
            "dy",
            "gridSize",
            "guides",
            "page",
            "pageScale",
            "extra",
        ]),
        prop::collection::vec((element(), text()), 0..6),
    )
        .prop_map(
            |(
                (id, name),
                (page_width, page_height, background, grid, shadow, math),
                pass,
                cells,
            )| {
                let mut page = Page::new(id, name);
                page.settings = PageSettings {
                    page_width,
                    page_height,
                    background,
                    grid,
                    shadow,
                    math,
                };
                page.passthrough = pass;
                for (i, (mut e, id)) in cells.into_iter().enumerate() {
                    e.id = format!("{i}{id}");
                    page.push(e);
                }
                page
            },
        )
}

fn document() -> impl Strategy<Value = Document> {
    (
        attrs(&["host", "agent", "version", "etag", "modified", "x-a"]),
        prop::collection::vec(page(), 0..4),
    )
        .prop_map(|(passthrough, pages)| Document { pages, passthrough })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(300)))]

    /// A document with no source text exports to a file that imports to the same
    /// document, under every option, and exporting that import changes nothing.
    #[test]
    fn built_documents_survive_export_and_import(doc in document()) {
        let before = snapshot(&doc);
        for pages in ENCODINGS {
            for layout in LAYOUTS {
                let options = ExportOptions { pages, layout };
                let out = export_with(&doc, &options);
                let back = import_str(&out).map_err(|e| TestCaseError::fail(format!("{e}\n{out}")))?;
                prop_assert!(back.warnings.is_empty(), "{:?}\n{}", back.warnings, out);
                prop_assert_eq!(&before, &snapshot(&back.document), "{}", out);
                prop_assert_eq!(&export_with(&back.document, &options), &out);
            }
        }
        // The default export of the import is also a fixed point across options.
        let out = export(&doc);
        check_round_trip(&out).map_err(TestCaseError::fail)?;
    }
}

// ---------------------------------------------------------------------------
// Generated hostile files.

/// Deterministic choices drawn from a byte string, so proptest can shrink them.
struct Gen<'a> {
    data: &'a [u8],
    at: usize,
}

impl Gen<'_> {
    fn byte(&mut self) -> u8 {
        let b = self.data.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        b
    }
    fn below(&mut self, n: usize) -> usize {
        usize::from(self.byte()) % n.max(1)
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 1
    }
    fn pick<'s>(&mut self, items: &[&'s str]) -> &'s str {
        items[self.below(items.len())]
    }
    fn ws(&mut self) -> &'static str {
        self.pick(&["", "", "", " ", "\n", "\n    ", "\t", "\r\n  "])
    }
    fn misc(&mut self) -> &'static str {
        self.pick(&[
            "",
            "",
            "",
            "",
            "<!-- c -->",
            "<?pi d?>",
            "<!---->",
            "<!-- <mxCell id=\"x\"/> -->",
            "<?mx a=\"1\"?>",
        ])
    }
    fn value(&mut self) -> String {
        let n = self.below(6);
        (0..n)
            .map(|_| {
                self.pick(&[
                    "a", "Z", "0", " ", "  ", "&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&#10;",
                    "&#xA;", "&#9;", "&#13;", "é", "日", "😀", ">", "\n", "\t", "\r\n", ";", "=",
                    "%3C", "&amp;lt;", "html=1;", "&#x26;", "1", "-1.50", "1e3",
                ])
            })
            .collect()
    }
    fn attr(&mut self, name: &str, value: &str) -> String {
        let sep = self.pick(&[" ", " ", "  ", "\n ", "\t"]);
        let eq = self.pick(&["=", "=", " = ", "= "]);
        if value.contains('\'') || self.chance(3) {
            format!("{sep}{name}{eq}\"{}\"", value.replace('"', "&quot;"))
        } else {
            format!("{sep}{name}{eq}'{value}'")
        }
    }
    /// Attributes drawn from `pool` in a shuffled order, each present with some chance.
    fn attrs(&mut self, pool: &[(&str, &[&str])]) -> String {
        let mut order: Vec<usize> = (0..pool.len()).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, self.below(i + 1));
        }
        let mut out = String::new();
        for i in order {
            let (name, values) = pool[i];
            if self.chance(2) {
                continue;
            }
            let value = if values.is_empty() {
                self.value()
            } else {
                self.pick(values).to_owned()
            };
            out += &self.attr(name, &value);
        }
        out
    }
    fn element(&mut self, name: &str, attrs: &str, body: &str) -> String {
        if body.is_empty() && self.chance(2) {
            format!("<{name}{attrs}{}/>", self.pick(&["", " "]))
        } else {
            format!(
                "<{name}{attrs}>{body}</{name}{}>",
                self.pick(&["", "", " "])
            )
        }
    }
    fn point(&mut self, role: &[&str]) -> String {
        let attrs = self.attrs(&[("x", NUMBERS), ("y", NUMBERS), ("as", role), ("z", &["1"])]);
        self.element("mxPoint", &attrs, "")
    }
    fn geometry(&mut self) -> String {
        let attrs = self.attrs(&[
            ("x", NUMBERS),
            ("y", NUMBERS),
            ("width", NUMBERS),
            ("height", NUMBERS),
            ("relative", &["1", "0", "true"]),
            ("as", &["geometry", "geometry", "other"]),
        ]);
        let mut body = String::new();
        for _ in 0..self.below(4) {
            body += self.ws();
            body += &match self.below(5) {
                0 => self.point(&["sourcePoint", "targetPoint", "offset", "x"]),
                1 => {
                    let mut pts = String::new();
                    for _ in 0..self.below(4) {
                        pts += &self.point(&["p"]);
                        pts += self.ws();
                    }
                    let a = self.attrs(&[("as", &["points", "points", "other"])]);
                    self.element("Array", &a, &pts)
                }
                2 => "<mxRectangle x=\"1\" width=\"3\" height=\"4\" as=\"alternateBounds\"/>"
                    .to_owned(),
                3 => self.misc().to_owned(),
                _ => self.point(&["sourcePoint", "targetPoint"]),
            };
        }
        self.element("mxGeometry", &attrs, &body)
    }
    fn cell(&mut self, id: Option<&str>, tame: bool) -> String {
        let mut attrs = id.map(|i| self.attr("id", i)).unwrap_or_default();
        attrs += &self.attrs(&[
            ("value", &[]),
            ("style", &[]),
            ("vertex", &["1", "1", "0", "true"]),
            ("edge", &["1", "0"]),
            ("parent", &["0", "1", "1", "c2", "", "nowhere"]),
            ("source", &["c1", "c2", ""]),
            ("target", &["c3", "nowhere"]),
            ("connectable", &["0", "1", "false"]),
            ("visible", &["0", "1"]),
            ("collapsed", &["1", "0"]),
            ("foo", &[]),
            ("x:bar", &[]),
            ("Value", &[]),
        ]);
        let mut body = String::new();
        for _ in 0..self.below(3) {
            body += self.ws();
            body += &match self.below(if tame { 3 } else { 5 }) {
                0 | 1 => self.geometry(),
                2 => self.misc().to_owned(),
                3 => "<x:other a='1'>t</x:other>".to_owned(),
                _ => "text &amp; <![CDATA[<c>]]>".to_owned(),
            };
        }
        self.element("mxCell", &attrs, &body)
    }
    /// One child of `<root>`.
    fn item(&mut self, n: usize, tame: bool) -> String {
        let id = format!("c{n}{}", self.pick(&["", "", " ", "&#10;", "é", "-x"]));
        match self.below(if tame { 4 } else { 9 }) {
            0 | 1 => self.cell(Some(&id), tame),
            2 | 3 => {
                let name = self.pick(&["UserObject", "object"]);
                let inner_id = self.chance(4);
                let mut attrs = self.attrs(&[
                    ("label", &[]),
                    ("link", &[]),
                    ("placeholders", &["1"]),
                    ("tooltip", &[]),
                    ("x:k", &[]),
                ]);
                if !inner_id || self.chance(2) {
                    attrs += &self.attr("id", &id);
                }
                let cell = self.cell(inner_id.then_some(id.as_str()), tame);
                let body = format!("{}{cell}{}", self.ws(), self.ws());
                self.element(name, &attrs, &body)
            }
            4 => self.cell(None, tame),
            5 => self.cell(Some("c0"), tame),
            6 => "<object id=\"w\" label=\"no cell\"/>".to_owned(),
            7 => "<object label=\"nested\"><UserObject id=\"n\"><mxCell/></UserObject></object>"
                .to_owned(),
            _ => "<stranger id=\"s\"><mxCell id=\"inside\"/></stranger>".to_owned(),
        }
    }
    fn model(&mut self, tame: bool) -> String {
        let attrs = " xmlns:x=\"urn:x\"".to_owned()
            + &self.attrs(&[
                ("dx", NUMBERS),
                ("grid", &["1", "0"]),
                ("gridSize", &["10", "5", "x"]),
                ("pageWidth", NUMBERS),
                ("pageHeight", NUMBERS),
                ("background", &["#ffffff", "none", ""]),
                ("math", &["1", "0"]),
                ("shadow", &["1", "0"]),
                ("x:m", &[]),
                ("page", &["1"]),
            ]);
        let mut cells = String::new();
        for n in 0..self.below(7) {
            cells += self.ws();
            cells += self.misc();
            cells += &self.item(n, tame);
        }
        cells += self.ws();
        let root_attrs = self.attrs(&[("x:r", &["1"])]);
        let mut body = format!("{}{}", self.ws(), self.misc());
        if tame || !self.chance(8) {
            body += &self.element("root", &root_attrs, &cells);
        }
        body += self.ws();
        if !tame && self.chance(6) {
            body += "<extra/>";
        }
        self.element("mxGraphModel", &attrs, &body)
    }
    fn file(&mut self, tame: bool) -> String {
        let mut out = String::new();
        if self.chance(3) {
            out += "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
        }
        out += self.misc();
        if !tame && self.chance(8) {
            out += &self.model(tame);
            return out;
        }
        let attrs = self.attrs(&[
            ("host", &["app.diagrams.net", "Electron"]),
            ("agent", &[]),
            ("version", &["24.7.17"]),
            ("etag", &[]),
            ("compressed", &["true", "false"]),
            ("pages", &["2"]),
        ]);
        let mut body = String::new();
        for n in 0..self.below(4) {
            body += self.ws();
            body += self.misc();
            let names: &[&str] = &["Page-1", "Page-2", "A &amp; B", ""];
            let d = self.attrs(&[("id", &["p", "", "x y"]), ("name", names), ("other", &[])]);
            let model = self.model(tame);
            let content = match self.below(if tame { 2 } else { 6 }) {
                0 => format!("{}{model}{}", self.ws(), self.ws()),
                1 => format!("{}{}{}", self.ws(), deflate(&model), self.ws()),
                2 => format!(
                    "{}{}",
                    self.misc(),
                    deflate(&format!("<!-- i -->{model}<?p?>"))
                ),
                3 => String::new(),
                4 => format!("{}{model}{}", self.misc(), self.misc()),
                _ => format!("{}{}", self.ws(), self.misc()),
            };
            let _ = n;
            body += &self.element("diagram", &d, &content);
        }
        body += self.ws();
        out += &self.element("mxfile", &attrs, &body);
        out += self.ws();
        out += self.misc();
        out
    }
}

const NUMBERS: &[&str] = &[
    "0", "10", "10.0", "1e1", "-5", " 3 ", "abc", "", "0.1", "-0", "827", "1.5e-7", "Infinity",
    "+4",
];

fn generated_file(tame: bool) -> impl Strategy<Value = String> {
    prop::collection::vec(any::<u8>(), 0..600).prop_map(move |data| {
        let text = Gen { data: &data, at: 0 }.file(tame);
        assert!(
            roxmltree::Document::parse(&text).is_ok(),
            "generator made invalid XML: {text}"
        );
        text
    })
}

// ---------------------------------------------------------------------------
// Edits.

fn edit(e: &mut Element, kind: u8, n: usize) {
    match kind % 14 {
        0 => e.label = format!("new <label> & \"{n}\"\n"),
        1 => e.style = Style::parse("ellipse;fillColor=#ff0000;"),
        2 => e.style.set("rounded", "1"),
        3 => {
            let mut g = e.geometry.clone().unwrap_or_default();
            g.x += 7.5;
            g.width = 33.0;
            e.geometry = Some(g);
        }
        4 => {
            let mut g = e.geometry.clone().unwrap_or_default();
            g.points = vec![Point::new(1.0, 2.0), Point::new(0.0, -3.25)];
            g.source_point = Some(Point::new(5.0, 0.0));
            g.target_point = None;
            g.relative = !g.relative;
            e.geometry = Some(g);
        }
        5 => e.geometry = None,
        6 => e.parent = Some("elsewhere".to_owned()),
        7 => {
            e.source = None;
            e.target = Some("t".to_owned());
        }
        8 => {
            e.visible = !e.visible;
            e.connectable = !e.connectable;
            e.collapsed = !e.collapsed;
        }
        9 => {
            e.kind = match e.kind {
                ElementKind::Structural => ElementKind::Shape,
                ElementKind::Shape => ElementKind::Edge,
                ElementKind::Edge => ElementKind::Structural,
            }
        }
        10 => {
            e.metadata.retain(|(k, _)| k != "added");
            e.metadata.push(("added".to_owned(), "v&\"".to_owned()));
            if !e.passthrough.iter().any(|(k, _)| k == "#wrapper") {
                e.passthrough
                    .push(("#wrapper".to_owned(), "object".to_owned()));
            }
        }
        11 => {
            e.metadata.clear();
            e.passthrough.retain(|(k, _)| k != "#wrapper");
        }
        12 => {
            e.passthrough.retain(|(k, _)| k.starts_with('#'));
            e.passthrough.push(("fresh".to_owned(), "1".to_owned()));
        }
        _ => e.id = format!("renamed-{n}"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(400)))]

    #[test]
    fn hostile_files_round_trip(text in generated_file(false)) {
        check_round_trip(&text).map_err(|e| TestCaseError::fail(format!("{e}\n--- input\n{text}")))?;
    }

    /// Damaged files: whatever still imports must round-trip, and the importer's
    /// two XML readers must agree on what is well-formed.
    #[test]
    fn damaged_files_import_cleanly_or_not_at_all(
        text in generated_file(false),
        cuts in prop::collection::vec((any::<u16>(), any::<u8>(), 0usize..4), 1..4),
    ) {
        let mut bytes = text.into_bytes();
        for (at, byte, op) in cuts {
            if bytes.is_empty() {
                break;
            }
            let at = usize::from(at) % bytes.len();
            match op {
                0 => { bytes.remove(at); }
                1 => bytes.insert(at, byte),
                2 => bytes[at] = byte,
                _ => {
                    let other = usize::from(byte) % bytes.len();
                    bytes.swap(at, other);
                }
            }
        }
        let Ok(text) = String::from_utf8(bytes) else { return Ok(()); };
        match import_str(&text) {
            Ok(_) => check_round_trip(&text)
                .map_err(|e| TestCaseError::fail(format!("{e}\n--- input\n{text}")))?,
            Err(e) => prop_assert!(
                !matches!(e, diagrove_compat_drawio::ImportError::Tokens),
                "valid XML was not tokenized: {}", text
            ),
        }
    }

    /// Editing cells changes exactly those cells: the export re-imports to the
    /// edited document, and every untouched cell is written from its source text.
    #[test]
    fn edits_reach_the_file_and_nothing_else_changes(
        text in generated_file(true),
        edits in prop::collection::vec((any::<u8>(), any::<u8>()), 1..4),
        page_edit in any::<u8>(),
    ) {
        let import = import_str(&text).unwrap();
        prop_assume!(import.warnings.is_empty());
        let mut doc = import.document;
        let mut touched = Vec::new();
        for (pi, page) in doc.pages.iter_mut().enumerate() {
            let mut elements = page.elements().to_vec();
            for (n, (which, kind)) in edits.iter().enumerate() {
                if elements.is_empty() {
                    break;
                }
                let at = usize::from(*which) % elements.len();
                edit(&mut elements[at], *kind, n);
                touched.push((pi, at));
            }
            match page_edit % 6 {
                0 => page.name = "Renamed <&>".to_owned(),
                1 => page.settings.grid = !page.settings.grid,
                2 => page.settings.page_width = Some(1234.5),
                3 => page.settings.background = None,
                4 => page.passthrough.push(("added".to_owned(), "1".to_owned())),
                _ => page.id = "new-id".to_owned(),
            }
            *page = rebuild(page, elements);
        }
        if page_edit % 3 == 0 {
            doc.passthrough.retain(|(k, _)| k.starts_with('#'));
            doc.passthrough.push(("host".to_owned(), "diagrove".to_owned()));
        }

        let out = export(&doc);
        let back = import_str(&out).map_err(|e| TestCaseError::fail(format!("{e}\n{out}")))?;
        prop_assert_eq!(snapshot(&doc), snapshot(&back.document), "\n--- input\n{}\n--- output\n{}", text, out);
        for (pi, (old, new)) in doc.pages.iter().zip(&back.document.pages).enumerate() {
            for (at, (a, b)) in old.elements().iter().zip(new.elements()).enumerate() {
                prop_assert_eq!(source_text(a, "#lead"), source_text(b, "#lead"));
                if !touched.contains(&(pi, at)) {
                    prop_assert_eq!(source_text(a, "#raw"), source_text(b, "#raw"));
                }
            }
        }
        prop_assert_eq!(export(&back.document), out);
    }

    /// Removing, adding and reordering cells.
    #[test]
    fn structural_edits(text in generated_file(true), which in any::<u8>(), op in 0u8..3) {
        let import = import_str(&text).unwrap();
        prop_assume!(import.warnings.is_empty());
        let mut doc = import.document;
        for page in &mut doc.pages {
            let mut elements = page.elements().to_vec();
            let at = usize::from(which) % (elements.len() + 1);
            match op {
                0 if at < elements.len() => {
                    elements.remove(at);
                }
                1 => elements.insert(at, Element {
                    id: "brand-new".to_owned(),
                    parent: Some("1".to_owned()),
                    kind: ElementKind::Shape,
                    label: "New".to_owned(),
                    style: Style::parse("rounded=1;html=1;"),
                    geometry: Some(Geometry { x: 1.0, y: 2.0, width: 30.0, height: 40.0, ..Geometry::default() }),
                    source: None,
                    target: None,
                    visible: true,
                    connectable: true,
                    collapsed: false,
                    metadata: Vec::new(),
                    passthrough: Vec::new(),
                }),
                _ => elements.reverse(),
            }
            *page = rebuild(page, elements);
        }
        doc.pages.push(Page::new("added".to_owned(), "Added".to_owned()));
        let out = export(&doc);
        let back = import_str(&out).map_err(|e| TestCaseError::fail(format!("{e}\n{out}")))?;
        prop_assert_eq!(snapshot(&doc), snapshot(&back.document), "\n--- input\n{}\n--- output\n{}", text, out);
        prop_assert_eq!(export(&back.document), out);
    }
}

#[test]
fn new_document_is_plain_draw_io_xml() {
    let mut page = Page::new("p1".to_owned(), "Page-1".to_owned());
    page.settings.grid = true;
    let cell = |id: &str, parent: Option<&str>, kind| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    };
    page.push(cell("0", None, ElementKind::Structural));
    page.push(cell("1", Some("0"), ElementKind::Structural));
    let mut a = cell("a", Some("1"), ElementKind::Shape);
    a.label = "A & B".to_owned();
    a.style = Style::parse("rounded=1;");
    a.geometry = Some(Geometry {
        x: 10.0,
        y: 0.0,
        width: 120.0,
        height: 60.5,
        ..Geometry::default()
    });
    page.push(a);
    let mut e = cell("e", Some("1"), ElementKind::Edge);
    e.source = Some("a".to_owned());
    e.metadata = vec![("link".to_owned(), "https://example.com".to_owned())];
    e.geometry = Some(Geometry {
        relative: true,
        target_point: Some(Point::new(200.0, 0.0)),
        points: vec![Point::new(150.0, 30.0)],
        ..Geometry::default()
    });
    page.push(e);
    let doc = Document {
        pages: vec![page],
        passthrough: vec![("host".to_owned(), "diagrove".to_owned())],
    };
    assert_eq!(
        export(&doc),
        concat!(
            r#"<mxfile host="diagrove"><diagram id="p1" name="Page-1"><mxGraphModel grid="1"><root>"#,
            r#"<mxCell id="0"/><mxCell id="1" parent="0"/>"#,
            r#"<mxCell id="a" value="A &amp; B" style="rounded=1;" vertex="1" parent="1"><mxGeometry x="10" width="120" height="60.5" as="geometry"/></mxCell>"#,
            r#"<object link="https://example.com" id="e"><mxCell edge="1" parent="1" source="a"><mxGeometry relative="1" as="geometry"><Array as="points"><mxPoint x="150" y="30"/></Array><mxPoint x="200" as="targetPoint"/></mxGeometry></mxCell></object>"#,
            r#"</root></mxGraphModel></diagram></mxfile>"#
        )
    );
}

/// A damaged file the property test found (CI, 2026-12-21): a colon inserted before
/// an element name, `<:mxGraphModel>` closed by `</mxGraphModel>`. The validating
/// parse accepts it, so the tokenizer must too; the import then either succeeds and
/// round-trips or fails for another reason.
#[test]
fn empty_prefix_start_tag_is_tokenized() {
    let text: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mxfile\tpages = '2'  host='Electron'  compressed= 'true'  agent='>&quot;'\tversion = '24.7.17'><!-- <mxCell id=\"x\"/> --><diagram\tname = 'Page-1'\tid='x y'><mxGraphModel xmlns:x=\"urn:x\"\tpageHeight= 'Infinity'  dx = ''> <root\tx:r= '1'><?mx a=\"1\"?><object id=\"w\" label=\"no cell\"/>\n    <?pi d?><mxCell\tvisible='0'\tvalue='é&lt;&#10;'  target='c3'  connectable= 'false'  Value='a&quot;&amp;'  x:bar= '&amp;lt;a'/><stranger id=\"s\"><mxCell id=\"inside\"/></stranger><?mx a=\"1\"?><mxCell  edge= '0' value = \"> 😀&#xA; \"\tx:bar = \"\" visible= '1'  Value = \"\" />\r\n  </root> </mxGraphModel ></diagram>\t<diagram id = 'p'  name= \"\"><mxGraphModel xmlns:x=\"urn:x\" grid='1' gridSize='10' pageWidth='0' pageHeight='0' page='1' math='1' dx='0' background='#ffffff' x:m='' shadow='1'><root x:r='1'></root></mxGraphModel></diagram></mxfile>";
    let mut bytes = text.as_bytes().to_vec();
    let at = 2755 % bytes.len();
    bytes.insert(at, b':');
    let at = 18022 % bytes.len();
    let other = 70 % bytes.len();
    bytes.swap(at, other);
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("<:mxGraphModel"));
    match import_str(&text) {
        Ok(_) => check_round_trip(&text).unwrap(),
        Err(e) => assert!(
            !matches!(e, diagrove_compat_drawio::ImportError::Tokens),
            "valid XML was not tokenized"
        ),
    }
}
