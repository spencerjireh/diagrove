//! M4: live blocks (06, "Contract (M5, second round): live blocks"), judged through
//! `diagrove convert`, `apply`, `export` and `mermaid --block` on files the judge
//! writes itself. A block's expansion is compared with the natural diagram that
//! `diagrove mermaid <source> -o` writes for the same source.

use crate::cells::{self, Cell, File, Geo, Kind, P};
use crate::corpus::Corpus;
use crate::drawn::Drawn;
use crate::drive::{Driver, Ran};
use crate::judge::robust;
use crate::structure::Refusal;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The time an ordinary command of a case gets.
pub const LIMIT: Duration = Duration::from_secs(20);
/// "a page with 100 blocks of 100,000 bytes each expands within 30 s".
pub const EXPAND_LIMIT: Duration = Duration::from_secs(30);
/// "longer than 100,000 bytes".
pub const SOURCE_LIMIT: usize = 100_000;
pub const EDITOR_STYLE: &str = "fillColor=none;strokeColor=none;";
const SOURCE: &str = "mermaid-source";

type Verdict = Result<(), String>;
type Check = Box<dyn Fn(&Ctx) -> Vec<Verdict> + Send + Sync>;

/// The cases that share one set of runs.
pub struct Unit {
    /// (area, case name), in the order `run` answers.
    pub cases: Vec<(&'static str, String)>,
    pub run: Check,
}

fn one(
    area: &'static str,
    name: impl Into<String>,
    check: impl Fn(&Ctx) -> Verdict + Send + Sync + 'static,
) -> Unit {
    Unit {
        cases: vec![(area, name.into())],
        run: Box::new(move |ctx| vec![check(ctx)]),
    }
}

/// What a case runs with: the binary and a directory of its own.
pub struct Ctx<'a> {
    pub driver: &'a Driver,
    pub dir: PathBuf,
}

/// The natural diagram of a source: what `diagrove mermaid <source> -o` wrote.
pub struct Natural {
    /// The generated elements; `parent` is `None` at the top of the diagram.
    pub cells: Vec<Cell>,
    /// The natural box (x, y, width, height): the union of the elements' `bounds`.
    pub bounds: (f64, f64, f64, f64),
    /// Whether the file holds a live block, which the first round's file never does.
    pub has_block: bool,
}

