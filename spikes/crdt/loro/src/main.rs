//! DM1 spike, Loro half. Two layouts are measured:
//! `map`: a map of element records keyed by ID with a last-writer-wins `parent`
//! register and an `ord` key (the same layout the Yrs and Automerge halves use);
//! `tree`: a `LoroTree` (movable tree) whose node metadata maps are the records.

use std::collections::HashMap;

use loro::{
    ExpandType, ExportMode, LoroDoc, LoroMap, LoroResult, LoroText, LoroTree, LoroValue,
    StyleConfig, StyleConfigMap, TreeID, TreeParentId, UndoManager, ValueOrContainer,
};
use scenario::{diagram, ops, time_ms, Elem, Op};

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Map,
    Tree,
}

struct Replica {
    doc: LoroDoc,
    layout: Layout,
    /// Tree layout only: element ID -> node.
    nodes: HashMap<String, TreeID>,
}

fn opt(v: &Option<String>) -> LoroValue {
    v.as_ref().map_or(LoroValue::Null, |s| s.as_str().into())
}

fn fill(m: &LoroMap, e: &Elem, with_parent: bool, ord: &str) -> LoroResult<()> {
    m.insert("id", e.id.as_str())?;
    m.insert("kind", i64::from(e.kind))?;
    if with_parent {
        m.insert("parent", opt(&e.parent))?;
        m.insert("ord", ord)?;
    }
    m.insert("x", e.x)?;
    m.insert("y", e.y)?;
    m.insert("w", e.w)?;
    m.insert("h", e.h)?;
    let style = m.insert_container("style", LoroMap::new())?;
    for seg in e.style.split(';').filter(|s| !s.is_empty()) {
        let (k, v) = seg.split_once('=').unwrap_or((seg, ""));
        style.insert(k, v)?;
    }
    let label = m.insert_container("label", LoroText::new())?;
    label.insert(0, &e.label)?;
    m.insert("source", opt(&e.source))?;
    m.insert("target", opt(&e.target))?;
    m.insert(
        "points",
        LoroValue::from(e.points.iter().map(|&p| LoroValue::from(p)).collect::<Vec<_>>()),
    )?;
    let pt: Vec<String> = e.passthrough.iter().map(|(k, v)| format!("{k}={v}")).collect();
    m.insert("passthrough", pt.join("\n"))?;
    Ok(())
}

impl Replica {
    fn wrap(doc: LoroDoc, layout: Layout) -> Self {
        let mut r = Replica { doc, layout, nodes: HashMap::new() };
        if layout == Layout::Tree {
            let tree = r.tree();
            for id in tree.nodes() {
                if tree.is_node_deleted(&id).unwrap_or(true) {
                    continue;
                }
                let meta = tree.get_meta(id).unwrap();
                if let Some(ValueOrContainer::Value(LoroValue::String(s))) = meta.get("id") {
                    r.nodes.insert(s.to_string(), id);
                }
            }
        }
        r
    }

    fn build(layout: Layout, elems: &[Elem]) -> Self {
        let doc = LoroDoc::new();
        let mut r = Replica { doc, layout, nodes: HashMap::new() };
        match layout {
            Layout::Map => {
                let map = r.doc.get_map("elements");
                for (i, e) in elems.iter().enumerate() {
                    let m = map.insert_container(&e.id, LoroMap::new()).unwrap();
                    fill(&m, e, true, &format!("{i:08}")).unwrap();
                }
            }
            Layout::Tree => {
                let tree = r.tree();
                tree.enable_fractional_index(0);
                for e in elems {
                    let parent = match &e.parent {
                        Some(p) => TreeParentId::Node(r.nodes[p]),
                        None => TreeParentId::Root,
                    };
                    let id = tree.create(parent).unwrap();
                    fill(&tree.get_meta(id).unwrap(), e, false, "").unwrap();
                    r.nodes.insert(e.id.clone(), id);
                }
            }
        }
        r.doc.commit();
        r
    }

    fn tree(&self) -> LoroTree {
        self.doc.get_tree("tree")
    }

