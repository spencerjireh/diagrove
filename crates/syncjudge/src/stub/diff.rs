//! The stub's whole-document write (08 "Whole-document saves alongside live
//! sessions", "Restore"): the difference between the live state and a plain
//! document, written as replica operations under a fresh peer. Elements are
//! matched by page key and id; an element that differs in anything is
//! deleted and created again (passthrough is write-once). Good enough for
//! the documents the judge saves; not a model for the real server.

use std::collections::{HashMap, HashSet};

use diagrove_model::{Document, Element, ElementKind};
use diagrove_replica::{ElementInit, End, Op, Place, Replica};

fn init_of(e: &Element) -> ElementInit {
    ElementInit {
        kind: e.kind,
        label: e.label.clone(),
        style: e.style.to_string(),
        geometry: e.geometry.clone(),
        source: None,
        target: None,
        visible: e.visible,
        connectable: e.connectable,
        collapsed: e.collapsed,
        properties: e.metadata.clone(),
        passthrough: e.passthrough.clone(),
    }
}

/// The update that turns the replica's document into `target`.
const SWAP: &str = "diagrove-stub-swap-layer";

pub fn write_difference(snapshot: &[u8], target: &Document, peer: u64) -> Result<Vec<u8>, String> {
    let mut r = Replica::load(snapshot, peer).map_err(|e| format!("load: {e:?}"))?;
    let before = r.version();
    let live_keys: Vec<String> = r.page_keys().map(str::to_owned).collect();
    let mut ops: Vec<Op> = Vec::new();
    let mut after: Vec<Op> = Vec::new();
    let target_keys: Vec<&str> = target.pages.iter().map(|p| p.id.as_str()).collect();
    for (i, tp) in target.pages.iter().enumerate() {
        if !live_keys.iter().any(|k| k == &tp.id) {
            ops.push(Op::AddPage {
                key: Some(tp.id.clone()),
                name: tp.name.clone(),
                index: i,
            });
        }
    }
    for k in &live_keys {
        if !target_keys.contains(&k.as_str()) {
            ops.push(Op::RemovePage { page: k.clone() });
        }
    }
    if !ops.is_empty() {
        r.transact(std::mem::take(&mut ops))
            .map_err(|e| format!("pages: {e:?}"))?;
    }
    for tp in &target.pages {
        let key = tp.id.clone();
        let Some(lp) = r.page(&key) else {
            continue;
        };
        if lp.name != tp.name {
            ops.push(Op::RenamePage {
                page: key.clone(),
                name: tp.name.clone(),
            });
        }
        if lp.settings != tp.settings {
            ops.push(Op::SetPageSettings {
                page: key.clone(),
                settings: tp.settings.clone(),
            });
        }
        let wanted: HashMap<&str, &Element> =
            tp.elements().iter().map(|e| (e.id.as_str(), e)).collect();
        let root = lp.root.clone();
        // Elements to remove: gone or different, with their subtrees.
        let mut doomed: HashSet<String> = HashSet::new();
        for e in lp.elements() {
            if Some(&e.id) == root.as_ref() {
                continue;
            }
            match wanted.get(e.id.as_str()) {
                Some(w) if *w == e => {}
                _ => {
                    for id in lp.subtree(&e.id) {
                        doomed.insert(id.to_owned());
                    }
                }
            }
        }
        // An edge attached to an element written again is written again too
        // (deleting the element frees the edge's end).
        loop {
            let more: Vec<String> = lp
                .elements()
                .iter()
                .filter(|e| !doomed.contains(&e.id))
                .filter(|e| {
                    [&e.source, &e.target]
                        .into_iter()
                        .any(|t| t.as_ref().is_some_and(|t| doomed.contains(t)))
                })
                .flat_map(|e| {
                    lp.subtree(&e.id)
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .collect();
            if more.is_empty() {
                break;
            }
            doomed.extend(more);
        }
        let top: Vec<String> = lp
            .elements()
            .iter()
            .filter(|e| doomed.contains(&e.id))
            .filter(|e| !e.parent.as_ref().is_some_and(|p| doomed.contains(p)))
            .map(|e| e.id.clone())
            .collect();
        let mut layers_gone: Vec<String> = Vec::new();
        let mut plain: Vec<String> = Vec::new();
        for id in top {
            let layer = lp
                .get(&id)
                .is_some_and(|e| e.kind == ElementKind::Structural);
            if layer {
                layers_gone.push(id);
            } else {
                plain.push(id);
            }
        }
        if !plain.is_empty() {
            ops.push(Op::DeleteElements {
                page: key.clone(),
                ids: plain,
                include_edges: false,
            });
        }
        // A layer that must be written again goes before it is created; a
        // stand-in layer keeps the page from having none meanwhile.
        let layers_now = lp
            .elements()
            .iter()
            .filter(|e| e.kind == ElementKind::Structural && Some(&e.id) != root.as_ref())
            .count();
        let swap = !layers_gone.is_empty() && layers_gone.len() >= layers_now;
        if swap {
            ops.push(Op::AddLayer {
                page: key.clone(),
                id: Some(SWAP.to_owned()),
                name: String::new(),
            });
        }
        for id in &layers_gone {
            ops.push(Op::RemoveLayer {
                page: key.clone(),
                id: id.clone(),
            });
        }
        // Create what is missing, in document order, terminals afterwards.
        let present: HashSet<String> = lp
            .elements()
            .iter()
            .filter(|e| !doomed.contains(&e.id))
            .map(|e| e.id.clone())
            .collect();
        let mut made: HashSet<String> = present.clone();
        let mut last_child: HashMap<String, String> = HashMap::new();
        for e in tp.elements() {
            if let Some(p) = &e.parent {
                if made.contains(&e.id) {
                    last_child.insert(p.clone(), e.id.clone());
                    continue;
                }
                let place = match last_child.get(p) {
                    Some(prev) => Place::Above(prev.clone()),
                    None => Place::Bottom,
                };
                if e.kind == ElementKind::Structural {
                    ops.push(Op::AddLayer {
                        page: key.clone(),
                        id: Some(e.id.clone()),
                        name: e.label.clone(),
                    });
                } else {
                    ops.push(Op::CreateElement {
                        page: key.clone(),
                        id: Some(e.id.clone()),
                        parent: p.clone(),
                        place,
                        init: Box::new(init_of(e)),
                    });
                }
                made.insert(e.id.clone());
                last_child.insert(p.clone(), e.id.clone());
            }
        }
        if swap {
            after.push(Op::RemoveLayer {
                page: key.clone(),
                id: SWAP.to_owned(),
            });
        }
        for e in tp.elements() {
            if present.contains(&e.id) {
                continue;
            }
            for (end, t) in [(End::Source, &e.source), (End::Target, &e.target)] {
                if let Some(t) = t {
                    ops.push(Op::SetTerminal {
                        page: key.clone(),
                        edge: e.id.clone(),
                        end,
                        terminal: Some(t.clone()),
                        point: None,
                    });
                }
            }
        }
    }
    ops.extend(after);
    if !ops.is_empty() {
        r.transact(ops).map_err(|e| format!("elements: {e:?}"))?;
    }
    r.updates_since(&before).map_err(|e| format!("{e:?}"))
}
