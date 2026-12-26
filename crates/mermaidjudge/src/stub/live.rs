//! The reference stub's live blocks: 06, "Contract (M5, second round): live blocks",
//! implemented simply and for the judge only. A page is read into cells
//! (`crate::cells`), the file form is read back into blocks (`collapse`), operations
//! are applied, and every block is written with its expansion (`expand`). The
//! natural diagram is the stub's own first-round `render`.
//!
//! `diagrove-mermaidjudge convert|apply|export` and `mermaid --block` run it with
//! the command lines of `diagrove`.

use super::fault::Faulty;
use crate::cells::{self, Cell, File, Geo, Kind, P};
use crate::drawn::Drawn;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

/// "longer than 100,000 bytes".
pub const LIMIT: usize = 100_000;
/// "The editor creates blocks with the style `fillColor=none;strokeColor=none;`."
pub const EDITOR_STYLE: &str = "fillColor=none;strokeColor=none;";
pub const SOURCE: &str = "mermaid-source";

/// What a source gives: the natural diagram, or the refusal.
pub enum Natural {
    Diagram {
        /// The generated elements; `parent` is `None` at the top of the diagram.
        cells: Vec<Cell>,
        /// The natural box: x, y, width, height.
        bounds: (f64, f64, f64, f64),
    },
    Refused {
        line: usize,
        message: String,
    },
}

#[derive(Default)]
pub struct Cache(BTreeMap<String, Rc<Natural>>);

pub fn natural(source: &str, fault: Faulty) -> Natural {
    let long = if fault.on("limit-by-characters") {
        source.chars().count() > LIMIT
    } else if fault.on("limit-off-by-one") {
        source.len() >= LIMIT
    } else if fault.on("no-limit") {
        false
    } else {
        source.len() > LIMIT
    };
    if long {
        return Natural::Refused {
            line: 1,
            message: if fault.on("too-long-message") {
                "too long".to_owned()
            } else {
                "source too long".to_owned()
            },
        };
    }
    let diagram = match super::structure(source, fault) {
        Ok(d) => d,
        Err(e) => {
            return Natural::Refused {
                line: e.line,
                message: e.message,
            }
        }
    };
    let text = super::render(&diagram, fault);
    let refused = |message: String| Natural::Refused { line: 1, message };
    let file = match cells::read(text.as_bytes()) {
        Ok(f) => f,
        Err(e) => return refused(e),
    };
    let layer = file.layer().map(|c| c.id.clone()).unwrap_or_default();
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    if let Ok(drawn) = Drawn::read(text.as_bytes()) {
        for e in drawn.page.elements() {
            let Some(r) = drawn.bounds(e) else { continue };
            bounds = Some(match bounds {
                None => (r.x, r.y, r.right(), r.bottom()),
                Some((x0, y0, x1, y1)) => (
                    x0.min(r.x),
                    y0.min(r.y),
                    x1.max(r.right()),
                    y1.max(r.bottom()),
                ),
            });
        }
    }
    let (x0, y0, x1, y1) = bounds.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let cells = file
        .cells
        .into_iter()
        .filter(|c| c.kind != Kind::Structural)
        .map(|mut c| {
            if c.parent.as_deref() == Some(layer.as_str()) {
                c.parent = None;
            }
            c
        })
        .collect();
    Natural::Diagram {
        cells,
        bounds: (x0, y0, x1 - x0, y1 - y0),
    }
}

fn number(v: f64) -> String {
    format!("{v}")
}

/// How the generated elements are made: for a file, for a detach, for a picture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    File,
    Detach,
    Picture,
}