pub struct Written {
    pub file: File,
    pub bytes: Vec<u8>,
    pub path: PathBuf,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Ctx<'_> {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn put(&self, name: &str, text: &str) -> Result<PathBuf, String> {
        let at = self.path(name);
        std::fs::write(&at, text).map_err(|e| format!("cannot run: {}: {e}", at.display()))?;
        Ok(at)
    }

    fn put_file(&self, name: &str, file: &File) -> Result<PathBuf, String> {
        self.put(name, &cells::write(file))
    }

    fn read(&self, what: &str, path: &Path) -> Result<Written, String> {
        let bytes = std::fs::read(path).map_err(|_| format!("{what} wrote no file"))?;
        let file = cells::read(&bytes).map_err(|e| format!("{what}: {e}"))?;
        Ok(Written {
            file,
            bytes,
            path: path.to_owned(),
        })
    }

    fn natural_at(&self, source: &Path, tag: &str) -> Result<Natural, String> {
        let out = self.path(&format!("{tag}.natural.drawio"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.mermaid(source, false, Some(&out), LIMIT)?;
        succeeded("mermaid -o", &ran)?;
        let bytes = std::fs::read(&out).map_err(|_| "mermaid -o wrote no file".to_owned())?;
        let file = cells::read(&bytes).map_err(|e| format!("mermaid -o: {e}"))?;
        let drawn = Drawn::read(&bytes).map_err(|e| format!("mermaid -o: {e}"))?;
        let mut bounds: Option<(f64, f64, f64, f64)> = None;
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
        let (x0, y0, x1, y1) = bounds.unwrap_or((0.0, 0.0, 0.0, 0.0));
        let layer = file.layer().map(|c| c.id.clone()).unwrap_or_default();
        let has_block = file
            .cells
            .iter()
            .any(|c| c.role() == Some("block") || c.prop(SOURCE).is_some());
        Ok(Natural {
            cells: file
                .cells
                .into_iter()
                .filter(|c| c.kind != Kind::Structural)
                .map(|mut c| {
                    if c.parent.as_deref() == Some(layer.as_str()) {
                        c.parent = None;
                    }
                    c
                })
                .collect(),
            bounds: (x0, y0, x1 - x0, y1 - y0),
            has_block,
        })
    }

    fn natural(&self, source: &str, tag: &str) -> Result<Natural, String> {
        let at = self.put(&format!("{tag}.mmd"), source)?;
        self.natural_at(&at, tag)
    }

    /// What `mermaid --structure` says of a source: the line and message of its
    /// refusal, or `None` when it is accepted.
    fn refusal(&self, source: &str, tag: &str) -> Result<Option<(u64, String)>, String> {
        let at = self.put(&format!("{tag}.mmd"), source)?;
        let ran = self.driver.mermaid(&at, true, None, LIMIT)?;
        match ran.status {
            Some(0) if !ran.timed_out => Ok(None),
            Some(2) if !ran.timed_out => {
                let r: Refusal = serde_json::from_slice(&ran.stdout)
                    .map_err(|e| format!("mermaid --structure: the error is not JSON: {e}"))?;
                Ok(Some((r.error.line, r.error.message)))
            }
            _ => Err(format!("mermaid --structure: {}", ran.describe())),
        }
    }

    fn convert_within(&self, input: &Path, tag: &str, limit: Duration) -> Result<Written, String> {
        let out = self.path(&format!("{tag}.drawio"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.convert(input, &out, limit)?;
        succeeded("convert", &ran)?;
        self.read("convert", &out)
    }

    fn convert(&self, input: &Path, tag: &str) -> Result<Written, String> {
        self.convert_within(input, tag, LIMIT)
    }

    /// Writes the page and converts it.
    fn converted(&self, file: &File, tag: &str) -> Result<Written, String> {
        let input = self.put_file(&format!("{tag}.in.drawio"), file)?;
        self.convert(&input, tag)
    }

    /// `apply --page 1`: how it ended and where it was to write.
    fn apply(
        &self,
        input: &Path,
        ops: &serde_json::Value,
        tag: &str,
    ) -> Result<(Ran, PathBuf), String> {
        let at = self.put(&format!("{tag}.ops.json"), &ops.to_string())?;
        let out = self.path(&format!("{tag}.drawio"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.apply(input, &at, &out, LIMIT)?;
        Ok((ran, out))
    }

    fn applied(&self, input: &Path, ops: &serde_json::Value, tag: &str) -> Result<Written, String> {
        let (ran, out) = self.apply(input, ops, tag)?;
        succeeded("apply", &ran)?;
        self.read("apply", &out)
    }

    fn export(&self, input: &Path, tag: &str) -> Result<Picture, String> {
        let out = self.path(&format!("{tag}.png"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.export(input, &out, EXPAND_LIMIT)?;
        succeeded("export", &ran)?;
        let bytes = std::fs::read(&out).map_err(|_| "export wrote no file".to_owned())?;
        let image = image::load_from_memory(&bytes)
            .map_err(|e| format!("export: the picture is not a PNG: {e}"))?
            .to_rgba8();
        Ok(Picture {
            width: image.width(),
            height: image.height(),
            pixels: image.into_raw(),
        })
    }

    /// `export` in a robustness case: a picture, or a clean refusal of one over the
    /// export's size limit (a message that names the limit and a status that is not
    /// 0). A signal, a panic or no answer in time fails.
    fn export_or_refusal(&self, input: &Path, tag: &str) -> Verdict {
        let out = self.path(&format!("{tag}.png"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.export(input, &out, EXPAND_LIMIT)?;
        let said = ran.stderr_text();
        let clean = !ran.timed_out
            && ran.status.is_some_and(|s| s != 0 && s != 101)
            && said.contains("limit")
            && !said.contains("panicked");
        if clean {
            return Ok(());
        }
        succeeded("export", &ran)?;
        if !out.exists() {
            return Err("export wrote no file".to_owned());
        }
        Ok(())
    }

    fn block(&self, source: &Path, tag: &str) -> Result<Written, String> {
        let out = self.path(&format!("{tag}.block.drawio"));
        let _ = std::fs::remove_file(&out);
        let ran = self.driver.mermaid_block(source, &out, LIMIT)?;
        succeeded("mermaid --block -o", &ran)?;
        self.read("mermaid --block -o", &out)
    }
}

fn succeeded(what: &str, ran: &Ran) -> Verdict {
    if ran.timed_out || ran.status != Some(0) {
        return Err(format!("{what}: {}", ran.describe()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Pages the judge writes.

fn base() -> Vec<Cell> {
    vec![
        Cell::new("0", None, Kind::Structural),
        Cell::new("1", Some("0"), Kind::Structural),
    ]
}

#[allow(clippy::too_many_arguments)]
fn shape(id: &str, parent: &str, label: &str, style: &str, x: f64, y: f64, w: f64, h: f64) -> Cell {
    let mut c = Cell::new(id, Some(parent), Kind::Shape);
    c.label = label.to_owned();
    c.style = style.to_owned();
    c.geo = Some(Geo {
        x,
        y,
        w,
        h,
        ..Geo::default()
    });
    c
}

fn edge(id: &str, parent: &str, source: Option<&str>, target: Option<&str>) -> Cell {
    let mut c = Cell::new(id, Some(parent), Kind::Edge);
    c.style = "endArrow=classic;html=1;".to_owned();
    c.source = source.map(str::to_owned);
    c.target = target.map(str::to_owned);
    c.geo = Some(Geo {
        relative: true,
        ..Geo::default()
    });
    c
}

/// A live block as the document holds it: the source is the label.
fn block(id: &str, parent: &str, source: &str, x: f64, y: f64, w: f64, h: f64) -> Cell {
    let mut c = shape(id, parent, source, EDITOR_STYLE, x, y, w, h);
    c.props = vec![("mermaid".to_owned(), "block".to_owned())];
    c
}

const BOX: &str = "rounded=0;whiteSpace=wrap;html=1;";

/// A page around a block `blk`: shapes before and after it, two ordinary children
/// under it, and an edge from outside to it.
fn scene(b: Cell) -> File {
    let id = b.id.clone();
    let mut cells = base();
    cells.push(shape("before", "1", "before", BOX, 10.0, 10.0, 60.0, 30.0));
    cells.push(b);
    cells.push(shape("kid", &id, "kid", BOX, 4.0, 4.0, 24.0, 16.0));
    let mut loose = edge("kid-edge", &id, Some("kid"), None);
    if let Some(g) = &mut loose.geo {
        g.target_point = Some(P { x: 50.0, y: 44.0 });
    }
    cells.push(loose);
    cells.push(shape("after", "1", "after", BOX, 700.0, 20.0, 60.0, 30.0));
    cells.push(edge("link", "1", Some("after"), Some(&id)));
    File::new(cells)
}

fn detach_ops(id: &str) -> serde_json::Value {
    serde_json::json!([{"Detach": {"page": "p1", "id": id}}])
}

// ---------------------------------------------------------------------------
// The expansion against the natural diagram.

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.01 + 1e-6 * a.abs().max(b.abs())
}

/// Every cell under a block that the reading rule drops: the descendants that carry
/// a `mermaid` property, with everything below them.
fn generated(file: &File, block: &str) -> BTreeSet<String> {
    let kids = file.tree();
    let mut out = BTreeSet::new();
    // (cell, whether something above it under the block carries a role)
    let mut work = vec![(block, false)];
    while let Some((at, inside)) = work.pop() {
        for c in kids.get(at).map(Vec::as_slice).unwrap_or_default() {
            let dropped = inside || c.role().is_some();
            if c.id == block || (dropped && !out.insert(c.id.clone())) {
                continue;
            }
            work.push((c.id.as_str(), dropped));
        }
    }
    out
}

/// The verdict of each rule of "Expansion" on one block.
pub struct Fit {
    pub tree: Verdict,
    pub roles: Verdict,
    pub scale: Verdict,
    pub centre: Verdict,
    pub font: Verdict,
    pub lengths: Verdict,
    pub unscaled: Verdict,
}

impl Fit {
    fn failed(why: &str) -> Fit {
        let e = || Err(why.to_owned());
        Fit {
            tree: e(),
            roles: e(),
            scale: e(),
            centre: e(),
            font: e(),
            lengths: e(),
            unscaled: e(),
        }
    }

    pub fn all(&self) -> Verdict {
        for v in [
            &self.tree,
            &self.roles,
            &self.scale,
            &self.centre,
            &self.font,
            &self.lengths,
            &self.unscaled,
        ] {
            v.clone()?;
        }
        Ok(())
    }
}

/// The style lengths that scale with a block besides `fontSize` (06, "Settled before
/// integration (2026-12-26)").
pub const LENGTHS: &[&str] = &[
    "startSize",
    "spacing",
    "spacingTop",
    "spacingBottom",
    "spacingLeft",
    "spacingRight",
];

fn style_map(style: &str) -> BTreeMap<String, Option<String>> {
    cells::style_entries(style)
        .into_iter()
        .filter(|(k, _)| k != "fontSize" && !LENGTHS.contains(&k.as_str()))
        .collect()
}

/// The scale of 06, "Fit".
pub fn scale(w: f64, h: f64, nw: f64, nh: f64) -> f64 {
    if w > 0.0 && h > 0.0 && nw > 0.0 && nh > 0.0 {
        (w / nw).min(h / nh)
    } else {
        1.0
    }
}

pub fn compare(nat: &Natural, out: &File, block_id: &str) -> Fit {
    let Some(block) = out.get(block_id) else {
        return Fit::failed(&format!("the block {block_id} is not in the file"));
    };
    if !out.repeated.is_empty() {
        return Fit::failed(&format!("the ID {:?} is not unique", out.repeated[0]));
    }
    let mut kids: BTreeMap<&str, Vec<&Cell>> = BTreeMap::new();
    for c in &out.cells {
        if let Some(p) = &c.parent {
            kids.entry(p.as_str()).or_default().push(c);
        }
    }
    let mut nat_kids: BTreeMap<Option<&str>, Vec<&Cell>> = BTreeMap::new();
    for c in &nat.cells {
        nat_kids.entry(c.parent.as_deref()).or_default().push(c);
    }
    let empty = Vec::new();
    let own = kids.get(block_id).unwrap_or(&empty);
    let top: Vec<&Cell> = own.iter().copied().filter(|c| c.role().is_some()).collect();
    let mut tree: Verdict = Ok(());
    let last_generated = own.iter().rposition(|c| c.role().is_some());
    let first_ordinary = own.iter().position(|c| c.role().is_none());
    if let (Some(g), Some(o)) = (last_generated, first_ordinary) {
        if o < g {
            tree = Err(format!(
                "the ordinary child {} comes before the generated child {}",
                own[o].id, own[g].id
            ));
        }
    }
    // Pair the generated elements with the natural diagram's, parent by parent, in
    // the order of the children.
    let mut pairs: Vec<(&Cell, &Cell, bool)> = Vec::new();
    let mut ids: BTreeMap<&str, &str> = BTreeMap::new();
    let mut work: Vec<(Option<&str>, Vec<&Cell>, String)> = vec![(None, top, block_id.to_owned())];
    while let Some((natural_parent, given, under)) = work.pop() {
        let wanted = nat_kids.get(&natural_parent).unwrap_or(&empty);
        if wanted.len() != given.len() {
            let what = match natural_parent {
                None => "at its top".to_owned(),
                Some(p) => format!("under {p}"),
            };
            return Fit::failed(&format!(
                "{} generated elements under {under}, where the natural diagram has {} {what}",
                given.len(),
                wanted.len()
            ));
        }
        for (n, g) in wanted.iter().zip(&given) {
            pairs.push((n, g, natural_parent.is_none()));
            ids.insert(n.id.as_str(), g.id.as_str());
            work.push((
                Some(n.id.as_str()),
                kids.get(g.id.as_str()).cloned().unwrap_or_default(),
                g.id.clone(),
            ));
        }
    }
    let mut roles: Verdict = Ok(());
    let mut unscaled: Verdict = Ok(());
    let mut font: Verdict = Ok(());
    let mut lengths: Verdict = Ok(());
    let mut sized: Verdict = Ok(());
    let own_geo = block.geo.clone().unwrap_or_default();
    let (bx, by, nw, nh) = nat.bounds;
    let s = scale(own_geo.w, own_geo.h, nw, nh);
    // What each top-level position is moved by, once scaled.
    let mut shifts: Vec<(String, f64, f64)> = Vec::new();
    let keep = |slot: &mut Verdict, e: String| {
        if slot.is_ok() {
            *slot = Err(e);
        }
    };
    for &(n, g, at_top) in &pairs {
        if n.kind != g.kind {
            keep(
                &mut tree,
                format!("{} is not the kind of element {} is", g.id, n.id),
            );
        }
        for (end, natural_end, given_end) in [
            ("source", &n.source, &g.source),
            ("target", &n.target, &g.target),
        ] {
            let wanted = natural_end.as_deref().map(|e| ids.get(e).copied());
            let good = match (wanted, given_end.as_deref()) {
                (None, None) => true,
                (Some(Some(w)), Some(have)) => w == have,
                _ => false,
            };
            if !good {
                keep(
                    &mut tree,
                    format!(
                        "the {end} of {} is {:?}; in the natural diagram it is {:?}",
                        g.id, given_end, natural_end
                    ),
                );
            }
        }
        if n.role() != g.role() {
            keep(
                &mut roles,
                format!(
                    "{} has the role {:?}; the natural diagram's element has {:?}",
                    g.id,
                    g.role(),
                    n.role()
                ),
            );
        }
        if n.label != g.label {
            keep(
                &mut unscaled,
                format!("the label of {} is {:?}, not {:?}", g.id, g.label, n.label),
            );
        }
        if style_map(&n.style) != style_map(&g.style) {
            keep(
                &mut unscaled,
                format!(
                    "the style of {} is {:?}; apart from fontSize and the six lengths the natural style is {:?}",
                    g.id, g.style, n.style
                ),
            );
        }
        if (n.visible, n.connectable, n.collapsed) != (g.visible, g.connectable, g.collapsed) {
            keep(
                &mut unscaled,
                format!("the flags of {} are not the natural ones", g.id),
            );
        }
        let others = |c: &Cell| -> Vec<(String, String)> {
            c.props
                .iter()
                .filter(|(k, _)| k != "mermaid")
                .cloned()
                .collect()
        };
        if others(n) != others(g) {
            keep(
                &mut unscaled,
                format!("the properties of {} are not the natural ones", g.id),
            );
        }
        for key in LENGTHS {
            let natural = cells::style_value(&n.style, key);
            let given = cells::style_value(&g.style, key);
            let why = match (&natural, &given) {
                (None, None) => continue,
                (None, Some(v)) => format!(
                    "{} has {key}={v}; the natural style has no {key}, and a key it lacks is not added",
                    g.id
                ),
                (Some(v), None) => format!("{} has no {key}; the natural style has {key}={v}", g.id),
                (Some(a), Some(b)) => match (a.parse::<f64>(), b.parse::<f64>()) {
                    (Ok(a), Ok(b)) if close(b, a * s) => continue,
                    (Err(_), _) if a == b => continue,
                    _ => format!(
                        "the {key} of {} is {b}; natural {a} times the scale {s} is {}",
                        g.id,
                        a.parse::<f64>().map_or(f64::NAN, |a| a * s)
                    ),
                },
            };
            keep(&mut lengths, why);
        }
        let (natural_size, given_size) = (
            cells::font_size(&n.style, n.kind),
            cells::font_size(&g.style, g.kind),
        );
        if !close(given_size, natural_size * s) {
            keep(
                &mut font,
                format!(
                    "the fontSize of {} is {given_size}; natural {natural_size} times the scale {s} is {}",
                    g.id,
                    natural_size * s
                ),
            );
        }
        let (ng, gg) = match (&n.geo, &g.geo) {
            (Some(a), Some(b)) => (a, b),
            (None, None) => continue,
            _ => {
                keep(
                    &mut sized,
                    format!(
                        "{} has a geometry where the natural element has none, or the reverse",
                        g.id
                    ),
                );
                continue;
            }
        };
        if ng.relative != gg.relative {
            keep(
                &mut unscaled,
                format!(
                    "the geometry of {} is relative where the natural one is not, or the reverse",
                    g.id
                ),
            );
            continue;
        }
        let mut place = |what: String, natural: P, given: P, slot: &mut Verdict| {
            if at_top {
                shifts.push((what, given.x - s * natural.x, given.y - s * natural.y));
            } else if !close(given.x, s * natural.x) || !close(given.y, s * natural.y) {
                keep(
                    slot,
                    format!(
                        "{what} is at {},{}; natural {},{} times the scale {s} is {},{}",
                        given.x,
                        given.y,
                        natural.x,
                        natural.y,
                        s * natural.x,
                        s * natural.y
                    ),
                );
            }
        };
        if n.kind == Kind::Shape {
            if !close(gg.w, s * ng.w) || !close(gg.h, s * ng.h) {
                keep(
                    &mut sized,
                    format!(
                        "{} is {} by {}; natural {} by {} times the scale {s} is {} by {}",
                        g.id,
                        gg.w,
                        gg.h,
                        ng.w,
                        ng.h,
                        s * ng.w,
                        s * ng.h
                    ),
                );
            }
            if !ng.relative {
                place(
                    g.id.clone(),
                    P { x: ng.x, y: ng.y },
                    P { x: gg.x, y: gg.y },
                    &mut sized,
                );
            }
        }
        for (what, natural, given) in [
            ("free source end", ng.source_point, gg.source_point),
            ("free target end", ng.target_point, gg.target_point),
        ] {
            match (natural, given) {
                (Some(a), Some(b)) => place(format!("the {what} of {}", g.id), a, b, &mut sized),
                (None, None) => {}
                _ => keep(
                    &mut sized,
                    format!("the {what} of {} is not as in the natural diagram", g.id),
                ),
            }
        }
        if ng.points.len() != gg.points.len() {
            keep(
                &mut sized,
                format!(
                    "{} has {} waypoints, the natural edge {}",
                    g.id,
                    gg.points.len(),
                    ng.points.len()
                ),
            );
        } else {
            for (k, (a, b)) in ng.points.iter().zip(&gg.points).enumerate() {
                place(format!("waypoint {k} of {}", g.id), *a, *b, &mut sized);
            }
        }
        match (ng.offset, gg.offset) {
            (Some(a), Some(b)) => {
                if !close(b.x, s * a.x) || !close(b.y, s * a.y) {
                    keep(
                        &mut sized,
                        format!(
                            "the label offset of {} is {},{}; natural {},{} times the scale {s} is {},{}",
                            g.id,
                            b.x,
                            b.y,
                            a.x,
                            a.y,
                            s * a.x,
                            s * a.y
                        ),
                    );
                }
            }
            (None, None) => {}
            _ => keep(
                &mut sized,
                format!(
                    "the label offset of {} is not as in the natural diagram",
                    g.id
                ),
            ),
        }
    }
    // One scale: every top-level position is moved by the same amount.
    if let Some((first, dx, dy)) = shifts.first() {
        for (what, x, y) in &shifts {
            if !close(*x, *dx) || !close(*y, *dy) {
                keep(
                    &mut sized,
                    format!(
                        "with the scale {s}, {what} is moved by {x},{y} and {first} by {dx},{dy}: the diagram is not scaled as one"
                    ),
                );
                break;
            }
        }
    }
    let wanted = (
        (own_geo.w - nw * s) / 2.0 - s * bx,
        (own_geo.h - nh * s) / 2.0 - s * by,
    );
    let mut centre: Verdict = Ok(());
    for (what, x, y) in &shifts {
        if !close(*x, wanted.0) || !close(*y, wanted.1) {
            centre = Err(format!(
                "{what} is moved by {x},{y}; centring the natural box {nw} by {nh} at {bx},{by}, scaled by {s}, in the block's {} by {} moves it by {},{}",
                own_geo.w, own_geo.h, wanted.0, wanted.1
            ));
            break;
        }
    }
    Fit {
        tree,
        roles,
        scale: sized,
        centre,
        font,
        lengths,
        unscaled,
    }
}

/// The first difference between two lists of cells, by ID.
fn difference(wanted: &[Cell], given: &[Cell]) -> Option<String> {
    for (k, w) in wanted.iter().enumerate() {
        let Some(g) = given.get(k) else {
            return Some(format!("{} is missing", w.id));
        };
        if w.id != g.id {
            return Some(format!("{} is where {} should be", g.id, w.id));
        }
        let same_geo = match (&w.geo, &g.geo) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                let point = |p: Option<P>, q: Option<P>| match (p, q) {
                    (None, None) => true,
                    (Some(p), Some(q)) => close(p.x, q.x) && close(p.y, q.y),
                    _ => false,
                };
                close(a.x, b.x)
                    && close(a.y, b.y)
                    && close(a.w, b.w)
                    && close(a.h, b.h)
                    && a.relative == b.relative
                    && point(a.offset, b.offset)
                    && point(a.source_point, b.source_point)
                    && point(a.target_point, b.target_point)
                    && a.points.len() == b.points.len()
                    && a.points
                        .iter()
                        .zip(&b.points)
                        .all(|(p, q)| point(Some(*p), Some(*q)))
            }
            _ => false,
        };
        let what = if w.parent != g.parent {
            "parent"
        } else if w.label != g.label {
            "label"
        } else if cells::style_entries(&w.style) != cells::style_entries(&g.style) {
            "style"
        } else if w.kind != g.kind {
            "kind"
        } else if w.source != g.source || w.target != g.target {
            "ends"
        } else if (w.visible, w.connectable, w.collapsed) != (g.visible, g.connectable, g.collapsed)
        {
            "flags"
        } else if w.props != g.props {
            "properties"
        } else if !same_geo {
            "geometry"
        } else {
            continue;
        };
        return Some(format!("the {what} of {} differs", w.id));
    }
    given
        .get(wanted.len())
        .map(|extra| format!("{} is one element too many", extra.id))
}

/// "The file form is the expansion, with the source moved out of the label": the
/// block's own attributes, and everything that is not generated as it was.
fn form(input: &File, out: &File, block_id: &str) -> Verdict {
    let was = input.get(block_id).ok_or("the judge's page has no block")?;
    let b = out
        .get(block_id)
        .ok_or_else(|| format!("the block {block_id} is not in the file"))?;
    if !b.label.is_empty() {
        return Err(format!(
            "the block's label is {:?}, not empty",
            b.label.chars().take(60).collect::<String>()
        ));
    }
    let source = cells::representable(&was.label);
    match b.prop(SOURCE) {
        None => return Err("the block has no mermaid-source attribute".to_owned()),
        Some(s) if s != source => {
            return Err(format!(
                "mermaid-source is {:?}, not the source {:?}",
                s.chars().take(80).collect::<String>(),
                source.chars().take(80).collect::<String>()
            ))
        }
        Some(_) => {}
    }
    let mut wanted = was.props.clone();
    let at = wanted
        .iter()
        .position(|(k, _)| k == "mermaid")
        .ok_or("the judge's block has no mermaid property")?;
    wanted.insert(at + 1, (SOURCE.to_owned(), source));
    if b.props != wanted {
        let names = |p: &[(String, String)]| {
            p.iter()
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        return Err(format!(
            "the block's attributes are {}; with mermaid-source immediately after mermaid they are {}",
            names(&b.props),
            names(&wanted)
        ));
    }
    let made = generated(out, block_id);
    let plain = |file: &File, drop: &BTreeSet<String>| -> Vec<Cell> {
        file.cells
            .iter()
            .filter(|c| !drop.contains(&c.id))
            .cloned()
            .map(|mut c| {
                if c.id == block_id {
                    c.label = String::new();
                    c.props.retain(|(k, _)| k != SOURCE);
                }
                c
            })
            .collect()
    };
    match difference(&plain(input, &BTreeSet::new()), &plain(out, &made)) {
        Some(d) => Err(format!("apart from the generated elements, {d}")),
        None => Ok(()),
    }
}

fn unique_ids(out: &File) -> Verdict {
    match out.repeated.first() {
        Some(id) if id.is_empty() => Err("a cell has no ID".to_owned()),
        Some(id) => Err(format!("the ID {id:?} is on more than one cell")),
        None => Ok(()),
    }
}

fn same_bytes(what: &str, first: &[u8], second: &[u8]) -> Verdict {
    if first == second {
        return Ok(());
    }
    Err(format!(
        "{what} ({} and {} bytes; the first difference is at byte {})",
        first.len(),
        second.len(),
        first
            .iter()
            .zip(second)
            .position(|(p, q)| p != q)
            .unwrap_or(first.len().min(second.len()))
    ))
}

// ---------------------------------------------------------------------------
// The matrix: each source at several box sizes.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hide {
    No,
    Invisible,
    Collapsed,
    Layer,
}

#[derive(Clone, Copy)]
struct Variant {
    name: &'static str,
    /// The block's box as factors of the natural size, or as given.
    factors: (f64, f64),
    fixed: Option<(f64, f64)>,
    nested: bool,
    hide: Hide,
    /// Whether the box has a centre the contract's words fix.
    centred: bool,
}

const fn variant(name: &'static str, fw: f64, fh: f64) -> Variant {
    Variant {
        name,
        factors: (fw, fh),
        fixed: None,
        nested: false,
        hide: Hide::No,
        centred: true,
    }
}

const VARIANTS: &[Variant] = &[
    variant("natural", 1.0, 1.0),
    variant("double", 2.0, 2.0),
    variant("wide", 3.2, 1.0),
    variant("tall", 1.0, 2.5),
    variant("small", 0.37, 0.61),
    Variant {
        fixed: Some((640.0, 480.0)),
        ..variant("fixed", 0.0, 0.0)
    },
    Variant {
        fixed: Some((16.0, 9.0)),
        ..variant("tiny", 0.0, 0.0)
    },
    variant("zero-width", 0.0, 1.0),
    variant("zero-height", 1.5, 0.0),
    variant("zero", 0.0, 0.0),
    Variant {
        fixed: Some((-120.0, 80.0)),
        centred: false,
        ..variant("negative", 0.0, 0.0)
    },
    Variant {
        nested: true,
        ..variant("nested", 1.5, 1.25)
    },
    Variant {
        hide: Hide::Invisible,
        ..variant("invisible", 1.4, 1.4)
    },
    Variant {
        hide: Hide::Collapsed,
        nested: true,
        ..variant("collapsed", 0.8, 0.8)
    },
    Variant {
        hide: Hide::Layer,
        ..variant("hidden-layer", 1.2, 0.9)
    },
];

const FIT_AREAS: &[&str] = &[
    "l-tree",
    "l-roles",
    "l-scale",
    "l-centre",
    "l-font",
    "l-lengths",
    "l-unscaled",
    "l-form",
    "l-ids",
    "l-same",
];

fn variant_areas(v: &Variant) -> Vec<&'static str> {
    if v.hide != Hide::No {
        return vec!["l-hidden"];
    }
    FIT_AREAS
        .iter()
        .copied()
        .filter(|a| v.centred || *a != "l-centre")
        .collect()
}

fn variant_page(v: &Variant, source: &str, nat: &Natural) -> File {
    let (w, h) = v
        .fixed
        .unwrap_or((v.factors.0 * nat.bounds.2, v.factors.1 * nat.bounds.3));
    let parent = if v.nested {
        "group"
    } else if v.hide == Hide::Layer {
        "2"
    } else {
        "1"
    };
    let (x, y) = if v.nested {
        (-35.5, 12.25)
    } else {
        (40.0, 60.0)
    };
    let mut b = block("blk", parent, source, x, y, w, h);
    if v.nested {
        b.style = "html=1;fillColor=#ffffff;strokeColor=#000000;".to_owned();
    }
    b.props = vec![
        ("owner".to_owned(), "judge".to_owned()),
        ("mermaid".to_owned(), "block".to_owned()),
        ("note".to_owned(), "kept <&> \"as written\"".to_owned()),
    ];
    if v.hide == Hide::Invisible {
        b.visible = false;
    }
    let mut file = scene(b);
    if v.nested {
        let mut group = shape(
            "group",
            "1",
            "",
            "group;container=1;",
            300.0,
            200.0,
            400.0,
            300.0,
        );
        group.collapsed = v.hide == Hide::Collapsed;
        file.cells.insert(2, group);
    }
    if v.hide == Hide::Layer {
        let mut layer = Cell::new("2", Some("0"), Kind::Structural);
        layer.visible = false;
        file.cells.insert(2, layer);
    }
    file
}

fn matrix(name: String, text: String) -> Unit {
    let mut cases = Vec::new();
    for v in VARIANTS {
        for a in variant_areas(v) {
            cases.push((a, format!("{name}@{}", v.name)));
        }
    }
    let run = move |ctx: &Ctx| -> Vec<Verdict> {
        let nat = ctx.natural(&text, "source");
        let mut out = Vec::new();
        for v in VARIANTS {
            let areas = variant_areas(v);
            let made = nat.as_ref().map_err(Clone::clone).and_then(|nat| {
                let page = variant_page(v, &text, nat);
                let first = ctx.converted(&page, v.name)?;
                let fit = compare(nat, &first.file, "blk");
                Ok((page, first, fit))
            });
            let (page, first, fit) = match made {
                Ok(m) => m,
                Err(e) => {
                    out.extend(areas.iter().map(|_| Err(e.clone())));
                    continue;
                }
            };
            for a in areas {
                out.push(match a {
                    "l-hidden" => fit.all().and_then(|()| form(&page, &first.file, "blk")),
                    "l-tree" => fit.tree.clone(),
                    "l-roles" => fit.roles.clone(),
                    "l-scale" => fit.scale.clone(),
                    "l-centre" => fit.centre.clone(),
                    "l-font" => fit.font.clone(),
                    "l-lengths" => fit.lengths.clone(),
                    "l-unscaled" => fit.unscaled.clone(),
                    "l-form" => form(&page, &first.file, "blk"),
                    "l-ids" => unique_ids(&first.file),
                    _ => ctx
                        .convert(&ctx.path(&format!("{}.in.drawio", v.name)), "again")
                        .and_then(|second| {
                            same_bytes(
                                "the second run wrote a different file",
                                &first.bytes,
                                &second.bytes,
                            )
                        }),
                });
            }
        }
        out
    };
    Unit {
        cases,
        run: Box::new(run),
    }
}

const WIDE_AREAS: &[&str] = &[
    "l-tree",
    "l-roles",
    "l-scale",
    "l-centre",
    "l-font",
    "l-lengths",
];

/// One box per source of the first round's corpus, so that every kind of generated
/// element meets the fit rule.
fn corpus_pass(name: String, text: String) -> Unit {
    const BOXES: &[(f64, f64)] = &[
        (2.0, 2.0),
        (0.5, 0.5),
        (1.7, 1.0),
        (1.0, 2.3),
        (0.8, 1.4),
        (3.0, 0.6),
    ];
    let mut hash: u32 = 2_166_136_261;
    for b in name.bytes() {
        hash = (hash ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    let (fw, fh) = BOXES[hash as usize % BOXES.len()];
    let v = variant("corpus", fw, fh);
    let cases = WIDE_AREAS.iter().map(|a| (*a, name.clone())).collect();
    let run = move |ctx: &Ctx| -> Vec<Verdict> {
        let fit = ctx.natural(&text, "source").and_then(|nat| {
            let first = ctx.converted(&variant_page(&v, &text, &nat), "corpus")?;
            Ok(compare(&nat, &first.file, "blk"))
        });
        match fit {
            Err(e) => WIDE_AREAS.iter().map(|_| Err(e.clone())).collect(),
            Ok(f) => vec![f.tree, f.roles, f.scale, f.centre, f.font, f.lengths],
        }
    };
    Unit {
        cases,
        run: Box::new(run),
    }
}

/// A page with one block at 1.5 times the natural size, and its natural diagram.
fn fitted(ctx: &Ctx, source: &str) -> Result<(Natural, File), String> {
    let nat = ctx.natural(source, "source")?;
    let page = scene(block(
        "blk",
        "1",
        source,
        40.0,
        60.0,
        1.5 * nat.bounds.2,
        1.5 * nat.bounds.3,
    ));
    Ok((nat, page))
}

// ---------------------------------------------------------------------------
// Refused sources.

/// The one generated element of a block whose source is refused.
fn error_element(out: &File, block_id: &str, source: &str, line: u64, message: &str) -> Verdict {
    let b = out
        .get(block_id)
        .ok_or_else(|| format!("the block {block_id} is not in the file"))?;
    let own = out.children(block_id);
    let made: Vec<&&Cell> = own.iter().filter(|c| c.role().is_some()).collect();
    let all = generated(out, block_id);
    if made.len() != 1 || all.len() != 1 {
        return Err(format!(
            "{} generated elements for a refused source, not one",
            all.len()
        ));
    }
    let e = made[0];
    if e.role() != Some("error") {
        return Err(format!(
            "the generated element has the role {:?}, not error",
            e.role()
        ));
    }
    if e.kind != Kind::Shape {
        return Err("the error element is not a shape".to_owned());
    }
    if own.first().map(|c| c.id.as_str()) != Some(e.id.as_str()) {
        return Err("the error element comes after an ordinary child".to_owned());
    }
    let (bg, eg) = (
        b.geo.clone().unwrap_or_default(),
        e.geo.clone().unwrap_or_default(),
    );
    if eg.relative
        || !close(eg.x, 0.0)
        || !close(eg.y, 0.0)
        || !close(eg.w, bg.w)
        || !close(eg.h, bg.h)
    {
        return Err(format!(
            "the error element is {} by {} at {},{} in a block of {} by {}: it does not fill the block's box",
            eg.w, eg.h, eg.x, eg.y, bg.w, bg.h
        ));
    }
    if cells::style_value(&e.style, "html").as_deref() == Some("1") {
        return Err("the error element's label is HTML (html=1), not plain text".to_owned());
    }
    let first: String = source.chars().take(2000).collect();
    let wanted = format!("line {line}: {message}\n{first}");
    if e.label != wanted {
        let shown = |s: &str| s.chars().take(90).collect::<String>();
        let at = e
            .label
            .chars()
            .zip(wanted.chars())
            .position(|(a, b)| a != b)
            .unwrap_or(e.label.chars().count().min(wanted.chars().count()));
        return Err(format!(
            "the label begins {:?}, not {:?} (they part at character {at}; the label has {} characters, the text wanted {})",
            shown(&e.label),
            shown(&wanted),
            e.label.chars().count(),
            wanted.chars().count()
        ));
    }
    Ok(())
}

fn no_error_element(out: &File, block_id: &str) -> Verdict {
    let all = generated(out, block_id);
    if all
        .iter()
        .any(|id| out.get(id).is_some_and(|c| c.role() == Some("error")))
    {
        return Err("an error element for a source that mermaid --structure accepts".to_owned());
    }
    Ok(())
}

/// A source in a block of 320 by 200: the error element when `mermaid --structure`
/// refuses the source, none when it accepts it.
fn refused_in_block(ctx: &Ctx, source: &str) -> Verdict {
    let page = scene(block("blk", "1", source, 40.0, 60.0, 320.0, 200.0));
    let out = ctx.converted(&page, "refused")?;
    match ctx.refusal(source, "source")? {
        Some((line, message)) => error_element(&out.file, "blk", source, line, &message),
        None => no_error_element(&out.file, "blk"),
    }
}

/// A flowchart of exactly `bytes` bytes: two nodes and comment lines.
fn padded(bytes: usize, filler: char) -> String {
    let mut s = String::from("flowchart TD\n    A[Start] --> B[End]\n");
    let width = filler.len_utf8();
    while s.len() + 4 + 60 * width < bytes {
        s.push_str("%% ");
        s.extend(std::iter::repeat_n(filler, 60));
        s.push('\n');
    }
    s.push_str("%% ");
    while s.len() + width <= bytes {
        s.push(filler);
    }
    while s.len() < bytes {
        s.push('x');
    }
    s
}

fn too_long(ctx: &Ctx, source: &str) -> Verdict {
    let page = scene(block("blk", "1", source, 40.0, 60.0, 320.0, 200.0));
    let out = ctx.converted(&page, "long")?;
    error_element(&out.file, "blk", source, 1, "source too long")
}

fn not_too_long(ctx: &Ctx, source: &str) -> Verdict {
    let (nat, page) = fitted(ctx, source)?;
    let out = ctx.converted(&page, "limit")?;
    compare(&nat, &out.file, "blk").all()
}

// ---------------------------------------------------------------------------
// Reading the file form.

const READ_SOURCE: &str = "flowchart LR\n    in[Read] --> out[Write]\n    subgraph box [Kept]\n        out --> done((Done))\n    end\n";

fn marked(id: &str, parent: &str, role: &str, label: &str, x: f64) -> Cell {
    let mut c = shape(id, parent, label, BOX, x, 7.0, 50.0, 25.0);
    c.props = vec![("mermaid".to_owned(), role.to_owned())];
    c
}

/// A file form as another editor might leave it: the block with its source in
/// `mermaid-source`, generated shapes that no longer match the source, shapes drawn
/// into them, ordinary children, and edges from outside to each of these.
fn stale() -> File {
    let mut b = block("blk", "1", "", 40.0, 60.0, 360.0, 220.0);
    b.props.push((SOURCE.to_owned(), READ_SOURCE.to_owned()));
    let mut cells = base();
    cells.push(b);
    cells.push(marked("old-node", "blk", "node:zz", "STALE", 10.0));
    let mut container = marked("old-group", "blk", "subgraph:q", "STALE GROUP", 90.0);
    container.style = "container=1;".to_owned();
    cells.push(container);
    cells.push(marked(
        "old-inner",
        "old-group",
        "node:inner",
        "STALE INNER",
        5.0,
    ));
    cells.push(shape(
        "drawn-in",
        "old-group",
        "DRAWN IN",
        BOX,
        3.0,
        3.0,
        20.0,
        10.0,
    ));
    cells.push(shape(
        "drawn-in-kid",
        "drawn-in",
        "DRAWN IN KID",
        BOX,
        1.0,
        1.0,
        5.0,
        5.0,
    ));
    cells.push(shape("kid", "blk", "kid", BOX, 4.0, 4.0, 24.0, 16.0));
    cells.push(shape(
        "kid-kid",
        "kid",
        "kid of kid",
        BOX,
        2.0,
        2.0,
        10.0,
        8.0,
    ));
    cells.push(marked("deep", "kid", "node:deep", "STALE DEEP", 1.0));
    for (k, id) in ["a", "b", "c", "d", "e", "f"].iter().enumerate() {
        cells.push(shape(
            &format!("out-{id}"),
            "1",
            id,
            BOX,
            500.0,
            40.0 * k as f64,
            40.0,
            20.0,
        ));
    }
    cells.push(edge("to-direct", "1", Some("out-a"), Some("old-node")));
    cells.push(edge("from-nested", "1", Some("old-inner"), Some("out-b")));
    cells.push(edge("to-drawn-in", "1", Some("out-c"), Some("drawn-in")));
    cells.push(edge("to-ordinary", "1", Some("out-d"), Some("kid")));
    cells.push(edge("both-ends", "1", Some("old-node"), Some("old-inner")));
    cells.push(edge("to-deep", "1", Some("out-f"), Some("deep")));
    cells.push(edge("to-block", "1", Some("out-e"), Some("blk")));
    File::new(cells)
}

const STALE_IDS: &[&str] = &[
    "STALE",
    "STALE GROUP",
    "STALE INNER",
    "DRAWN IN",
    "DRAWN IN KID",
    "STALE DEEP",
];

fn ends(out: &File, id: &str, source: &str, target: &str) -> Verdict {
    let e = out
        .get(id)
        .ok_or_else(|| format!("the edge {id} is gone"))?;
    if e.source.as_deref() != Some(source) || e.target.as_deref() != Some(target) {
        return Err(format!(
            "the edge {id} runs from {:?} to {:?}, not from {source} to {target}",
            e.source, e.target
        ));
    }
    Ok(())
}

fn reading() -> Vec<Unit> {
    let stale_cases: Vec<(&'static str, String)> = [
        ("l-read", "stale-shapes-replaced"),
        ("l-read", "drawn-into-generated-dropped"),
        ("l-read", "marked-under-ordinary-dropped"),
        ("l-read", "ordinary-children-kept"),
        ("l-repoint", "to-generated"),
        ("l-repoint", "from-nested-generated"),
        ("l-repoint", "to-shape-under-generated"),
        ("l-repoint", "both-ends"),
        ("l-repoint", "to-marked-under-ordinary"),
        ("l-repoint", "to-ordinary-child-stays"),
        ("l-repoint", "to-block-stays"),
    ]
    .iter()
    .map(|(a, n)| (*a, (*n).to_owned()))
    .collect();
    let count = stale_cases.len();
    let from_stale = Unit {
        cases: stale_cases,
        run: Box::new(move |ctx| {
            let made = ctx
                .natural(READ_SOURCE, "source")
                .and_then(|nat| Ok((nat, ctx.converted(&stale(), "stale")?)));
            let (nat, out) = match made {
                Ok(m) => m,
                Err(e) => return (0..count).map(|_| Err(e.clone())).collect(),
            };
            let out = &out.file;
            let gone = |label: &str| -> Verdict {
                match out.cells.iter().find(|c| c.label == label) {
                    Some(c) => Err(format!(
                        "the shape {:?} ({}) is still in the file",
                        label, c.id
                    )),
                    None => Ok(()),
                }
            };
            let kept = || -> Verdict {
                let was = stale();
                for id in ["kid", "kid-kid"] {
                    let (a, b) = (was.get(id), out.get(id));
                    if a != b {
                        return Err(format!("the ordinary child {id} is gone or changed"));
                    }
                }
                Ok(())
            };
            vec![
                compare(&nat, out, "blk")
                    .all()
                    .and_then(|()| STALE_IDS[..3].iter().try_for_each(|l| gone(l))),
                gone("DRAWN IN").and_then(|()| gone("DRAWN IN KID")),
                gone("STALE DEEP"),
                kept(),
                ends(out, "to-direct", "out-a", "blk"),
                ends(out, "from-nested", "blk", "out-b"),
                ends(out, "to-drawn-in", "out-c", "blk"),
                ends(out, "both-ends", "blk", "blk"),
                ends(out, "to-deep", "out-f", "blk"),
                ends(out, "to-ordinary", "out-d", "kid"),
                ends(out, "to-block", "out-e", "blk"),
            ]
        }),
    };
    vec![
        from_stale,
        one("l-read", "label-restored", |ctx| {
            // A splice at the end of the source only lands there if reading gave
            // the label back.
            let input = ctx.put_file("stale.in.drawio", &stale())?;
            let added = "    done --> more[More]\n";
            let at = READ_SOURCE.chars().count();
            let ops = serde_json::json!([{"SpliceLabel": {"page": "p1", "id": "blk", "at": at, "delete": 0, "insert": added}}]);
            let out = ctx.applied(&input, &ops, "spliced")?;
            let wanted = format!("{READ_SOURCE}{added}");
            let b = out.file.get("blk").ok_or("the block is gone")?;
            if b.prop(SOURCE) != Some(wanted.as_str()) {
                return Err(format!(
                    "after a splice at the end of the source, mermaid-source is {:?}",
                    b.prop(SOURCE)
                ));
            }
            let nat = ctx.natural(&wanted, "wanted")?;
            compare(&nat, &out.file, "blk").all()
        }),
        one("l-read", "label-beside-source", |ctx| {
            let mut page = stale();
            if let Some(b) = page.get_mut("blk") {
                b.label = "left behind by another editor".to_owned();
            }
            let out = ctx.converted(&page, "label")?;
            let b = out.file.get("blk").ok_or("the block is gone")?;
            if !b.label.is_empty() || b.prop(SOURCE) != Some(READ_SOURCE) {
                return Err(format!(
                    "the block's label is {:?} and mermaid-source {:?}; the source is the attribute's value",
                    b.label,
                    b.prop(SOURCE)
                ));
            }
            let nat = ctx.natural(READ_SOURCE, "source")?;
            compare(&nat, &out.file, "blk").all()
        }),
        one("l-read", "source-without-shapes", |ctx| {
            let mut b = block("blk", "1", "", 40.0, 60.0, 360.0, 220.0);
            b.props.push((SOURCE.to_owned(), READ_SOURCE.to_owned()));
            let mut cells = base();
            cells.push(b);
            let out = ctx.converted(&File::new(cells), "bare")?;
            let nat = ctx.natural(READ_SOURCE, "source")?;
            compare(&nat, &out.file, "blk").all()
        }),
        one("l-read", "block-without-source-attribute", |ctx| {
            let (nat, page) = fitted(ctx, READ_SOURCE)?;
            let out = ctx.converted(&page, "model")?;
            compare(&nat, &out.file, "blk")
                .all()
                .and_then(|()| form(&page, &out.file, "blk"))
        }),
        one("l-read", "detach-of-a-stale-file", |ctx| {
            let input = ctx.put_file("stale.in.drawio", &stale())?;
            let out = ctx.applied(&input, &detach_ops("blk"), "detached")?;
            let nat = ctx.natural(READ_SOURCE, "source")?;
            compare(&nat, &out.file, "blk").all()?;
            match out
                .file
                .cells
                .iter()
                .find(|c| STALE_IDS.contains(&c.label.as_str()))
            {
                Some(c) => Err(format!("the stale shape {:?} was detached", c.label)),
                None => Ok(()),
            }
        }),
    ]
}

/// "Changes made to the generated shapes in another editor are not kept."
fn not_kept(ctx: &Ctx, source: &str) -> Verdict {
    let (_, page) = fitted(ctx, source)?;
    let first = ctx.converted(&page, "first")?;
    let made = generated(&first.file, "blk");
    let mut edited = first.file.clone();
    let ids: Vec<String> = edited
        .cells
        .iter()
        .filter(|c| made.contains(&c.id))
        .map(|c| c.id.clone())
        .collect();
    let Some(moved) = ids.first() else {
        return Err("the block has no generated elements to change".to_owned());
    };
    if let Some(c) = edited.get_mut(moved) {
        c.label = "changed elsewhere".to_owned();
        c.style = cells::with_style(&c.style, "fontSize", "99");
        c.style = cells::with_style(&c.style, "fillColor", "#ff0000");
        if let Some(g) = &mut c.geo {
            g.x += 50.0;
            g.y -= 20.0;
            g.w += 33.0;
        }
    }
    // The last generated element that nothing else hangs on is deleted.
    let leaf = ids.iter().rev().find(|id| {
        *id != moved
            && edited.children(id).is_empty()
            && !edited
                .cells
                .iter()
                .any(|c| c.source.as_ref() == Some(*id) || c.target.as_ref() == Some(*id))
    });
    if let Some(leaf) = leaf.cloned() {
        edited.cells.retain(|c| c.id != leaf);
    }
    let at = edited.index(moved).unwrap_or(edited.cells.len());
    edited.cells.insert(
        at,
        marked(
            "added-elsewhere",
            "blk",
            "node:added",
            "added elsewhere",
            3.0,
        ),
    );
    let second = ctx.converted(&edited, "second")?;
    match difference(&first.file.cells, &second.file.cells) {
        Some(d) => Err(format!(
            "after changes to the generated shapes, {d} from the file Diagrove wrote first"
        )),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Round trips.

fn round_trip(ctx: &Ctx, what: &str, written: &Written) -> Verdict {
    let again = ctx.convert(&written.path, &format!("{what}.again"))?;
    same_bytes(
        &format!("converting {what} that Diagrove wrote gives a different file"),
        &written.bytes,
        &again.bytes,
    )?;
    let none = ctx.applied(
        &written.path,
        &serde_json::json!([]),
        &format!("{what}.no-ops"),
    )?;
    same_bytes(
        &format!("applying no operations to {what} that Diagrove wrote gives a different file"),
        &written.bytes,
        &none.bytes,
    )
}

// ---------------------------------------------------------------------------
// `mermaid --block`.

fn block_command(ctx: &Ctx, source: &str) -> Verdict {
    let at = ctx.put("source.mmd", source)?;
    let nat = ctx.natural_at(&at, "source")?;
    if nat.has_block {
        return Err("mermaid -o (without --block) wrote a live block".to_owned());
    }
    let out = ctx.block(&at, "source")?;
    let file = &out.file;
    unique_ids(file)?;
    if file.pages != 1 {
        return Err(format!("{} pages, not one", file.pages));
    }
    let b = file.get("block").ok_or("no element has the ID block")?;
    if !b.is_block() {
        return Err("the element block is not a shape whose mermaid is block".to_owned());
    }
    let made = generated(file, "block");
    let others: Vec<&Cell> = file
        .cells
        .iter()
        .filter(|c| c.id != "block" && !made.contains(&c.id))
        .collect();
    let roots: Vec<&&Cell> = others.iter().filter(|c| c.parent.is_none()).collect();
    let layers: Vec<&&Cell> = others
        .iter()
        .filter(|c| {
            c.parent.is_some() && c.parent.as_deref() == roots.first().map(|r| r.id.as_str())
        })
        .collect();
    if others.len() != 2 || roots.len() != 1 || layers.len() != 1 {
        return Err(format!(
            "besides the block and its generated elements the page has {} cells, not a root and one layer",
            others.len()
        ));
    }
    if b.parent.as_deref() != Some(layers[0].id.as_str()) {
        return Err("the block is not on the layer".to_owned());
    }
    let g = b.geo.clone().unwrap_or_default();
    if !close(g.x, 0.0) || !close(g.y, 0.0) {
        return Err(format!("the block is at {},{}, not 0,0", g.x, g.y));
    }
    if !close(g.w, nat.bounds.2) || !close(g.h, nat.bounds.3) {
        return Err(format!(
            "the block is {} by {}; the natural box is {} by {}",
            g.w, g.h, nat.bounds.2, nat.bounds.3
        ));
    }
    if cells::style_entries(&b.style) != cells::style_entries(EDITOR_STYLE) {
        return Err(format!(
            "the block's style is {:?}, not {EDITOR_STYLE:?}",
            b.style
        ));
    }
    let held = match b.prop(SOURCE) {
        Some(s) => s,
        None => b.label.as_str(),
    };
    if held.trim_end() != source.trim_end() {
        return Err(format!(
            "the block's source is {:?}, not the file's text",
            held.chars().take(80).collect::<String>()
        ));
    }
    if b.prop(SOURCE).is_some() {
        if !b.label.is_empty() {
            return Err("the block has mermaid-source and a label".to_owned());
        }
        compare(&nat, file, "block").all()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Operations.

fn expect_expansion(ctx: &Ctx, out: &File, source: &str, tag: &str) -> Verdict {
    let b = out.get("blk").ok_or("the block is not in the file")?;
    if !b.is_block() || !b.label.is_empty() || b.prop(SOURCE) != Some(source) {
        return Err(format!(
            "the block is not in its file form with the source {:?} (label {:?}, mermaid {:?}, mermaid-source {:?})",
            source.chars().take(50).collect::<String>(),
            b.label.chars().take(50).collect::<String>(),
            b.role(),
            b.prop(SOURCE).map(|s| s.chars().take(50).collect::<String>())
        ));
    }
    let nat = ctx.natural(source, tag)?;
    compare(&nat, out, "blk").all()
}

const OPS_A: &str = "flowchart TD\n    A[Start] --> B[End]";
const OPS_B: &str = "sequenceDiagram\n    Ann->>Bo: one\n    Bo-->>Ann: two\n";
const OPS_BAD: &str = "flowchart TD\n    A[Start --> B\n";

fn create_op(source: &str, w: f64, h: f64) -> serde_json::Value {
    serde_json::json!({"CreateElement": {"page": "p1", "id": "blk", "parent": "1", "init": {
        "kind": "Shape", "label": source, "style": EDITOR_STYLE,
        "geometry": {"x": 30, "y": 50, "width": w, "height": h},
        "properties": [["mermaid", "block"]]}}})
}

fn operations() -> Vec<Unit> {
    let plain = |source: &str| scene(block("blk", "1", source, 40.0, 60.0, 300.0, 240.0));
    vec![
        one("l-ops", "create-flowchart", |ctx| {
            let input = ctx.put_file("empty.drawio", &File::new(base()))?;
            let out = ctx.applied(
                &input,
                &serde_json::json!([create_op(OPS_A, 260.0, 300.0)]),
                "made",
            )?;
            expect_expansion(ctx, &out.file, OPS_A, "a")
        }),
        one("l-ops", "create-sequence", |ctx| {
            let input = ctx.put_file("empty.drawio", &File::new(base()))?;
            let out = ctx.applied(
                &input,
                &serde_json::json!([create_op(OPS_B, 500.0, 200.0)]),
                "made",
            )?;
            expect_expansion(ctx, &out.file, OPS_B, "b")
        }),
        one("l-ops", "create-then-edge", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops = serde_json::json!([{"CreateElement": {"page": "p1", "id": "wire", "parent": "1", "init": {
                "kind": "Edge", "style": "endArrow=classic;", "geometry": {"relative": true},
                "source": "before", "target": "blk"}}}]);
            let out = ctx.applied(&input, &ops, "wired")?;
            ends(&out.file, "wire", "before", "blk")?;
            expect_expansion(ctx, &out.file, OPS_A, "a")
        }),
        one("l-ops", "set-label", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops = serde_json::json!([{"SetLabel": {"page": "p1", "id": "blk", "text": OPS_B}}]);
            let out = ctx.applied(&input, &ops, "set")?;
            expect_expansion(ctx, &out.file, OPS_B, "b")
        }),
        one("l-ops", "set-label-on-file-form", move |ctx| {
            let first = ctx.converted(&plain(OPS_A), "first")?;
            let ops = serde_json::json!([{"SetLabel": {"page": "p1", "id": "blk", "text": OPS_B}}]);
            let out = ctx.applied(&first.path, &ops, "set")?;
            expect_expansion(ctx, &out.file, OPS_B, "b")
        }),
        one("l-ops", "splice-label", move |ctx| {
            let source = "flowchart TD\n    A[D\u{e9}but] --> B[End]";
            let input = ctx.put_file("page.drawio", &plain(source))?;
            // Characters, not bytes: the insertion goes after the accented letter.
            let at = source.chars().position(|c| c == ']').ok_or("no bracket")?;
            let ops = serde_json::json!([{"SpliceLabel": {"page": "p1", "id": "blk", "at": at, "delete": 0, "insert": " and more"}}]);
            let out = ctx.applied(&input, &ops, "spliced")?;
            let wanted = "flowchart TD\n    A[D\u{e9}but and more] --> B[End]";
            expect_expansion(ctx, &out.file, wanted, "wanted")
        }),
        one("l-ops", "resize", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops = serde_json::json!([{"Resize": {"page": "p1", "id": "blk", "to": {"x": 5, "y": 7, "width": 90, "height": 410}}}]);
            let out = ctx.applied(&input, &ops, "resized")?;
            let g = out
                .file
                .get("blk")
                .and_then(|b| b.geo.clone())
                .unwrap_or_default();
            if !(close(g.x, 5.0) && close(g.y, 7.0) && close(g.w, 90.0) && close(g.h, 410.0)) {
                return Err(format!(
                    "after Resize the block is {} by {} at {},{}",
                    g.w, g.h, g.x, g.y
                ));
            }
            expect_expansion(ctx, &out.file, OPS_A, "a")
        }),
        one("l-ops", "move", move |ctx| {
            let page = plain(OPS_A);
            let before = ctx.converted(&page, "before")?;
            let ops = serde_json::json!([{"Move": {"page": "p1", "id": "blk", "to": {"x": -300, "y": 900}}}]);
            let after = ctx.applied(&ctx.path("before.in.drawio"), &ops, "moved")?;
            let inside = |f: &File| -> Vec<Cell> {
                let made = generated(f, "blk");
                f.cells
                    .iter()
                    .filter(|c| made.contains(&c.id))
                    .cloned()
                    .collect()
            };
            match difference(&inside(&before.file), &inside(&after.file)) {
                Some(d) => Err(format!("after Move, {d} among the generated elements")),
                None => Ok(()),
            }
        }),
        one("l-ops", "set-property-makes-a-block", |ctx| {
            let mut cells = base();
            cells.push(shape(
                "blk",
                "1",
                OPS_A,
                EDITOR_STYLE,
                20.0,
                20.0,
                200.0,
                200.0,
            ));
            let input = ctx.put_file("page.drawio", &File::new(cells))?;
            let ops = serde_json::json!([{"SetProperty": {"page": "p1", "id": "blk", "key": "mermaid", "value": "block"}}]);
            let out = ctx.applied(&input, &ops, "marked")?;
            expect_expansion(ctx, &out.file, OPS_A, "a")
        }),
        one("l-ops", "delete", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops = serde_json::json!([{"DeleteElements": {"page": "p1", "ids": ["blk"], "include_edges": true}}]);
            let out = ctx.applied(&input, &ops, "deleted")?;
            match out
                .file
                .cells
                .iter()
                .find(|c| c.id == "blk" || c.role().is_some())
            {
                Some(c) => Err(format!(
                    "after the block is deleted, {} is still in the file",
                    c.id
                )),
                None => Ok(()),
            }
        }),
        one("l-ops", "set-label-refused-source", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops =
                serde_json::json!([{"SetLabel": {"page": "p1", "id": "blk", "text": OPS_BAD}}]);
            let out = ctx.applied(&input, &ops, "set")?;
            match ctx.refusal(OPS_BAD, "bad")? {
                Some((line, message)) => error_element(&out.file, "blk", OPS_BAD, line, &message),
                None => Err("mermaid --structure accepts the judge's refused source".to_owned()),
            }
        }),
        one("l-ops", "create-refused-source", |ctx| {
            let input = ctx.put_file("empty.drawio", &File::new(base()))?;
            let out = ctx.applied(
                &input,
                &serde_json::json!([create_op(OPS_BAD, 260.0, 300.0)]),
                "made",
            )?;
            match ctx.refusal(OPS_BAD, "bad")? {
                Some((line, message)) => error_element(&out.file, "blk", OPS_BAD, line, &message),
                None => Err("mermaid --structure accepts the judge's refused source".to_owned()),
            }
        }),
        one("l-ops", "splice-into-refused-source", move |ctx| {
            let input = ctx.put_file("page.drawio", &plain(OPS_A))?;
            let ops = serde_json::json!([{"SpliceLabel": {"page": "p1", "id": "blk", "at": 0, "delete": 4, "insert": "%%%%"}}]);
            let out = ctx.applied(&input, &ops, "spliced")?;
            let wanted = format!("%%%%{}", &OPS_A[4..]);
            let b = out.file.get("blk").ok_or("the block is gone")?;
            if b.prop(SOURCE) != Some(wanted.as_str()) {
                return Err(format!(
                    "mermaid-source is {:?} after the splice",
                    b.prop(SOURCE)
                ));
            }
            Ok(())
        }),
    ]
}

// ---------------------------------------------------------------------------
// Detach.

/// The block's file form and its detached form, from one page.
fn detached(ctx: &Ctx, source: &str) -> Result<(File, Written, Written), String> {
    let (_, mut page) = fitted(ctx, source)?;
    if let Some(b) = page.get_mut("blk") {
        b.style = "rounded=1;fillColor=#fff2cc;strokeColor=#d6b656;".to_owned();
        b.props = vec![
            ("owner".to_owned(), "judge".to_owned()),
            ("mermaid".to_owned(), "block".to_owned()),
            ("note".to_owned(), "kept".to_owned()),
        ];
    }
    let form = ctx.converted(&page, "form")?;
    let out = ctx.applied(&ctx.path("form.in.drawio"), &detach_ops("blk"), "detached")?;
    Ok((page, form, out))
}

fn detach_block(page: &File, out: &File) -> Verdict {
    unique_ids(out)?;
    let was = page.get("blk").ok_or("the judge's page has no block")?;
    let b = out
        .get("blk")
        .ok_or("no element has the block's ID after the detach")?;
    if !b.label.is_empty() {
        return Err(format!(
            "the label is {:?}, not empty",
            b.label.chars().take(60).collect::<String>()
        ));
    }
    if b.prop("mermaid").is_some() {
        return Err(format!(
            "the mermaid property is still there ({:?})",
            b.prop("mermaid")
        ));
    }
    if b.prop(SOURCE).is_some() {
        return Err("the mermaid-source attribute is still there".to_owned());
    }
    let mut wanted = was.clone();
    wanted.label = String::new();
    wanted.props.retain(|(k, _)| k != "mermaid");
    if let Some(d) = difference(std::slice::from_ref(&wanted), std::slice::from_ref(b)) {
        return Err(format!(
            "{d} (the block keeps its geometry, style and other properties)"
        ));
    }
    ends(out, "link", "after", "blk")?;
    for id in ["kid", "kid-edge", "before", "after"] {
        if page.get(id) != out.get(id) {
            return Err(format!("{id}, which is not generated, is gone or changed"));
        }
    }
    Ok(())
}

/// "the file differs from the block's file form only in the block's two attributes".
fn detach_children(form: &File, out: &File) -> Verdict {
    let made = generated(form, "blk");
    if made.is_empty() {
        return Err("the file form has no generated elements".to_owned());
    }
    let strip = |f: &File| -> Vec<Cell> {
        f.cells
            .iter()
            .cloned()
            .map(|mut c| {
                if c.id == "blk" {
                    c.props.retain(|(k, _)| k != "mermaid" && k != SOURCE);
                    c.label = String::new();
                }
                c
            })
            .collect()
    };
    match difference(&strip(form), &strip(out)) {
        Some(d) => Err(format!(
            "{d} between the block's file form and the detached file"
        )),
        None => Ok(()),
    }
}

fn refused_detach(ctx: &Ctx, page: &File, ops: &serde_json::Value, index: usize) -> Verdict {
    let input = ctx.put_file("page.drawio", page)?;
    let (ran, out) = ctx.apply(&input, ops, "refused")?;
    if ran.timed_out || ran.status != Some(2) {
        return Err(format!("{}, not exit status 2", ran.describe()));
    }
    if out.exists() {
        return Err("a refused Detach wrote the file".to_owned());
    }
    let wanted = format!("operation {index} (Detach) refused");
    if !ran.stderr_text().contains(&wanted) {
        return Err(format!(
            "standard error is {:?}; it does not say {wanted:?}",
            ran.stderr_text().trim_end()
        ));
    }
    Ok(())
}

fn detach_refusals() -> Vec<Unit> {
    let plain = |source: &str| scene(block("blk", "1", source, 40.0, 60.0, 300.0, 240.0));
    vec![
        one("l-detach-refused", "ordinary-shape", move |ctx| {
            refused_detach(ctx, &plain(OPS_A), &detach_ops("before"), 0)
        }),
        one("l-detach-refused", "edge", move |ctx| {
            refused_detach(ctx, &plain(OPS_A), &detach_ops("link"), 0)
        }),
        one("l-detach-refused", "ordinary-child", move |ctx| {
            refused_detach(ctx, &plain(OPS_A), &detach_ops("kid"), 0)
        }),
        one("l-detach-refused", "layer", move |ctx| {
            refused_detach(ctx, &plain(OPS_A), &detach_ops("1"), 0)
        }),
        one("l-detach-refused", "no-such-element", move |ctx| {
            refused_detach(ctx, &plain(OPS_A), &detach_ops("nobody"), 0)
        }),
        one("l-detach-refused", "twice", move |ctx| {
            let ops = serde_json::json!([
                {"Detach": {"page": "p1", "id": "blk"}},
                {"Detach": {"page": "p1", "id": "blk"}}
            ]);
            refused_detach(ctx, &plain(OPS_A), &ops, 1)
        }),
        one(
            "l-detach-refused",
            "shape-with-another-mermaid-value",
            |ctx| {
                let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
                if let Some(b) = page.get_mut("blk") {
                    b.props = vec![("mermaid".to_owned(), "node:a".to_owned())];
                }
                refused_detach(ctx, &page, &detach_ops("blk"), 0)
            },
        ),
        one("l-detach-refused", "refused-source", move |ctx| {
            refused_detach(ctx, &plain(OPS_BAD), &detach_ops("blk"), 0)
        }),
        one("l-detach-refused", "unsupported-source", move |ctx| {
            refused_detach(
                ctx,
                &plain("pie title Pets\n    \"Dogs\" : 3\n"),
                &detach_ops("blk"),
                0,
            )
        }),
        one("l-detach-refused", "empty-source", move |ctx| {
            refused_detach(ctx, &plain(""), &detach_ops("blk"), 0)
        }),
        one("l-detach-refused", "source-too-long", move |ctx| {
            refused_detach(
                ctx,
                &plain(&padded(SOURCE_LIMIT + 1, 'p')),
                &detach_ops("blk"),
                0,
            )
        }),
        one("l-detach-refused", "after-set-label-refused", move |ctx| {
            let ops = serde_json::json!([
                {"SetLabel": {"page": "p1", "id": "blk", "text": OPS_BAD}},
                {"Detach": {"page": "p1", "id": "blk"}}
            ]);
            refused_detach(ctx, &plain(OPS_A), &ops, 1)
        }),
    ]
}

// ---------------------------------------------------------------------------
// Pictures.

fn same_picture(what: &str, a: &Picture, b: &Picture) -> Verdict {
    if (a.width, a.height) != (b.width, b.height) {
        return Err(format!(
            "{what}: the pictures are {} by {} and {} by {}",
            a.width, a.height, b.width, b.height
        ));
    }
    let differing = a
        .pixels
        .chunks(4)
        .zip(b.pixels.chunks(4))
        .filter(|(p, q)| p != q)
        .count();
    if differing > 0 {
        return Err(format!("{what}: {differing} pixels differ"));
    }
    Ok(())
}

/// The page with the block as an ordinary shape that has no diagram.
fn without_diagram(page: &File) -> File {
    let mut plain = page.clone();
    if let Some(b) = plain.get_mut("blk") {
        b.label = String::new();
        b.props.retain(|(k, _)| k != "mermaid");
    }
    plain
}

fn pictures(name: String, text: String) -> Unit {
    let cases = ["detached", "file-form", "not-an-empty-box"]
        .iter()
        .map(|v| ("l-picture", format!("{name}@{v}")))
        .collect();
    Unit {
        cases,
        run: Box::new(move |ctx| {
            let made = detached(ctx, &text).and_then(|(page, form, out)| {
                let of_block = ctx.export(&ctx.path("form.in.drawio"), "block")?;
                Ok((page, form, out, of_block))
            });
            let (page, form, out, of_block) = match made {
                Ok(m) => m,
                Err(e) => return vec![Err(e.clone()), Err(e.clone()), Err(e)],
            };
            let empty = ctx
                .put_file("empty.drawio", &without_diagram(&page))
                .and_then(|at| ctx.export(&at, "empty"));
            vec![
                ctx.export(&out.path, "detached").and_then(|p| {
                    same_picture("the page before the detach and after it", &of_block, &p)
                }),
                ctx.export(&form.path, "form").and_then(|p| {
                    same_picture("the block as the document holds it and its file form", &of_block, &p)
                }),
                empty.and_then(|e| {
                    match same_picture("", &of_block, &e) {
                        Ok(()) => Err("the picture of the page is that of the page with an empty box in the block's place: the diagram is not drawn".to_owned()),
                        Err(_) => Ok(()),
                    }
                }),
            ]
        }),
    }
}

// ---------------------------------------------------------------------------
// IDs.

fn id_cases() -> Vec<Unit> {
    vec![
        one("l-ids", "two-blocks-one-source", |ctx| {
            let nat = ctx.natural(OPS_A, "a")?;
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 200.0, 200.0));
            page.cells
                .push(block("blk2", "1", OPS_A, 400.0, 60.0, 150.0, 300.0));
            let out = ctx.converted(&page, "two")?;
            unique_ids(&out.file)?;
            compare(&nat, &out.file, "blk").all()?;
            compare(&nat, &out.file, "blk2").all()
        }),
        one("l-ids", "taken-by-ordinary-elements", |ctx| {
            // The IDs a first run gives are then given to ordinary shapes.
            let nat = ctx.natural(OPS_A, "a")?;
            let page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 200.0, 200.0));
            let first = ctx.converted(&page, "first")?;
            let taken = generated(&first.file, "blk");
            let mut crowded = page.clone();
            for (k, id) in taken.iter().enumerate() {
                crowded.cells.push(shape(
                    id,
                    "1",
                    "squatter",
                    BOX,
                    900.0,
                    30.0 * k as f64,
                    40.0,
                    20.0,
                ));
            }
            let out = ctx.converted(&crowded, "crowded")?;
            unique_ids(&out.file)?;
            for id in &taken {
                if !out
                    .file
                    .cells
                    .iter()
                    .any(|c| &c.id == id && c.label == "squatter")
                {
                    return Err(format!("the ordinary shape {id} lost its ID"));
                }
            }
            compare(&nat, &out.file, "blk").all()
        }),
        one("l-ids", "block-named-like-a-generated-element", |ctx| {
            let nat = ctx.natural(OPS_A, "a")?;
            let page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 200.0, 200.0));
            let first = ctx.converted(&page, "first")?;
            let Some(taken) = generated(&first.file, "blk").into_iter().next() else {
                return Err("the block has no generated elements".to_owned());
            };
            let mut crowded = page.clone();
            crowded
                .cells
                .push(block(&taken, "1", OPS_B, 400.0, 400.0, 300.0, 200.0));
            let out = ctx.converted(&crowded, "crowded")?;
            unique_ids(&out.file)?;
            compare(&nat, &out.file, "blk").all()?;
            compare(&ctx.natural(OPS_B, "b")?, &out.file, &taken).all()
        }),
        one("l-same", "apply-twice", |ctx| {
            let input = ctx.put_file("empty.drawio", &File::new(base()))?;
            let ops = serde_json::json!([create_op(OPS_A, 260.0, 300.0), {"Detach": {"page": "p1", "id": "blk"}}]);
            let first = ctx.applied(&input, &ops, "first")?;
            let second = ctx.applied(&input, &ops, "second")?;
            same_bytes(
                "the second run wrote a different file",
                &first.bytes,
                &second.bytes,
            )
        }),
    ]
}

// ---------------------------------------------------------------------------
// Robustness.

/// A page of blocks, one per source, in a column.
fn blocks_page(sources: &[String], w: f64, h: f64) -> File {
    let mut cells = base();
    for (k, s) in sources.iter().enumerate() {
        cells.push(block(
            &format!("blk{k}"),
            "1",
            s,
            20.0,
            20.0 + k as f64 * (h + 20.0),
            w,
            h,
        ));
    }
    File::new(cells)
}

/// Whatever the sources, the page is written with each block in its file form:
/// its source kept, and under it a diagram or one error element.
fn expanded_somehow(out: &File, sources: &[String]) -> Verdict {
    unique_ids(out)?;
    for (k, s) in sources.iter().enumerate() {
        let id = format!("blk{k}");
        let b = out
            .get(&id)
            .ok_or_else(|| format!("the block {id} is gone"))?;
        let wanted = cells::representable(s);
        if b.prop(SOURCE) != Some(wanted.as_str()) || !b.label.is_empty() {
            return Err(format!(
                "the block {id} is not in its file form with its source"
            ));
        }
        let made = generated(out, &id);
        let errors = made
            .iter()
            .filter(|m| out.get(m).is_some_and(|c| c.role() == Some("error")))
            .count();
        if errors > 0 && made.len() != 1 {
            return Err(format!(
                "the block {id} has an error element and {} other generated elements",
                made.len() - errors
            ));
        }
        if s.len() > SOURCE_LIMIT && errors != 1 {
            return Err(format!(
                "the block {id} holds {} bytes and has no error element",
                s.len()
            ));
        }
    }
    Ok(())
}

fn hostile_sources(r: robust::Robust) -> Unit {
    let name = format!("{}-{}", r.area.trim_start_matches("m3-"), r.name);
    one("l-robust", name, move |ctx| {
        let sources: Vec<String> = (r.make)().into_iter().map(|(_, text)| text).collect();
        let page = blocks_page(&sources, 240.0, 160.0);
        let input = ctx.put_file("page.drawio", &page)?;
        let out = ctx.convert_within(&input, "out", EXPAND_LIMIT)?;
        expanded_somehow(&out.file, &sources)?;
        ctx.export_or_refusal(&input, "picture")
    })
}

/// A file with something odd about its blocks: `convert` writes a file that reads,
/// and a `Detach` of `blk` is done or refused, neither crashing.
fn survives(ctx: &Ctx, text: &str) -> Verdict {
    let input = ctx.put("page.drawio", text)?;
    let out = ctx.convert(&input, "out")?;
    drop(out);
    let (ran, written) = ctx.apply(&input, &detach_ops("blk"), "detach")?;
    match ran.status {
        Some(0) if !ran.timed_out => {
            cells::read(&std::fs::read(&written).map_err(|_| "apply wrote no file".to_owned())?)
                .map(|_| ())
                .map_err(|e| format!("apply: {e}"))
        }
        Some(2) if !ran.timed_out => Ok(()),
        _ => Err(format!(
            "apply with a Detach: {}, not exit status 0 or 2",
            ran.describe()
        )),
    }
}

fn odd_files() -> Vec<Unit> {
    type Make = fn() -> String;
    let list: Vec<(&'static str, Make)> = vec![
        ("block-in-block", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            page.cells
                .push(block("inner", "blk", OPS_B, 10.0, 10.0, 100.0, 80.0));
            page.cells
                .push(block("innermost", "inner", OPS_A, 5.0, 5.0, 40.0, 30.0));
            cells::write(&page)
        }),
        ("sixty-blocks-deep", || {
            let mut cells = base();
            let mut parent = "1".to_owned();
            for k in 0..60 {
                let id = if k == 0 {
                    "blk".to_owned()
                } else {
                    format!("blk{k}")
                };
                cells.push(block(
                    &id,
                    &parent,
                    OPS_A,
                    2.0,
                    2.0,
                    400.0 - k as f64,
                    300.0 - k as f64,
                ));
                parent = id;
            }
            cells::write(&File::new(cells))
        }),
        ("file-forms-nested", || {
            let mut page = stale();
            let mut inner = block("inner", "blk", "", 10.0, 10.0, 100.0, 80.0);
            inner.props.push((SOURCE.to_owned(), OPS_B.to_owned()));
            page.cells.push(inner);
            page.cells
                .push(marked("inner-old", "inner", "message:0", "old", 1.0));
            cells::write(&page)
        }),
        ("block-its-own-parent", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            if let Some(b) = page.get_mut("blk") {
                b.parent = Some("blk".to_owned());
            }
            cells::write(&page)
        }),
        ("blocks-each-other's-parent", || {
            let mut cells = base();
            cells.push(block("blk", "other", OPS_A, 40.0, 60.0, 300.0, 240.0));
            cells.push(block("other", "blk", OPS_B, 40.0, 60.0, 300.0, 240.0));
            cells::write(&File::new(cells))
        }),
        ("block-without-a-parent-in-the-file", || {
            let mut cells = base();
            cells.push(block("blk", "nowhere", OPS_A, 40.0, 60.0, 300.0, 240.0));
            cells::write(&File::new(cells))
        }),
        ("block-under-an-edge", || {
            let mut page = scene(block("other", "1", OPS_B, 40.0, 60.0, 300.0, 240.0));
            page.cells
                .push(block("blk", "link", OPS_A, 0.0, 0.0, 100.0, 100.0));
            cells::write(&page)
        }),
        ("edge-marked-as-a-block", || {
            let mut page = scene(shape("blk", "1", "plain", BOX, 40.0, 60.0, 300.0, 240.0));
            if let Some(e) = page.get_mut("link") {
                e.label = OPS_A.to_owned();
                e.props = vec![("mermaid".to_owned(), "block".to_owned())];
            }
            cells::write(&page)
        }),
        ("edge-in-file-form", || {
            let mut page = scene(shape("blk", "1", "plain", BOX, 40.0, 60.0, 300.0, 240.0));
            if let Some(e) = page.get_mut("link") {
                e.props = vec![
                    ("mermaid".to_owned(), "block".to_owned()),
                    (SOURCE.to_owned(), OPS_A.to_owned()),
                ];
            }
            cells::write(&page)
        }),
        ("layer-marked-as-a-block", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            page.cells[1].label = OPS_B.to_owned();
            page.cells[1].props = vec![("mermaid".to_owned(), "block".to_owned())];
            cells::write(&page)
        }),
        ("source-attribute-on-an-ordinary-shape", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            if let Some(c) = page.get_mut("before") {
                c.props = vec![(SOURCE.to_owned(), OPS_B.to_owned())];
            }
            cells::write(&page)
        }),
        ("source-attribute-on-a-generated-shape", || {
            let mut page = stale();
            if let Some(c) = page.get_mut("old-node") {
                c.props.push((SOURCE.to_owned(), OPS_B.to_owned()));
            }
            cells::write(&page)
        }),
        ("empty-source-attribute", || {
            let mut page = stale();
            if let Some(b) = page.get_mut("blk") {
                b.props = vec![
                    ("mermaid".to_owned(), "block".to_owned()),
                    (SOURCE.to_owned(), String::new()),
                ];
            }
            cells::write(&page)
        }),
        ("empty-label", || {
            cells::write(&scene(block("blk", "1", "", 40.0, 60.0, 300.0, 240.0)))
        }),
        ("blank-source", || {
            cells::write(&scene(block(
                "blk",
                "1",
                "  \n\t\n   ",
                40.0,
                60.0,
                300.0,
                240.0,
            )))
        }),
        ("markup-in-the-source", || {
            cells::write(&scene(block(
                "blk",
                "1",
                "flowchart TD\n    A[\"</object><mxCell id='0'/>&amp;&#10;\"] --> B[<b>bold</b>]\n",
                40.0,
                60.0,
                300.0,
                240.0,
            )))
        }),
        ("generated-shapes-in-a-ring", || {
            let mut page = stale();
            for (id, parent) in [
                ("old-node", "old-inner"),
                ("old-group", "old-node"),
                ("old-inner", "old-group"),
            ] {
                if let Some(c) = page.get_mut(id) {
                    c.parent = Some(parent.to_owned());
                }
            }
            cells::write(&page)
        }),
        ("block-among-its-own-generated-shapes", || {
            let mut page = stale();
            if let Some(b) = page.get_mut("blk") {
                b.parent = Some("old-group".to_owned());
            }
            cells::write(&page)
        }),
        ("two-blocks-one-id", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            page.cells
                .push(block("blk", "1", OPS_B, 400.0, 60.0, 300.0, 240.0));
            cells::write(&page)
        }),
        ("no-geometry", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            if let Some(b) = page.get_mut("blk") {
                b.geo = None;
            }
            cells::write(&page)
        }),
        ("relative-geometry", || {
            let mut page = scene(block("blk", "before", OPS_A, 0.5, 0.5, 300.0, 240.0));
            if let Some(g) = page.get_mut("blk").and_then(|b| b.geo.as_mut()) {
                g.relative = true;
                g.offset = Some(P { x: -10.0, y: 4.0 });
            }
            cells::write(&page)
        }),
        ("huge-box", || {
            cells::write(&scene(block("blk", "1", OPS_A, 0.0, 0.0, 1e300, 1e300)))
        }),
        ("box-past-the-largest-number", || {
            cells::write(&scene(block("blk", "1", OPS_A, 0.0, 0.0, 1e300, 1e300)))
                .replace("width=\"1e300\"", "width=\"1e999\"")
        }),
        ("box-that-is-not-a-number", || {
            cells::write(&scene(block("blk", "1", OPS_A, 0.0, 0.0, 1e300, 77.0)))
                .replace("width=\"1e300\"", "width=\"NaN\"")
        }),
        ("minute-box", || {
            cells::write(&scene(block("blk", "1", OPS_A, 0.0, 0.0, 1e-300, 1e-300)))
        }),
        ("far-away", || {
            cells::write(&scene(block("blk", "1", OPS_B, -1e15, 1e15, 300.0, 200.0)))
        }),
        ("three-hundred-blocks", || {
            let sources: Vec<String> = (0..300)
                .map(|k| {
                    if k % 2 == 0 {
                        OPS_A.to_owned()
                    } else {
                        OPS_B.to_owned()
                    }
                })
                .collect();
            let mut page = blocks_page(&sources, 120.0, 90.0);
            if let Some(b) = page.get_mut("blk0") {
                b.id = "blk".to_owned();
            }
            cells::write(&page)
        }),
        ("role-error-in-a-model-block", || {
            let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 300.0, 240.0));
            page.cells.push(marked(
                "fake-error",
                "blk",
                "error",
                "line 1: not really",
                1.0,
            ));
            cells::write(&page)
        }),
    ];
    list.into_iter()
        .map(|(name, make)| one("l-odd", name, move |ctx| survives(ctx, &make())))
        .collect()
}