    fn record(&self, id: &str) -> Option<LoroMap> {
        match self.layout {
            Layout::Map => match self.doc.get_map("elements").get(id) {
                Some(ValueOrContainer::Container(c)) => c.into_map().ok(),
                _ => None,
            },
            Layout::Tree => {
                let node = *self.nodes.get(id)?;
                let tree = self.tree();
                if tree.is_node_deleted(&node).unwrap_or(true) {
                    return None;
                }
                tree.get_meta(node).ok()
            }
        }
    }

    fn apply(&mut self, op: &Op, n: usize) {
        match op {
            Op::Move { id, x, y } => {
                if let Some(m) = self.record(id) {
                    m.insert("x", *x).unwrap();
                    m.insert("y", *y).unwrap();
                }
            }
            Op::Style { id, key, value } => {
                if let Some(m) = self.record(id) {
                    let style = m.get_or_create_container("style", LoroMap::new()).unwrap();
                    style.insert(key, value.as_str()).unwrap();
                }
            }
            Op::Type { id, at, ch } => {
                if let Some(m) = self.record(id) {
                    let label = m.get_or_create_container("label", LoroText::new()).unwrap();
                    let at = (*at).min(label.len_unicode());
                    label.insert(at, &ch.to_string()).unwrap();
                }
            }
            Op::Reparent { id, parent } => match self.layout {
                Layout::Map => {
                    if let (Some(m), Some(_)) = (self.record(id), self.record(parent)) {
                        m.insert("parent", parent.as_str()).unwrap();
                        m.insert("ord", format!("z{n:08}")).unwrap();
                    }
                }
                Layout::Tree => {
                    if let (Some(&node), Some(&p)) = (self.nodes.get(id), self.nodes.get(parent)) {
                        // A move under a deleted or descendant node is an error: skip.
                        let _ = self.tree().mov(node, p);
                    }
                }
            },
            Op::Create { id, x, y } => {
                let e = Elem {
                    id: id.clone(),
                    parent: Some("1".to_owned()),
                    kind: 1,
                    x: *x,
                    y: *y,
                    w: 120.0,
                    h: 60.0,
                    style: "rounded=1;html=1;".to_owned(),
                    label: "new".to_owned(),
                    source: None,
                    target: None,
                    points: Vec::new(),
                    passthrough: Vec::new(),
                };
                match self.layout {
                    Layout::Map => {
                        let m = self.doc.get_map("elements").insert_container(id, LoroMap::new()).unwrap();
                        fill(&m, &e, true, &format!("z{n:08}")).unwrap();
                    }
                    Layout::Tree => {
                        let node = self.tree().create(self.nodes["1"]).unwrap();
                        fill(&self.tree().get_meta(node).unwrap(), &e, false, "").unwrap();
                        self.nodes.insert(id.clone(), node);
                    }
                }
            }
            Op::Delete { id } => match self.layout {
                Layout::Map => self.doc.get_map("elements").delete(id).unwrap(),
                Layout::Tree => {
                    if let Some(node) = self.nodes.remove(id) {
                        let _ = self.tree().delete(node);
                    }
                }
            },
        }
        self.doc.commit();
    }