/// The generated elements of a block, in the natural diagram's order.
fn generate(
    block: &Cell,
    source: &str,
    made: &Natural,
    taken: &mut BTreeSet<String>,
    fault: Faulty,
    purpose: For,
) -> Vec<Cell> {
    let own = block.geo.clone().unwrap_or_default();
    let (w, h) = (own.w, own.h);
    let mut unique = |wanted: String| {
        if fault.on("ids-clash") || fault.on("ids-natural") {
            return wanted;
        }
        let mut id = wanted.clone();
        let mut n = 1;
        while !taken.insert(id.clone()) {
            n += 1;
            id = format!("{wanted}-{n}");
        }
        id
    };
    let (natural_cells, (bx, by, nw, nh)) = match made {
        Natural::Refused { line, message } => {
            if fault.on("error-no-element") {
                return Vec::new();
            }
            let shown: String = if fault.on("error-whole-source") {
                source.to_owned()
            } else if fault.on("error-2000-bytes") {
                let mut end = source.len().min(2000);
                while !source.is_char_boundary(end) {
                    end -= 1;
                }
                source[..end].to_owned()
            } else {
                source.chars().take(2000).collect()
            };
            let label = if fault.on("error-label-no-line") {
                format!("{message}\n{shown}")
            } else if fault.on("error-label-one-line") {
                format!("line {line}: {message} {shown}")
            } else {
                format!("line {line}: {message}\n{shown}")
            };
            let mut e = Cell::new(
                &unique(format!("{}-error", block.id)),
                Some(&block.id),
                Kind::Shape,
            );
            e.label = label;
            e.style = if fault.on("error-html") {
                "rounded=0;whiteSpace=wrap;html=1;align=left;verticalAlign=top;".to_owned()
            } else {
                "rounded=0;whiteSpace=wrap;html=0;align=left;verticalAlign=top;".to_owned()
            };
            e.props = vec![("mermaid".to_owned(), "error".to_owned())];
            e.geo = Some(if fault.on("error-box-fixed") {
                Geo {
                    w: 120.0,
                    h: 60.0,
                    ..Geo::default()
                }
            } else {
                Geo {
                    w,
                    h,
                    ..Geo::default()
                }
            });
            return vec![e];
        }
        Natural::Diagram { cells, bounds } => (cells, *bounds),
    };
    let positive = w > 0.0 && h > 0.0 && nw > 0.0 && nh > 0.0;
    let mut s = if positive {
        if fault.on("fit-largest") {
            (w / nw).max(h / nh)
        } else {
            (w / nw).min(h / nh)
        }
    } else if fault.on("fit-not-positive") && nw > 0.0 && nh > 0.0 {
        (w / nw).min(h / nh)
    } else {
        1.0
    };
    let natural_scale = (purpose == For::Detach && fault.on("detach-natural-geometry"))
        || (purpose == For::Picture && fault.on("picture-natural-scale"));
    if natural_scale {
        s = 1.0;
    }
    let (sx, sy) = if fault.on("fit-stretch") && positive {
        (w / nw, h / nh)
    } else {
        (s, s)
    };
    let (dx, dy) = if fault.on("fit-top-left") {
        (-sx * bx, -sy * by)
    } else {
        ((w - nw * sx) / 2.0 - sx * bx, (h - nh * sy) / 2.0 - sy * by)
    };
    let mut ids: BTreeMap<&str, String> = BTreeMap::new();
    for n in natural_cells {
        let id = if fault.on("ids-natural") {
            n.id.clone()
        } else if purpose == For::Detach && fault.on("detach-new-ids") {
            unique(format!("{}-d-{}", block.id, n.id))
        } else if fault.on("ids-not-the-same") {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            unique(format!("{}-{}-{now}", block.id, n.id))
        } else {
            unique(format!("{}-{}", block.id, n.id))
        };
        ids.insert(n.id.as_str(), id);
    }
    let map = |id: &Option<String>| -> Option<String> {
        let id = id.as_ref()?;
        if fault.on("edge-ends-not-mapped") {
            return Some(id.clone());
        }
        Some(ids.get(id.as_str()).cloned().unwrap_or_else(|| id.clone()))
    };
    let mut out = Vec::new();
    for n in natural_cells {
        let top = n.parent.is_none() || fault.on("children-flat");
        let moved = top || fault.on("nested-shifted");
        let placed = |p: P| {
            if moved {
                P {
                    x: sx * p.x + dx,
                    y: sy * p.y + dy,
                }
            } else {
                P {
                    x: sx * p.x,
                    y: sy * p.y,
                }
            }
        };
        let at = |p: P| {
            if fault.on("points-not-scaled") {
                p
            } else {
                placed(p)
            }
        };
        let mut c = n.clone();
        c.id = ids[n.id.as_str()].clone();
        c.parent = Some(if top {
            block.id.clone()
        } else {
            map(&n.parent).unwrap_or_else(|| block.id.clone())
        });
        c.source = map(&n.source);
        c.target = map(&n.target);
        if let Some(g) = &mut c.geo {
            if !g.relative {
                let p = placed(P { x: g.x, y: g.y });
                (g.x, g.y) = (p.x, p.y);
            }
            g.w *= sx;
            g.h *= sy;
            g.source_point = g.source_point.map(at);
            g.target_point = g.target_point.map(at);
            g.points = g.points.iter().map(|&p| at(p)).collect();
            g.offset = g.offset.map(|p| P {
                x: sx * p.x,
                y: sy * p.y,
            });
        }
        if !fault.on("font-not-scaled") {
            c.style = cells::with_style(
                &c.style,
                "fontSize",
                &number(
                    cells::font_size(
                        &n.style,
                        if fault.on("font-edges-as-shapes") {
                            Kind::Shape
                        } else {
                            n.kind
                        },
                    ) * s,
                ),
            );
        }
        for key in crate::judge::live::LENGTHS {
            let natural = cells::style_value(&n.style, key).and_then(|v| v.parse::<f64>().ok());
            match natural {
                Some(v)
                    if !fault.on("lengths-not-scaled")
                        && !fault.on(&format!("{key}-not-scaled")) =>
                {
                    c.style = cells::with_style(&c.style, key, &number(v * s));
                }
                None if *key == "spacingTop" && fault.on("length-added") => {
                    c.style = cells::with_style(&c.style, key, &number(2.0 * s));
                }
                _ => {}
            }
        }
        if fault.on("stroke-scaled") {
            let width = cells::style_value(&n.style, "strokeWidth")
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(1.0);
            c.style = cells::with_style(&c.style, "strokeWidth", &number(width * s));
        }
        if fault.on("roles-missing") || (purpose == For::Detach && fault.on("detach-no-roles")) {
            c.props.clear();
        }
        if fault.on("role-prefixed") {
            for (k, v) in &mut c.props {
                if k == "mermaid" {
                    *v = format!("{}/{v}", block.id);
                }
            }
        }
        out.push(c);
    }
    if fault.on("generated-reversed") {
        out.reverse();
    }
    out
}