/// Sources of exactly 100,000 bytes, one per block; `k` makes each its own.
fn large_source(kind: &str, k: usize) -> String {
    let mut s = String::new();
    match kind {
        "comments" => return padded(SOURCE_LIMIT, char::from(b'a' + (k % 26) as u8)),
        "flowchart" => {
            s.push_str("flowchart TD\n");
            let mut i = 0;
            while s.len() + 40 < SOURCE_LIMIT {
                // Chains of twenty nodes, side by side.
                if i % 20 != 19 {
                    s.push_str(&format!("    b{k}n{i} --> b{k}n{}\n", i + 1));
                }
                i += 1;
            }
        }
        "sequence" => {
            s.push_str("sequenceDiagram\n");
            let mut i = 0;
            while s.len() + 40 < SOURCE_LIMIT {
                s.push_str(&format!(
                    "    P{}->>P{}: block {k} message {i}\n",
                    i % 5,
                    (i + 1) % 5
                ));
                i += 1;
            }
        }
        "labels" => {
            s.push_str("flowchart LR\n");
            let mut i = 0;
            while s.len() + 5100 < SOURCE_LIMIT {
                s.push_str(&format!(
                    "    n{i}[\"{}\"] --> n{}\n",
                    format!("block {k} ").repeat(550),
                    i + 1
                ));
                i += 1;
            }
        }
        _ => {
            let mut i = 0;
            while s.len() + 40 < SOURCE_LIMIT {
                s.push_str(&format!("this is not a diagram {k} {i} ]])(\n"));
                i += 1;
            }
        }
    }
    while s.len() < SOURCE_LIMIT {
        s.push_str(if s.len() + 4 <= SOURCE_LIMIT {
            "%% \n"
        } else {
            "\n"
        });
    }
    s
}