    /// Reads every element back into plain structs, sorted by z-order.
    fn read(&self) -> Vec<Elem> {
        let s = |v: &LoroValue| match v {
            LoroValue::String(s) => Some(s.to_string()),
            _ => None,
        };
        let f = |v: &LoroValue| match v {
            LoroValue::Double(d) => *d,
            LoroValue::I64(i) => *i as f64,
            _ => 0.0,
        };
        let from = |m: &LoroValue, parent: Option<String>| -> Elem {
            let m = m.as_map().unwrap();
            let style = m["style"].as_map().unwrap();
            Elem {
                id: s(&m["id"]).unwrap(),
                parent,
                kind: f(&m["kind"]) as u8,
                x: f(&m["x"]),
                y: f(&m["y"]),
                w: f(&m["w"]),
                h: f(&m["h"]),
                style: {
                    let mut kv: Vec<String> = style
                        .iter()
                        .map(|(k, v)| format!("{k}={}", s(v).unwrap_or_default()))
                        .collect();
                    kv.sort();
                    kv.join(";")
                },
                label: s(&m["label"]).unwrap_or_default(),
                source: s(&m["source"]),
                target: s(&m["target"]),
                points: m["points"].as_list().unwrap().iter().map(f).collect(),
                passthrough: s(&m["passthrough"])
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_owned(), v.to_owned())))
                    .collect(),
            }
        };
        match self.layout {
            Layout::Map => {
                let all = self.doc.get_map("elements").get_deep_value();
                let mut out: Vec<(String, Elem)> = all
                    .as_map()
                    .unwrap()
                    .iter()
                    .map(|(_, v)| {
                        let m = v.as_map().unwrap();
                        (s(&m["ord"]).unwrap(), from(v, s(&m["parent"])))
                    })
                    .collect();
                out.sort_by(|a, b| (&a.0, &a.1.id).cmp(&(&b.0, &b.1.id)));
                out.into_iter().map(|(_, e)| e).collect()
            }
            Layout::Tree => {
                // Pre-order walk: the hierarchy value is nested children in sibling order.
                fn walk(
                    v: &LoroValue,
                    parent: Option<String>,
                    out: &mut Vec<Elem>,
                    from: &dyn Fn(&LoroValue, Option<String>) -> Elem,
                ) {
                    for node in v.as_list().unwrap().iter() {
                        let n = node.as_map().unwrap();
                        let e = from(&n["meta"], parent.clone());
                        let id = e.id.clone();
                        out.push(e);
                        walk(&n["children"], Some(id), out, from);
                    }
                }
                let mut out = Vec::new();
                walk(&self.tree().get_value_with_meta(), None, &mut out, &from);
                out
            }
        }
    }
}

fn normalise(mut elems: Vec<Elem>) -> Vec<Elem> {
    for e in &mut elems {
        let mut kv: Vec<&str> = e.style.split(';').filter(|s| !s.is_empty()).collect();
        kv.sort_unstable();
        e.style = kv.join(";");
    }
    elems.sort_by(|a, b| a.id.cmp(&b.id));
    elems
}

fn measure(layout: Layout, name: &str) {
    let base = diagram();
    let (build_ms, built) = time_ms(5, || Replica::build(layout, &base));
    println!("{name}.build_ms\t{build_ms:.1}");
    let snapshot = built.doc.export(ExportMode::Snapshot).unwrap();
    println!("{name}.snapshot_bytes\t{}", snapshot.len());
    let shallow = built
        .doc
        .export(ExportMode::shallow_snapshot(&built.doc.oplog_frontiers()))
        .unwrap();
    println!("{name}.shallow_snapshot_bytes\t{}", shallow.len());
    let all_updates = built.doc.export(ExportMode::all_updates()).unwrap();
    println!("{name}.all_updates_bytes\t{}", all_updates.len());

    let (load_ms, read) = time_ms(5, || {
        let doc = LoroDoc::from_snapshot(&snapshot).unwrap();
        Replica::wrap(doc, layout).read()
    });
    println!("{name}.load_ms\t{load_ms:.1}");
    let (import_ms, _) = time_ms(5, || {
        let doc = LoroDoc::new();
        doc.import(&snapshot).unwrap();
        doc
    });
    println!("{name}.import_only_ms\t{import_ms:.1}");
    assert_eq!(normalise(read), normalise(base.clone()), "read-back differs");
    println!("{name}.readback_equal\ttrue");

    // 10,000 operations, one commit each.
    let stream = ops(11, "a", 10_000);
    let (apply_ms, after) = time_ms(3, || {
        let mut r = Replica::wrap(LoroDoc::from_snapshot(&snapshot).unwrap(), layout);
        let before = r.doc.oplog_vv();
        for (n, op) in stream.iter().enumerate() {
            r.apply(op, n);
        }
        (r, before)
    });
    let (r, before) = after;
    println!("{name}.apply_10k_ms\t{apply_ms:.1}");
    println!(
        "{name}.update_10k_bytes\t{}",
        r.doc.export(ExportMode::updates(&before)).unwrap().len()
    );
    println!(
        "{name}.snapshot_after_10k_bytes\t{}",
        r.doc.export(ExportMode::Snapshot).unwrap().len()
    );
    println!(
        "{name}.shallow_snapshot_after_10k_bytes\t{}",
        r.doc.export(ExportMode::shallow_snapshot(&r.doc.oplog_frontiers())).unwrap().len()
    );

    // Merge of two replicas that each did 5,000 operations offline.
    let mk = |peer: u64, seed: u64, tag: &str| {
        let doc = LoroDoc::from_snapshot(&snapshot).unwrap();
        doc.set_peer_id(peer).unwrap();
        let mut r = Replica::wrap(doc, layout);
        let before = r.doc.oplog_vv();
        for (n, op) in ops(seed, tag, 5_000).iter().enumerate() {
            r.apply(op, n);
        }
        let update = r.doc.export(ExportMode::updates(&before)).unwrap();
        (r, update)
    };
    let (a, ua) = mk(1, 21, "a");
    let (b, ub) = mk(2, 22, "b");
    println!("{name}.merge_update_bytes\ta={} b={}", ua.len(), ub.len());
    let t = std::time::Instant::now();
    a.doc.import(&ub).unwrap();
    let a_ms = t.elapsed().as_secs_f64() * 1e3;
    let t = std::time::Instant::now();
    b.doc.import(&ua).unwrap();
    let b_ms = t.elapsed().as_secs_f64() * 1e3;
    println!("{name}.merge_ms\t{:.1} (a<-b {a_ms:.1}, b<-a {b_ms:.1}; single run)", a_ms + b_ms);
    let converged = a.doc.get_deep_value() == b.doc.get_deep_value();
    println!("{name}.converged\t{converged}");
    let ra = Replica::wrap(a.doc.clone(), layout).read();
    println!("{name}.elements_after_merge\t{}", ra.len());
}