fn made(cache: &mut Cache, source: &str, fault: Faulty) -> Rc<Natural> {
    if let Some(n) = cache.0.get(source) {
        return n.clone();
    }
    let n = Rc::new(natural(source, fault));
    cache.0.insert(source.to_owned(), n.clone());
    n
}

/// Where a block's generated elements go in the file: before its first child, so
/// that they come before its ordinary children.
fn place(file: &File, block: &str, fault: Faulty) -> usize {
    if fault.on("generated-after-ordinary") {
        return file.cells.len();
    }
    let at = file.index(block).map_or(file.cells.len(), |i| i + 1);
    file.cells
        .iter()
        .position(|c| c.parent.as_deref() == Some(block))
        .map_or(at, |first| first.min(at))
}

fn inside_collapsed(file: &File, id: &str) -> bool {
    let mut at = file.get(id).and_then(|c| c.parent.clone());
    let mut steps = 0;
    while let Some(p) = at {
        let Some(c) = file.get(&p) else { return false };
        if c.collapsed {
            return true;
        }
        at = c.parent.clone();
        steps += 1;
        if steps > file.cells.len() {
            return false;
        }
    }
    false
}

/// The page with each block in its file form (06, "Expansion" and "File form").
pub fn expand(mut file: File, fault: Faulty, purpose_picture: bool) -> File {
    let mut cache = Cache::default();
    let mut taken: BTreeSet<String> = file.cells.iter().map(|c| c.id.clone()).collect();
    let blocks: Vec<String> = file
        .cells
        .iter()
        .filter(|c| c.is_block() && c.prop(SOURCE).is_none())
        .map(|c| c.id.clone())
        .collect();
    let held: usize = file.cells.iter().map(|c| c.label.len()).sum();
    if fault.on("slow-many-blocks") && blocks.len() >= 100 && held >= 5_000_000 {
        std::thread::sleep(std::time::Duration::from_secs(45));
    }
    let mut done: BTreeSet<String> = BTreeSet::new();
    for id in blocks {
        if !done.insert(id.clone()) {
            continue;
        }
        let Some(block) = file.get(&id).cloned() else {
            continue;
        };
        assert!(
            !(fault.on("panic-on-zero-box") && block.geo.as_ref().is_some_and(|g| g.w == 0.0)),
            "a block without a width"
        );
        let nested = block
            .parent
            .as_deref()
            .and_then(|p| file.get(p))
            .is_some_and(Cell::is_block);
        assert!(
            !(fault.on("panic-on-nested-block") && nested),
            "a block in a block"
        );
        let skipped = (fault.on("hidden-not-expanded") && !block.visible)
            || (fault.on("collapsed-not-expanded") && inside_collapsed(&file, &id));
        let source = block.label.clone();
        let generated = if skipped {
            Vec::new()
        } else {
            let n = made(&mut cache, &source, fault);
            generate(
                &block,
                &source,
                &n,
                &mut taken,
                fault,
                if purpose_picture {
                    For::Picture
                } else {
                    For::File
                },
            )
        };
        if fault.on("ordinary-dropped") {
            let below = file.below(&id);
            file.cells.retain(|c| !below.contains(&c.id));
        }
        let at = place(&file, &id, fault);
        file.cells.splice(at..at, generated);
        if let Some(b) = file.get_mut(&id) {
            if !fault.on("label-kept") {
                b.label = String::new();
            }
            let entry = (SOURCE.to_owned(), source);
            let after = b.props.iter().position(|(k, _)| k == "mermaid");
            match after {
                Some(i) if !fault.on("source-attribute-last") => b.props.insert(i + 1, entry),
                _ => b.props.push(entry),
            }
        }
    }
    file
}