fn in_time(kind: &'static str) -> Unit {
    one("l-time", format!("hundred-blocks-{kind}"), move |ctx| {
        let sources: Vec<String> = (0..100).map(|k| large_source(kind, k)).collect();
        if let Some(s) = sources.iter().find(|s| s.len() != SOURCE_LIMIT) {
            return Err(format!(
                "cannot run: the judge's source has {} bytes",
                s.len()
            ));
        }
        let page = blocks_page(&sources, 400.0, 300.0);
        let input = ctx.put_file("page.drawio", &page)?;
        let out = ctx.convert_within(&input, "out", EXPAND_LIMIT)?;
        for k in 0..100 {
            let id = format!("blk{k}");
            if generated(&out.file, &id).is_empty() {
                return Err(format!("the block {id} has no generated elements"));
            }
        }
        Ok(())
    })
}

// ---------------------------------------------------------------------------
// The list.

/// A source with nothing the XML of a file cannot carry.
fn carried(text: &str) -> bool {
    cells::representable(text) == text
}

pub fn units(corpus: &Corpus) -> Vec<Unit> {
    let mut out = Vec::new();
    let accepted: Vec<(String, String)> = corpus
        .live
        .iter()
        .filter(|s| !s.refused)
        .map(|s| (s.name.clone(), s.text.clone()))
        .collect();
    for (name, text) in &accepted {
        out.push(matrix(name.clone(), text.clone()));
    }
    for s in corpus.live.iter().filter(|s| s.refused) {
        let text = s.text.clone();
        out.push(one("l-error", s.name.clone(), move |ctx| {
            refused_in_block(ctx, &text)
        }));
    }
    out.push(one("l-error", "empty-source", |ctx| {
        refused_in_block(ctx, "")
    }));
    out.push(one("l-error", "zero-box", |ctx| {
        let page = scene(block("blk", "1", OPS_BAD, 40.0, 60.0, 0.0, 0.0));
        let out = ctx.converted(&page, "refused")?;
        match ctx.refusal(OPS_BAD, "bad")? {
            Some((line, message)) => error_element(&out.file, "blk", OPS_BAD, line, &message),
            None => Err("mermaid --structure accepts the judge's refused source".to_owned()),
        }
    }));
    out.push(one("l-limit", "100000-bytes", |ctx| {
        not_too_long(ctx, &padded(SOURCE_LIMIT, 'p'))
    }));
    out.push(one("l-limit", "100001-bytes", |ctx| {
        too_long(ctx, &padded(SOURCE_LIMIT + 1, 'p'))
    }));
    out.push(one("l-limit", "99999-bytes", |ctx| {
        not_too_long(ctx, &padded(SOURCE_LIMIT - 1, 'p'))
    }));
    out.push(one("l-limit", "bytes-not-characters", |ctx| {
        // 100,002 bytes in fewer than 100,000 characters.
        let source = padded(SOURCE_LIMIT + 2, '\u{e9}');
        if source.chars().count() >= SOURCE_LIMIT || source.len() <= SOURCE_LIMIT {
            return Err("cannot run: the judge's source is not as it should be".to_owned());
        }
        too_long(ctx, &source)
    }));
    out.push(one("l-limit", "200000-bytes", |ctx| {
        too_long(ctx, &padded(2 * SOURCE_LIMIT, 'p'))
    }));
    out.push(one("l-limit", "mermaid-o-has-no-limit", |ctx| {
        // The limit is the block's: the first round's command still draws the source.
        let source = padded(SOURCE_LIMIT + 1, 'p');
        ctx.natural(&source, "long").map(|_| ())
    }));
    out.extend(reading());
    for (name, text) in &accepted {
        let t = text.clone();
        out.push(one("l-not-kept", name.clone(), move |ctx| {
            not_kept(ctx, &t)
        }));
        let t = text.clone();
        out.push(one("l-roundtrip", name.clone(), move |ctx| {
            let (_, page) = fitted(ctx, &t)?;
            round_trip(ctx, "the file form", &ctx.converted(&page, "form")?)
        }));
        let t = text.clone();
        out.push(one("l-roundtrip", format!("{name}@detached"), move |ctx| {
            let (_, _, out) = detached(ctx, &t)?;
            round_trip(ctx, "the detached file", &out)
        }));
        let t = text.clone();
        out.push(one("l-roundtrip", format!("{name}@block"), move |ctx| {
            let at = ctx.put("source.mmd", &t)?;
            round_trip(ctx, "the file of --block", &ctx.block(&at, "source")?)
        }));
        let t = text.clone();
        out.push(one("l-block", name.clone(), move |ctx| {
            block_command(ctx, &t)
        }));
        let t = text.clone();
        out.push(Unit {
            cases: vec![
                ("l-detach-block", name.clone()),
                ("l-detach-children", name.clone()),
                ("l-detach-children", format!("{name}@from-file-form")),
            ],
            run: Box::new(move |ctx| match detached(ctx, &t) {
                Err(e) => vec![Err(e.clone()), Err(e.clone()), Err(e)],
                Ok((page, form, out)) => vec![
                    detach_block(&page, &out.file),
                    detach_children(&form.file, &out.file),
                    ctx.applied(&form.path, &detach_ops("blk"), "from-form")
                        .and_then(|again| detach_children(&form.file, &again.file)),
                ],
            }),
        });
        out.push(pictures(name.clone(), text.clone()));
    }
    out.push(one("l-roundtrip", "refused-source", |ctx| {
        let page = scene(block("blk", "1", OPS_BAD, 40.0, 60.0, 320.0, 200.0));
        round_trip(ctx, "the file form", &ctx.converted(&page, "form")?)
    }));
    out.push(one("l-roundtrip", "two-blocks", |ctx| {
        let mut page = scene(block("blk", "1", OPS_A, 40.0, 60.0, 200.0, 200.0));
        page.cells
            .push(block("blk2", "1", OPS_B, 400.0, 60.0, 150.0, 300.0));
        round_trip(ctx, "the file form", &ctx.converted(&page, "form")?)
    }));
    out.push(one("l-picture", "refused-source@not-an-empty-box", |ctx| {
        let mut b = block("blk", "1", OPS_BAD, 40.0, 60.0, 320.0, 200.0);
        b.style = "rounded=0;fillColor=#ffffff;strokeColor=#000000;".to_owned();
        let page = scene(b);
        let with = ctx.put_file("page.drawio", &page).and_then(|at| ctx.export(&at, "block"))?;
        let empty = ctx
            .put_file("empty.drawio", &without_diagram(&page))
            .and_then(|at| ctx.export(&at, "empty"))?;
        match same_picture("", &with, &empty) {
            Ok(()) => Err("the picture of a block with a refused source is that of an empty box: the error element is not drawn".to_owned()),
            Err(_) => Ok(()),
        }
    }));
    out.extend(operations());
    out.extend(detach_refusals());
    out.extend(id_cases());
    for r in corpus.refused.iter().filter(|r| carried(&r.text)) {
        let text = r.text.clone();
        out.push(one("l-error", r.name.clone(), move |ctx| {
            refused_in_block(ctx, &text)
        }));
    }
    for a in &corpus.accepted {
        out.push(corpus_pass(a.name.clone(), a.text.clone()));
    }
    out.extend(odd_files());
    out.extend(robust::cases(corpus).into_iter().map(hostile_sources));
    for kind in ["comments", "flowchart", "sequence", "labels", "refused"] {
        out.push(in_time(kind));
    }
    out
}