fn num(m: &LoroMap, key: &str) -> String {
    format!("{:?}", m.get(key).map(|v| v.get_deep_value()))
}

fn probes() {
    let base = diagram();
    let small: Vec<Elem> = base.iter().take(400).cloned().collect();

    // a. Concurrent reparenting into a cycle.
    for layout in [Layout::Map, Layout::Tree] {
        let a = Replica::build(layout, &small);
        a.doc.set_peer_id(1).unwrap();
        let bdoc = LoroDoc::from_snapshot(&a.doc.export(ExportMode::Snapshot).unwrap()).unwrap();
        bdoc.set_peer_id(2).unwrap();
        let mut a = a;
        let mut b = Replica::wrap(bdoc, layout);
        let va = a.doc.oplog_vv();
        a.apply(&Op::Reparent { id: "s300".into(), parent: "s301".into() }, 0);
        b.apply(&Op::Reparent { id: "s301".into(), parent: "s300".into() }, 0);
        b.doc.import(&a.doc.export(ExportMode::updates(&va)).unwrap()).unwrap();
        a.doc.import(&b.doc.export(ExportMode::updates(&va)).unwrap()).unwrap();
        let read = a.read();
        let parent = |id: &str| read.iter().find(|e| e.id == id).and_then(|e| e.parent.clone());
        let name = if layout == Layout::Map { "map" } else { "tree" };
        println!(
            "probe_cycle.{name}\ts300.parent={:?} s301.parent={:?} converged={} elements={}",
            parent("s300"),
            parent("s301"),
            a.doc.get_deep_value() == b.doc.get_deep_value(),
            read.len()
        );
    }

    // b. Concurrent moves of one node to two parents: one place, no duplicate.
    {
        let mut a = Replica::build(Layout::Tree, &small);
        a.doc.set_peer_id(1).unwrap();
        let bdoc = LoroDoc::from_snapshot(&a.doc.export(ExportMode::Snapshot).unwrap()).unwrap();
        bdoc.set_peer_id(2).unwrap();
        let mut b = Replica::wrap(bdoc, Layout::Tree);
        let va = a.doc.oplog_vv();
        a.apply(&Op::Reparent { id: "s300".into(), parent: "s1".into() }, 0);
        b.apply(&Op::Reparent { id: "s300".into(), parent: "s2".into() }, 0);
        b.doc.import(&a.doc.export(ExportMode::updates(&va)).unwrap()).unwrap();
        a.doc.import(&b.doc.export(ExportMode::updates(&va)).unwrap()).unwrap();
        let read = a.read();
        let copies: Vec<_> = read.iter().filter(|e| e.id == "s300").map(|e| e.parent.clone()).collect();
        println!("probe_move_dup.tree\tcopies of s300 after concurrent moves: {copies:?}");
        // Movable list.
        let d1 = LoroDoc::new();
        d1.set_peer_id(1).unwrap();
        let l1 = d1.get_movable_list("l");
        for v in ["a", "b", "c", "d"] {
            l1.push(v).unwrap();
        }
        d1.commit();
        let d2 = LoroDoc::from_snapshot(&d1.export(ExportMode::Snapshot).unwrap()).unwrap();
        d2.set_peer_id(2).unwrap();
        let vv = d1.oplog_vv();
        l1.mov(0, 3).unwrap();
        d1.commit();
        d2.get_movable_list("l").mov(0, 1).unwrap();
        d2.commit();
        d1.import(&d2.export(ExportMode::updates(&vv)).unwrap()).unwrap();
        d2.import(&d1.export(ExportMode::updates(&vv)).unwrap()).unwrap();
        println!(
            "probe_move_dup.movable_list\t{:?} converged={}",
            l1.get_value(),
            l1.get_value() == d2.get_movable_list("l").get_value()
        );
    }

    // c. Undo scope, for both layouts.
    for layout in [Layout::Map, Layout::Tree] {
        let name = if layout == Layout::Map { "map" } else { "tree" };
        let mut a = Replica::build(layout, &small);
        a.doc.set_peer_id(1).unwrap();
        let bdoc = LoroDoc::from_snapshot(&a.doc.export(ExportMode::Snapshot).unwrap()).unwrap();
        bdoc.set_peer_id(2).unwrap();
        let b = Replica::wrap(bdoc, layout);
        let mut undo = UndoManager::new(&a.doc);
        undo.set_merge_interval(0);
        let x0 = num(&a.record("s10").unwrap(), "x");
        a.record("s10").unwrap().insert("x", 111.0).unwrap();
        a.doc.commit();
        let vb = b.doc.oplog_vv();
        b.record("s10").unwrap().insert("y", 222.0).unwrap();
        b.record("s11").unwrap().insert("x", 333.0).unwrap();
        b.doc.commit();
        a.doc.import(&b.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        undo.undo().unwrap();
        println!(
            "probe_undo_scope.{name}\tafter undo: s10.x={} (was {x0}) s10.y={} s11.x={}",
            num(&a.record("s10").unwrap(), "x"),
            num(&a.record("s10").unwrap(), "y"),
            num(&a.record("s11").unwrap(), "x")
        );
        undo.redo().unwrap();
        println!(
            "probe_undo_scope.{name}\tafter redo: s10.x={} s10.y={}",
            num(&a.record("s10").unwrap(), "x"),
            num(&a.record("s10").unwrap(), "y")
        );

        // Delete then undo: is the whole record back, with text and nested map?
        let before = a.read().into_iter().find(|e| e.id == "s12").unwrap();
        let before_order: Vec<String> = a.read().into_iter().map(|e| e.id).collect();
        match layout {
            Layout::Map => a.doc.get_map("elements").delete("s12").unwrap(),
            Layout::Tree => a.tree().delete(a.nodes["s12"]).unwrap(),
        }
        a.doc.commit();
        let gone = a.read().iter().all(|e| e.id != "s12");
        // A remote edit to the deleted element made before the remote saw the delete.
        let vb = b.doc.oplog_vv();
        b.record("s12").unwrap().insert("w", 999.0).unwrap();
        b.doc.commit();
        a.doc.import(&b.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        undo.undo().unwrap();
        let after = a.read().into_iter().find(|e| e.id == "s12");
        let after_order: Vec<String> = a.read().into_iter().map(|e| e.id).collect();
        let same_but_w = after.as_ref().is_some_and(|x| {
            let mut x = x.clone();
            x.w = before.w;
            x == before
        });
        println!(
            "probe_undo_delete.{name}\tdeleted={gone} restored={} fields_equal_except_remote_w={same_but_w} w_after={:?} (remote set 999 while deleted) z_order_restored={}",
            after.is_some(),
            after.as_ref().map(|e| e.w),
            before_order == after_order
        );
        if let (Layout::Tree, Some(_)) = (layout, &after) {
            println!(
                "probe_undo_delete.tree\tsame TreeID alive again={}",
                !a.tree().is_node_deleted(&a.nodes["s12"]).unwrap()
            );
        }
        // Undo a subtree delete (container with children) in the tree layout.
        if layout == Layout::Tree {
            let count = a.read().len();
            a.tree().delete(a.nodes["s0"]).unwrap();
            a.doc.commit();
            let mid = a.read().len();
            undo.undo().unwrap();
            println!(
                "probe_undo_delete.tree_subtree\telements {count} -> {mid} -> {} after undo; converged_state_equal={}",
                a.read().len(),
                a.read().len() == count
            );
        }

        // Remote overwrote the same property after my change; then I undo.
        a.record("s13").unwrap().insert("x", 1.0).unwrap();
        a.doc.commit();
        let vb = b.doc.oplog_vv();
        b.doc.import(&a.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        let vb = b.doc.oplog_vv();
        b.record("s13").unwrap().insert("x", 2.0).unwrap();
        b.doc.commit();
        a.doc.import(&b.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        undo.undo().unwrap();
        println!(
            "probe_undo_conflict.{name}\tI set x=1, remote then set x=2, I undo: x={}",
            num(&a.record("s13").unwrap(), "x")
        );

        // d. Grouping: 20 commits as one undo step.
        let x_before = num(&a.record("s14").unwrap(), "x");
        let steps_before = undo.undo_count();
        undo.group_start().unwrap();
        for i in 0..20 {
            a.record("s14").unwrap().insert("x", f64::from(i)).unwrap();
            a.doc.commit();
        }
        undo.group_end();
        let steps = undo.undo_count() - steps_before;
        undo.undo().unwrap();
        println!(
            "probe_undo_grouping.{name}\t20 commits in group_start/group_end = {steps} undo step(s); after one undo x={} (before drag {x_before})",
            num(&a.record("s14").unwrap(), "x")
        );

        // Undo of a label edit while a remote types in the same label.
        let label = |r: &Replica| r.record("s15").unwrap().get("label").unwrap().get_deep_value();
        let vb = b.doc.oplog_vv();
        b.doc.import(&a.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        let text = a.record("s15").unwrap().get("label").unwrap().into_container().unwrap().into_text().unwrap();
        text.insert(0, "MINE ").unwrap();
        a.doc.commit();
        let vb = b.doc.oplog_vv();
        let tb = b.record("s15").unwrap().get("label").unwrap().into_container().unwrap().into_text().unwrap();
        tb.insert(tb.len_unicode(), " THEIRS").unwrap();
        b.doc.commit();
        a.doc.import(&b.doc.export(ExportMode::updates(&vb)).unwrap()).unwrap();
        let merged = label(&a);
        undo.undo().unwrap();
        println!("probe_undo_text.{name}\tmerged={merged:?} after my undo={:?}", label(&a));
    }

    // e. Rich text.
    {
        let d1 = LoroDoc::new();
        d1.set_peer_id(1).unwrap();
        let mut styles = StyleConfigMap::new();
        styles.insert("bold".into(), StyleConfig { expand: ExpandType::After });
        d1.config_text_style(styles.clone());
        let t1 = d1.get_text("t");
        t1.insert(0, "hello world").unwrap();
        d1.commit();
        let d2 = LoroDoc::from_snapshot(&d1.export(ExportMode::Snapshot).unwrap()).unwrap();
        d2.set_peer_id(2).unwrap();
        d2.config_text_style(styles);
        let vv = d1.oplog_vv();
        t1.mark(0..5, "bold", true).unwrap();
        d1.commit();
        d2.get_text("t").insert(3, "XX").unwrap();
        d2.commit();
        d1.import(&d2.export(ExportMode::updates(&vv)).unwrap()).unwrap();
        d2.import(&d1.export(ExportMode::updates(&vv)).unwrap()).unwrap();
        println!(
            "probe_richtext\tto_delta={:?} converged={}",
            t1.to_delta(),
            t1.to_delta() == d2.get_text("t").to_delta()
        );
    }
}

fn main() {
    println!("library\tloro {}", loro::LORO_VERSION);
    measure(Layout::Map, "map");
    measure(Layout::Tree, "tree");
    probes();
}