/// The page as the document holds it: the file form read back (06, "File form").
pub fn collapse(mut file: File, fault: Faulty) -> File {
    let blocks: Vec<String> = file
        .cells
        .iter()
        .filter(|c| c.role() == Some("block") && c.prop(SOURCE).is_some())
        .map(|c| c.id.clone())
        .collect();
    for id in blocks {
        let Some(block) = file.get(&id) else { continue };
        let Some(source) = block.prop(SOURCE).map(str::to_owned) else {
            continue;
        };
        let below = file.below(&id);
        let marked: Vec<&Cell> = file
            .cells
            .iter()
            .filter(|c| below.contains(&c.id) && c.role().is_some())
            .collect();
        if fault.on("changes-kept") && !marked.is_empty() {
            continue;
        }
        let mut dropped: BTreeSet<String> = BTreeSet::new();
        let mut adopted: BTreeSet<String> = BTreeSet::new();
        if fault.on("read-generated-kept") {
        } else if fault.on("read-ordinary-dropped") {
            dropped = below.clone();
        } else {
            for c in &marked {
                if fault.on("read-direct-only") && c.parent.as_deref() != Some(id.as_str()) {
                    continue;
                }
                dropped.insert(c.id.clone());
                if fault.on("read-below-kept") {
                    for under in file.below(&c.id) {
                        if file.get(&under).is_some_and(|u| u.role().is_none()) {
                            adopted.insert(under);
                        } else {
                            dropped.insert(under);
                        }
                    }
                } else {
                    dropped.extend(file.below(&c.id));
                }
            }
            for a in &adopted {
                dropped.remove(a);
            }
        }
        for c in &mut file.cells {
            if adopted.contains(&c.id) && c.parent.as_ref().is_some_and(|p| dropped.contains(p)) {
                c.parent = Some(id.clone());
            }
        }
        file.cells.retain(|c| !dropped.contains(&c.id));
        let hits = |end: &Option<String>| end.as_ref().is_some_and(|e| dropped.contains(e));
        if fault.on("edges-dropped") {
            file.cells
                .retain(|c| !(c.kind == Kind::Edge && (hits(&c.source) || hits(&c.target))));
        } else if !fault.on("edges-not-repointed") {
            for c in &mut file.cells {
                if c.kind != Kind::Edge {
                    continue;
                }
                if hits(&c.source) {
                    c.source = Some(id.clone());
                }
                if hits(&c.target) && !fault.on("edge-targets-not-repointed") {
                    c.target = Some(id.clone());
                }
            }
        }
        if let Some(b) = file.get_mut(&id) {
            if fault.on("read-label-not-restored") {
                b.label = String::new();
            } else if !(fault.on("read-label-wins") && !b.label.is_empty()) {
                b.label = source;
            }
            b.props.retain(|(k, _)| k != SOURCE);
        }
    }
    file
}

fn load(input: &Path, fault: Faulty) -> Result<File, i32> {
    let bytes = std::fs::read(input).map_err(|e| {
        eprintln!("cannot read {}: {e}", input.display());
        1
    })?;
    let file = cells::read(&bytes).map_err(|e| {
        eprintln!("{}: {e}", input.display());
        1
    })?;
    Ok(collapse(file, fault))
}

fn save(output: &Path, text: &str) -> i32 {
    match std::fs::write(output, text) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("cannot write {}: {e}", output.display());
            1
        }
    }
}

