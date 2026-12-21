//! Random operations an honest editor could make, over every kind of `Op`,
//! chosen against the replica's current document. Refused operations are
//! simply not sent (the replica validates before writing).

use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, PageSettings};
use diagrove_replica::{ElementInit, End, Flag, Op, Place, Replica, StyleValue};

use crate::rng::Rng;

const STYLE_KEYS: &[&str] = &[
    "fillColor",
    "strokeColor",
    "rounded",
    "dashed",
    "fontSize",
    "opacity",
    "rotation",
];
const WORDS: &[&str] = &["alpha", "beta", "gamma", "delta", "x", "", "ünï", "a b"];

/// Whether honest editors use `SetProperty` and `AddPage`. They are off: the
/// replica (main at the time of writing) writes what 08 V1 and V4 forbid with
/// them: `SetProperty` rewrites the node's write-once `pt` with a different
/// value (and its undo rewrites or deletes it), and undoing `AddPage` deletes
/// the page map's `root` and `id` and its `pages` entry. A server that follows
/// the contract must refuse those updates, so honest runs leave them out; see
/// the crate README.
pub const CONTESTED_OPS: bool = false;

pub struct Gen<'a> {
    pub rng: &'a mut Rng,
}

impl Gen<'_> {
    fn word(&mut self) -> String {
        let w = self.rng.pick(WORDS).copied().unwrap_or("w");
        format!("{w}{}", self.rng.below(100))
    }

    fn point(&mut self) -> Point {
        Point {
            x: self.rng.range(-50.0, 800.0).round(),
            y: self.rng.range(-50.0, 600.0).round(),
        }
    }

    fn rect(&mut self) -> Rect {
        Rect {
            x: self.rng.range(0.0, 800.0).round(),
            y: self.rng.range(0.0, 600.0).round(),
            width: self.rng.range(10.0, 200.0).round(),
            height: self.rng.range(10.0, 120.0).round(),
        }
    }

    /// One operation (or a short transaction) for `r`, or `None` when the
    /// document gives nothing to work on.
    pub fn ops(&mut self, r: &Replica) -> Option<Vec<Op>> {
        let keys: Vec<String> = r.page_keys().map(str::to_owned).collect();
        let page = self.rng.pick(&keys)?.clone();
        let p = r.page(&page)?;
        let els = p.elements();
        let layers: Vec<String> = p.layers().iter().map(|e| e.id.clone()).collect();
        let shapes: Vec<&diagrove_model::Element> = els
            .iter()
            .filter(|e| e.kind == ElementKind::Shape)
            .collect();
        let edges: Vec<&diagrove_model::Element> =
            els.iter().filter(|e| e.kind == ElementKind::Edge).collect();
        let any: Vec<&diagrove_model::Element> = els
            .iter()
            .filter(|e| e.kind != ElementKind::Structural)
            .collect();
        let pick_id = |rng: &mut Rng, xs: &[&diagrove_model::Element]| -> Option<String> {
            rng.pick(xs).map(|e| e.id.clone())
        };
        let roll = self.rng.below(100);
        let op = match roll {
            0..=17 => {
                let parent = if !shapes.is_empty() && self.rng.chance(0.2) {
                    pick_id(self.rng, &shapes)?
                } else {
                    self.rng.pick(&layers)?.clone()
                };
                let label = self.word();
                let rect = self.rect();
                Op::CreateElement {
                    page,
                    id: None,
                    parent,
                    place: Place::Top,
                    init: Box::new(ElementInit::shape("rounded=1;html=1;", &label, rect)),
                }
            }
            18..=24 => {
                let a = pick_id(self.rng, &shapes)?;
                let b = pick_id(self.rng, &shapes)?;
                let layer = self.rng.pick(&layers)?.clone();
                Op::CreateElement {
                    page,
                    id: None,
                    parent: layer,
                    place: Place::Top,
                    init: Box::new(ElementInit::edge(
                        "endArrow=classic;html=1;",
                        Some(&a),
                        Some(&b),
                    )),
                }
            }
            25..=30 => {
                let id = pick_id(self.rng, &any)?;
                Op::DeleteElements {
                    page,
                    ids: vec![id],
                    include_edges: self.rng.chance(0.5),
                }
            }
            31..=40 => {
                let id = pick_id(self.rng, &shapes)?;
                let to = self.point();
                Op::Move { page, id, to }
            }
            41..=45 => {
                let id = pick_id(self.rng, &shapes)?;
                let to = self.rect();
                Op::Resize { page, id, to }
            }
            46..=53 => {
                let id = pick_id(self.rng, &any)?;
                let key = (*self.rng.pick(STYLE_KEYS)?).to_owned();
                let value = match self.rng.below(4) {
                    0 => StyleValue::Unset,
                    1 => StyleValue::Token,
                    _ => StyleValue::Value(format!("{}", self.rng.below(50))),
                };
                Op::SetStyle {
                    page,
                    id,
                    key,
                    value,
                }
            }
            54..=59 => {
                let id = pick_id(self.rng, &any)?;
                let text = self.word();
                Op::SetLabel { page, id, text }
            }
            60..=66 => {
                let e = self.rng.pick(&any)?;
                let len = e.label.chars().count();
                let at = self.rng.below(len + 1);
                let delete = self.rng.below(len - at + 1).min(3);
                let insert = self.word();
                Op::SpliceLabel {
                    page,
                    id: e.id.clone(),
                    at,
                    delete,
                    insert,
                }
            }
            67..=71 => {
                let id = pick_id(self.rng, &shapes)?;
                let parent = if self.rng.chance(0.5) {
                    pick_id(self.rng, &shapes)?
                } else {
                    self.rng.pick(&layers)?.clone()
                };
                Op::Reparent {
                    page,
                    id,
                    parent,
                    place: Place::Top,
                    keep_position: self.rng.chance(0.5),
                }
            }
            72..=74 => {
                let id = pick_id(self.rng, &any)?;
                let place = if self.rng.chance(0.5) {
                    Place::Top
                } else {
                    Place::Bottom
                };
                Op::Reorder { page, id, place }
            }
            75..=78 => {
                let edge = pick_id(self.rng, &edges)?;
                let end = if self.rng.chance(0.5) {
                    End::Source
                } else {
                    End::Target
                };
                if self.rng.chance(0.6) {
                    let t = pick_id(self.rng, &shapes)?;
                    Op::SetTerminal {
                        page,
                        edge,
                        end,
                        terminal: Some(t),
                        point: None,
                    }
                } else {
                    let pt = self.point();
                    Op::SetTerminal {
                        page,
                        edge,
                        end,
                        terminal: None,
                        point: Some(pt),
                    }
                }
            }
            79..=80 => {
                let edge = pick_id(self.rng, &edges)?;
                let n = self.rng.below(3);
                let points = (0..n).map(|_| self.point()).collect();
                Op::SetWaypoints { page, edge, points }
            }
            81..=83 => {
                let a = self.rng.pick(&shapes)?;
                let siblings: Vec<String> = shapes
                    .iter()
                    .filter(|s| s.parent == a.parent)
                    .map(|s| s.id.clone())
                    .take(3)
                    .collect();
                Op::Group {
                    page,
                    ids: siblings,
                    group_id: None,
                    style: "group;".into(),
                }
            }
            84 => {
                let id = pick_id(self.rng, &shapes)?;
                Op::Ungroup { page, id }
            }
            85..=86 => {
                let id = pick_id(self.rng, &any)?;
                let flag = match self.rng.below(3) {
                    0 => Flag::Visible,
                    1 => Flag::Connectable,
                    _ => Flag::Collapsed,
                };
                Op::SetFlag {
                    page,
                    id,
                    flag,
                    value: self.rng.chance(0.5),
                }
            }
            87..=88 => {
                let e = self.rng.pick(&any)?;
                if !CONTESTED_OPS {
                    return None;
                }
                let value = if self.rng.chance(0.8) {
                    Some(self.word())
                } else {
                    None
                };
                Op::SetProperty {
                    page,
                    id: e.id.clone(),
                    key: format!("k{}", self.rng.below(4)),
                    value,
                }
            }
            89..=90 => Op::AddLayer {
                page,
                id: None,
                name: self.word(),
            },
            91 => {
                let id = self.rng.pick(&layers)?.clone();
                Op::RemoveLayer { page, id }
            }
            92..=93 if !CONTESTED_OPS => return None,
            92..=93 => Op::AddPage {
                key: None,
                name: self.word(),
                index: self.rng.below(keys.len() + 1),
            },
            94 => Op::RemovePage { page },
            95..=96 => Op::RenamePage {
                page,
                name: self.word(),
            },
            97 => Op::MovePage {
                page,
                index: self.rng.below(keys.len()),
            },
            _ => Op::SetPageSettings {
                page,
                settings: PageSettings {
                    page_width: Some(self.rng.range(100.0, 2000.0).round()),
                    page_height: Some(self.rng.range(100.0, 2000.0).round()),
                    background: if self.rng.chance(0.5) {
                        Some("#ffffff".into())
                    } else {
                        None
                    },
                    grid: self.rng.chance(0.5),
                    shadow: self.rng.chance(0.2),
                    math: false,
                },
            },
        };
        Some(vec![op])
    }
}
