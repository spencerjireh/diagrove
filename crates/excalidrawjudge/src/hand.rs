//! The hand-written cases of `corpus/judge/excalidraw/hand/<area>.json`: a scene and,
//! written out by hand from the contract, the cells and notes it must give. They are
//! the check on the judge's own model (`tests/hand.rs` holds the model to them) and
//! are judged like any other case.

use crate::model::{Cell, Converted, Of, Page};
use serde_json::Value;
use std::path::Path;

pub struct Hand {
    pub name: String,
    pub cites: String,
    pub scene: Value,
    /// None: the scene is unreadable.
    pub want: Option<Converted>,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn pair(p: &str) -> Result<(String, String), String> {
    let (x, y) = p
        .split_once(',')
        .ok_or_else(|| format!("a point `{p}` without comma"))?;
    Ok((x.to_owned(), y.to_owned()))
}

fn cell(v: &Value) -> Result<Cell, String> {
    let id = text(v, "id").ok_or("a cell without id")?.to_owned();
    let group = v.get("group") == Some(&Value::Bool(true));
    let style: Vec<(String, Option<String>)> = if group {
        vec![("group".to_owned(), None)]
    } else {
        text(v, "style")
            .ok_or_else(|| format!("cell {id} without style"))?
            .split(';')
            .filter(|p| !p.is_empty())
            .map(|p| match p.split_once('=') {
                Some((k, v)) => (k.to_owned(), Some(v.to_owned())),
                None => (p.to_owned(), None),
            })
            .collect()
    };
    let mut out = Cell {
        id: id.clone(),
        of: if group {
            None
        } else {
            Some(Of {
                id: text(v, "of")
                    .ok_or_else(|| format!("cell {id} without `of`"))?
                    .to_owned(),
                seed: text(v, "seed").map(str::to_owned),
                link: text(v, "link").map(str::to_owned),
            })
        },
        label: text(v, "label").unwrap_or_default().to_owned(),
        style,
        edge: v.get("points").is_some(),
        parent: text(v, "parent").unwrap_or("1").to_owned(),
        source: text(v, "source").map(str::to_owned),
        target: text(v, "target").map(str::to_owned),
        ..Cell::default()
    };
    if let Some(points) = text(v, "points") {
        out.points = points.split(' ').map(pair).collect::<Result<_, _>>()?;
    } else {
        let parts: Vec<&str> = text(v, "box")
            .ok_or_else(|| format!("cell {id} without box or points"))?
            .split(' ')
            .collect();
        if parts.len() != 4 {
            return Err(format!("cell {id}: a box needs four numbers"));
        }
        for (i, p) in parts.iter().enumerate() {
            out.bbox[i] = (*p).to_owned();
        }
    }
    Ok(out)
}

fn case(v: &Value) -> Result<Hand, String> {
    let name = text(v, "name").ok_or("a case without name")?.to_owned();
    let scene = v
        .get("scene")
        .cloned()
        .ok_or_else(|| format!("{name}: no scene"))?;
    let want = if v.get("unreadable") == Some(&Value::Bool(true)) {
        None
    } else {
        let cells = v
            .get("cells")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{name}: no cells"))?
            .iter()
            .map(cell)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("{name}: {e}"))?;
        let notes = match v.get("notes") {
            Some(Value::Array(a)) => a
                .iter()
                .map(|n| {
                    n.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{name}: a note that is not text"))
                })
                .collect::<Result<_, _>>()?,
            _ => Vec::new(),
        };
        Some(Converted {
            page: Page {
                background: text(v, "background").map(str::to_owned),
                cells,
            },
            notes,
        })
    };
    Ok(Hand {
        name,
        cites: text(v, "cites").unwrap_or_default().to_owned(),
        scene,
        want,
    })
}

/// The hand-written cases of one area; none when the area has no file.
pub fn load(corpus: &Path, area: &str) -> Result<Vec<Hand>, String> {
    let path = corpus.join("hand").join(format!("{area}.json"));
    if !path.exists() {
        return Ok(Vec::new());
    }
    let body = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: Value =
        serde_json::from_str(&body).map_err(|e| format!("{}: {e}", path.display()))?;
    value
        .as_array()
        .ok_or_else(|| format!("{}: not an array", path.display()))?
        .iter()
        .map(case)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", path.display()))
}