/// `convert <in> -o <out>`.
pub fn convert(input: &Path, output: &Path, fault: Faulty) -> i32 {
    let was_file_form = std::fs::read_to_string(input).is_ok_and(|t| t.contains(SOURCE));
    let file = match load(input, fault) {
        Ok(f) => f,
        Err(status) => return status,
    };
    let mut text = cells::write(&expand(file, fault, false));
    if fault.on("rewrite-adds-line") && was_file_form {
        text.push('\n');
    }
    save(output, &text)
}

/// `mermaid <file> --block -o <out>`: the status, having written the page.
pub fn block(source: &str, output: &Path, fault: Faulty) -> Result<i32, (usize, String)> {
    let (bx, by, nw, nh) = match natural(source, fault) {
        Natural::Diagram { bounds, .. } => bounds,
        Natural::Refused { line, message } => return Err((line, message)),
    };
    let mut b = Cell::new(
        if fault.on("block-other-id") {
            "block-1"
        } else {
            "block"
        },
        Some(super::page::LAYER),
        Kind::Shape,
    );
    b.label = source.to_owned();
    b.style = if fault.on("block-no-style") {
        String::new()
    } else {
        EDITOR_STYLE.to_owned()
    };
    b.props = vec![("mermaid".to_owned(), "block".to_owned())];
    b.geo = Some(Geo {
        x: if fault.on("block-at-natural-origin") {
            bx + 20.0
        } else {
            0.0
        },
        y: if fault.on("block-at-natural-origin") {
            by + 20.0
        } else {
            0.0
        },
        w: if fault.on("block-fixed-size") {
            120.0
        } else {
            nw
        },
        h: if fault.on("block-fixed-size") {
            60.0
        } else {
            nh
        },
        ..Geo::default()
    });
    let mut cells = vec![
        Cell::new(super::page::ROOT, None, Kind::Structural),
        Cell::new(
            super::page::LAYER,
            Some(super::page::ROOT),
            Kind::Structural,
        ),
    ];
    if fault.on("block-second-layer") {
        cells.push(Cell::new("2", Some(super::page::ROOT), Kind::Structural));
    }
    cells.push(b);
    let mut file = File::new(cells);
    file.key = "mermaid".to_owned();
    Ok(save(output, &cells::write(&expand(file, fault, false))))
}

struct Refuse(String);

fn text_of<'a>(v: &'a serde_json::Value, key: &str) -> Result<&'a str, Refuse> {
    v.get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| Refuse(format!("Invalid: no {key}")))
}

fn float(v: Option<&serde_json::Value>) -> f64 {
    v.and_then(serde_json::Value::as_f64).unwrap_or(0.0)
}

fn point_of(v: Option<&serde_json::Value>) -> Option<P> {
    let v = v.filter(|v| v.is_object())?;
    Some(P {
        x: float(v.get("x")),
        y: float(v.get("y")),
    })
}

fn refused_source(source: &str, fault: Faulty) -> bool {
    matches!(natural(source, fault), Natural::Refused { .. })
}

/// One operation on the document's page. The stub knows the operations the judge
/// uses.
fn operate(
    file: &mut File,
    name: &str,
    body: &serde_json::Value,
    counter: &mut usize,
    fault: Faulty,
) -> Result<(), Refuse> {
    let find = |file: &File, id: &str| -> Result<usize, Refuse> {
        file.index(id)
            .ok_or_else(|| Refuse(format!("Invalid: no element {id}")))
    };
    match name {
        "CreateElement" => {
            let init = body
                .get("init")
                .ok_or_else(|| Refuse("Invalid: no init".to_owned()))?;
            let id = match body.get("id").and_then(serde_json::Value::as_str) {
                Some(id) => id.to_owned(),
                None => {
                    *counter += 1;
                    format!("1-{counter}")
                }
            };
            if file.get(&id).is_some() {
                return Err(Refuse(format!("Invalid: {id} exists")));
            }
            let parent = text_of(body, "parent")?;
            find(file, parent)?;
            let kind = match text_of(init, "kind")? {
                "Shape" => Kind::Shape,
                "Edge" => Kind::Edge,
                _ => Kind::Structural,
            };
            let mut c = Cell::new(&id, Some(parent), kind);
            c.label = init
                .get("label")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            c.style = init
                .get("style")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let end = |key: &str| {
                init.get(key)
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            };
            c.source = end("source");
            c.target = end("target");
            if let Some(g) = init.get("geometry").filter(|g| g.is_object()) {
                c.geo = Some(Geo {
                    x: float(g.get("x")),
                    y: float(g.get("y")),
                    w: float(g.get("width")),
                    h: float(g.get("height")),
                    relative: g.get("relative").and_then(serde_json::Value::as_bool) == Some(true),
                    offset: point_of(g.get("offset")),
                    source_point: point_of(g.get("source_point")),
                    target_point: point_of(g.get("target_point")),
                    points: g
                        .get("points")
                        .and_then(serde_json::Value::as_array)
                        .map(|a| a.iter().filter_map(|p| point_of(Some(p))).collect())
                        .unwrap_or_default(),
                });
            }
            if let Some(list) = init.get("properties").and_then(serde_json::Value::as_array) {
                for pair in list {
                    if let (Some(k), Some(v)) = (
                        pair.get(0).and_then(serde_json::Value::as_str),
                        pair.get(1).and_then(serde_json::Value::as_str),
                    ) {
                        if !fault.on("create-drops-properties") {
                            c.props.push((k.to_owned(), v.to_owned()));
                        }
                    }
                }
            }
            if fault.on("operations-check-source")
                && c.is_block()
                && refused_source(&c.label, fault)
            {
                return Err(Refuse("Invalid: the source is refused".to_owned()));
            }
            file.cells.push(c);
            Ok(())
        }
        "SetLabel" => {
            let i = find(file, text_of(body, "id")?)?;
            let text = text_of(body, "text")?;
            if fault.on("operations-check-source")
                && file.cells[i].is_block()
                && refused_source(text, fault)
            {
                return Err(Refuse("Invalid: the source is refused".to_owned()));
            }
            file.cells[i].label = text.to_owned();
            Ok(())
        }
        "SpliceLabel" => {
            let i = find(file, text_of(body, "id")?)?;
            let at = body
                .get("at")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize;
            let delete = body
                .get("delete")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize;
            let insert = text_of(body, "insert")?;
            let chars: Vec<char> = file.cells[i].label.chars().collect();
            if at + delete > chars.len() {
                return Err(Refuse("Invalid: the range is outside the label".to_owned()));
            }
            let mut out: String = chars[..at].iter().collect();
            out.push_str(insert);
            out.extend(chars[at + delete..].iter());
            if fault.on("splice-ignored-on-blocks") && file.cells[i].is_block() {
                return Ok(());
            }
            file.cells[i].label = out;
            Ok(())
        }
        "Resize" | "Move" => {
            let i = find(file, text_of(body, "id")?)?;
            let to = body
                .get("to")
                .ok_or_else(|| Refuse("Invalid: no to".to_owned()))?;
            let g = file.cells[i].geo.get_or_insert_with(Geo::default);
            g.x = float(to.get("x"));
            g.y = float(to.get("y"));
            if name == "Resize" {
                g.w = float(to.get("width"));
                g.h = float(to.get("height"));
            }
            Ok(())
        }
        "SetProperty" => {
            let i = find(file, text_of(body, "id")?)?;
            let key = text_of(body, "key")?;
            let props = &mut file.cells[i].props;
            match body.get("value").and_then(serde_json::Value::as_str) {
                Some(v) => match props.iter_mut().find(|(k, _)| k == key) {
                    Some(p) => p.1 = v.to_owned(),
                    None => props.push((key.to_owned(), v.to_owned())),
                },
                None => props.retain(|(k, _)| k != key),
            }
            Ok(())
        }
        "DeleteElements" => {
            let ids: Vec<String> = body
                .get("ids")
                .and_then(serde_json::Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let with_edges = body
                .get("include_edges")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
            let mut gone: BTreeSet<String> = BTreeSet::new();
            for id in &ids {
                find(file, id)?;
                gone.extend(file.below(id));
                gone.insert(id.clone());
            }
            let hits = |end: &Option<String>| end.as_ref().is_some_and(|e| gone.contains(e));
            if with_edges {
                file.cells
                    .retain(|c| !(c.kind == Kind::Edge && (hits(&c.source) || hits(&c.target))));
            } else {
                for c in &mut file.cells {
                    if hits(&c.source) {
                        c.source = None;
                    }
                    if hits(&c.target) {
                        c.target = None;
                    }
                }
            }
            file.cells.retain(|c| !gone.contains(&c.id));
            Ok(())
        }
        "Detach" => detach(file, text_of(body, "id")?, fault),
        other => Err(Refuse(format!(
            "Invalid: the stub has no operation {other}"
        ))),
    }
}

/// 06, "Detach".
fn detach(file: &mut File, id: &str, fault: Faulty) -> Result<(), Refuse> {
    let Some(block) = file.get(id).cloned() else {
        return Err(Refuse(format!("Invalid: no element {id}")));
    };
    if !block.is_block() {
        if fault.on("detach-any-shape") && block.kind == Kind::Shape {
            return Ok(());
        }
        return Err(Refuse(format!("Invalid: {id} is not a live block")));
    }
    let source = block.label.clone();
    let made = natural(&source, fault);
    if matches!(made, Natural::Refused { .. }) && !fault.on("detach-refused-source") {
        return Err(Refuse("Invalid: the block's source is refused".to_owned()));
    }
    let mut taken: BTreeSet<String> = file.cells.iter().map(|c| c.id.clone()).collect();
    let generated = generate(&block, &source, &made, &mut taken, fault, For::Detach);
    let at = place(file, id, fault);
    file.cells.splice(at..at, generated);
    if fault.on("detach-drops-edges") {
        file.cells.retain(|c| {
            !(c.kind == Kind::Edge
                && (c.source.as_deref() == Some(id) || c.target.as_deref() == Some(id)))
        });
    }
    if fault.on("detach-drops-ordinary") {
        let below = file.below(id);
        file.cells
            .retain(|c| !(below.contains(&c.id) && c.role().is_none()));
    }
    let renamed = format!("{id}-shapes");
    if fault.on("detach-new-id") {
        for c in &mut file.cells {
            if c.parent.as_deref() == Some(id) {
                c.parent = Some(renamed.clone());
            }
        }
    }
    if let Some(b) = file.get_mut(id) {
        if !fault.on("detach-keeps-label") {
            b.label = String::new();
        }
        if fault.on("detach-keeps-property") {
            for (k, v) in &mut b.props {
                if k == "mermaid" {
                    *v = "detached".to_owned();
                }
            }
        } else {
            b.props.retain(|(k, _)| k != "mermaid");
        }
        if fault.on("detach-drops-properties") {
            b.props.clear();
        }
        if fault.on("detach-resets-style") {
            b.style = String::new();
        }
        if fault.on("detach-natural-size") {
            if let (Some(g), Natural::Diagram { bounds, .. }) = (&mut b.geo, &made) {
                g.w = bounds.2;
                g.h = bounds.3;
            }
        }
        if fault.on("detach-new-id") {
            b.id = renamed;
        }
    }
    Ok(())
}

/// `apply <in> --ops <ops.json> -o <out>`.
pub fn apply(input: &Path, ops: &Path, output: &Path, fault: Faulty) -> i32 {
    let mut file = match load(input, fault) {
        Ok(f) => f,
        Err(status) => return status,
    };
    let list: Vec<serde_json::Value> = match std::fs::read_to_string(ops)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}: {e}", ops.display());
            return 1;
        }
    };
    let mut counter = 0;
    for (index, op) in list.iter().enumerate() {
        let Some((name, body)) = op.as_object().and_then(|o| o.iter().next()) else {
            eprintln!("operation {index} is not an operation");
            return 1;
        };
        if let Err(Refuse(message)) = operate(&mut file, name, body, &mut counter, fault) {
            eprintln!("error: operation {index} ({name}) refused: {message}");
            if fault.on("refused-detach-writes") && name == "Detach" {
                let _ = save(output, &cells::write(&expand(file, fault, false)));
            }
            return if fault.on("refused-detach-exits-one") && name == "Detach" {
                1
            } else {
                2
            };
        }
    }
    save(output, &cells::write(&expand(file, fault, false)))
}

fn colour(c: &Cell) -> [u8; 4] {
    let mut hash: u32 = 2_166_136_261;
    for b in c.style.bytes().chain(c.label.bytes()) {
        hash = (hash ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    [
        (hash & 0x7f) as u8,
        ((hash >> 8) & 0x7f) as u8,
        ((hash >> 16) & 0x7f) as u8,
        255,
    ]
}

/// `export <in> -o <out.png>`: the stub's picture is each shape's outline and each
/// edge's own points, which is enough to tell one page's picture from another's.
pub fn export(input: &Path, output: &Path, fault: Faulty) -> i32 {
    let file = match load(input, fault) {
        Ok(f) => f,
        Err(status) => return status,
    };
    let file = if fault.on("picture-without-diagram") {
        // The block as its own shape, without a label and without its diagram.
        let mut file = file;
        for c in file.cells.iter_mut().filter(|c| c.is_block()) {
            c.label = String::new();
        }
        file
    } else {
        expand(file, fault, true)
    };
    let origin = |id: &Option<String>| -> P {
        let mut at = id.clone();
        let mut o = P { x: 0.0, y: 0.0 };
        let mut steps = 0;
        while let Some(p) = at {
            let Some(c) = file.get(&p) else { break };
            if let Some(g) = c.geo.as_ref().filter(|g| !g.relative) {
                o.x += g.x;
                o.y += g.y;
            }
            at = c.parent.clone();
            steps += 1;
            if steps > file.cells.len() {
                break;
            }
        }
        o
    };
    let centre = |id: &Option<String>| -> Option<P> {
        let c = file.get(id.as_ref()?)?;
        let g = c.geo.as_ref()?;
        let o = origin(&c.parent);
        Some(P {
            x: o.x + g.x + g.w / 2.0,
            y: o.y + g.y + g.h / 2.0,
        })
    };
    // Each drawn thing as a run of points with its colour.
    let mut lines: Vec<(Vec<P>, [u8; 4])> = Vec::new();
    for c in &file.cells {
        let Some(g) = &c.geo else { continue };
        let o = origin(&c.parent);
        match c.kind {
            Kind::Structural => {}
            Kind::Shape => {
                let invisible = cells::style_value(&c.style, "fillColor").as_deref()
                    == Some("none")
                    && cells::style_value(&c.style, "strokeColor").as_deref() == Some("none")
                    && c.label.is_empty();
                if invisible || g.relative {
                    continue;
                }
                let (x0, y0, x1, y1) = (o.x + g.x, o.y + g.y, o.x + g.x + g.w, o.y + g.y + g.h);
                lines.push((
                    vec![
                        P { x: x0, y: y0 },
                        P { x: x1, y: y0 },
                        P { x: x1, y: y1 },
                        P { x: x0, y: y1 },
                        P { x: x0, y: y0 },
                    ],
                    colour(c),
                ));
            }
            Kind::Edge => {
                let shifted = |p: P| P {
                    x: p.x + o.x,
                    y: p.y + o.y,
                };
                let mut run = Vec::new();
                run.extend(centre(&c.source).or(g.source_point.map(shifted)));
                run.extend(g.points.iter().map(|&p| shifted(p)));
                run.extend(centre(&c.target).or(g.target_point.map(shifted)));
                lines.push((run, colour(c)));
            }
        }
    }
    let finite: Vec<P> = lines
        .iter()
        .flat_map(|(run, _)| run.iter().copied())
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .collect();
    let low = |f: fn(&P) -> f64| finite.iter().map(f).fold(f64::MAX, f64::min);
    let high = |f: fn(&P) -> f64| finite.iter().map(f).fold(f64::MIN, f64::max);
    let (x0, y0) = if finite.is_empty() {
        (0.0, 0.0)
    } else {
        (low(|p| p.x).floor(), low(|p| p.y).floor())
    };
    let size = |far: f64, near: f64| ((far - near).ceil().clamp(0.0, 3000.0) as u32) + 1;
    let (width, height) = if finite.is_empty() {
        (1, 1)
    } else {
        (size(high(|p| p.x), x0), size(high(|p| p.y), y0))
    };
    let mut image = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 255, 255, 255]));
    for (run, rgba) in &lines {
        for pair in run.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if !(a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite()) {
                continue;
            }
            let steps = ((b.x - a.x).abs().max((b.y - a.y).abs()).ceil() as usize).min(6000);
            for k in 0..=steps {
                let t = if steps == 0 {
                    0.0
                } else {
                    k as f64 / steps as f64
                };
                let x = (a.x + (b.x - a.x) * t - x0).round();
                let y = (a.y + (b.y - a.y) * t - y0).round();
                if x >= 0.0 && y >= 0.0 && (x as u32) < width && (y as u32) < height {
                    image.put_pixel(x as u32, y as u32, image::Rgba(*rgba));
                }
            }
        }
    }
    match image.save_with_format(output, image::ImageFormat::Png) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("cannot write {}: {e}", output.display());
            1
        }
    }
}
