//! Shapes of Loro events and a few behaviours the binding relies on.
use loro::{ContainerTrait, ExportMode, LoroDoc, LoroMap, LoroText, LoroTree, UndoManager, TreeParentId};
use std::sync::{Arc, Mutex};

fn main() {
    let doc = LoroDoc::new();
    doc.set_peer_id(1).unwrap();
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let l2 = log.clone();
    let _sub = doc.subscribe_root(Arc::new(move |e| {
        let mut out = l2.lock().unwrap();
        out.push(format!("EVENT by={:?} origin={:?}", e.triggered_by, e.origin));
        for c in &e.events {
            let path: Vec<String> = c.path.iter().map(|(id, ix)| format!("{id}/{ix:?}")).collect();
            out.push(format!("  target={} path=[{}] diff={:?}", c.target, path.join(", "), c.diff));
        }
    }));
    let dump = |what: &str| {
        println!("--- {what}");
        for l in log.lock().unwrap().drain(..) {
            println!("{}", &l[..l.len().min(900)]);
        }
    };
    let pages = doc.get_map("pages");
    let page = pages.insert_container("p1", LoroMap::new()).unwrap();
    page.insert("name", "Page-1").unwrap();
    let tree = page.insert_container("tree", LoroTree::new()).unwrap();
    let root = tree.create(TreeParentId::Root).unwrap();
    let a = tree.create(root).unwrap();
    let b = tree.create(a).unwrap();
    let meta = tree.get_meta(b).unwrap();
    meta.insert("id", "b").unwrap();
    let label = meta.insert_container("label", LoroText::new()).unwrap();
    label.insert(0, "hi").unwrap();
    println!("pre-commit read: {:?}", meta.get_deep_value());
    doc.commit();
    dump("create page, tree, 3 nodes");

    let mut undo = UndoManager::new(&doc);
    undo.set_merge_interval(0);
    meta.insert("x", 5.0).unwrap();
    label.insert(2, "!").unwrap();
    let style = meta.insert_container("style", LoroMap::new()).unwrap();
    style.insert("fill", "red").unwrap();
    doc.commit();
    dump("edit meta, label, nested style");

    tree.delete(a).unwrap();
    doc.commit();
    dump("delete subtree root a (b is its child)");
    println!("children(a) after delete: {:?}; b deleted={:?}; nodes={:?}", tree.children(a), tree.is_node_deleted(&b), tree.nodes().len());
    undo.undo().unwrap();
    dump("undo delete");
    println!("b deleted={:?} meta={:?}", tree.is_node_deleted(&b), tree.get_meta(b).unwrap().get_deep_value());

    // Page delete and undo: are nodes the same TreeIDs?
    pages.delete("p1").unwrap();
    doc.commit();
    dump("delete page");
    undo.undo().unwrap();
    dump("undo delete page");
    let v = pages.get_deep_value();
    println!("pages after undo: {v:?}");
    let page2 = pages.get("p1").unwrap().into_container().unwrap().into_map().unwrap();
    let tree2 = page2.get("tree").unwrap().into_container().unwrap().into_tree().unwrap();
    println!("tree container same id={} nodes={:?} old b alive in new tree={:?}", tree2.id() == tree.id(), tree2.nodes(), tree2.contains(b));

    // Excluded origin and revert_to.
    undo.add_exclude_origin_prefix("sys:");
    let before = doc.oplog_frontiers();
    let n = undo.undo_count();
    page2.insert("name", "X").unwrap();
    doc.set_next_commit_origin("sys:abort");
    doc.commit();
    doc.set_next_commit_origin("sys:abort");
    doc.revert_to(&before).unwrap();
    doc.commit();
    dump("excluded commit and revert_to");
    println!("name after revert={:?} undo_count {} -> {}", page2.get("name").map(|v| v.get_deep_value()), n, undo.undo_count());

    // Out-of-order import.
    let d1 = LoroDoc::new();
    d1.set_peer_id(7).unwrap();
    let m = d1.get_map("m");
    let v0 = d1.oplog_vv();
    m.insert("a", 1).unwrap();
    d1.commit();
    let v1 = d1.oplog_vv();
    let u1 = d1.export(ExportMode::updates(&v0)).unwrap();
    m.insert("b", 2).unwrap();
    d1.commit();
    let u2 = d1.export(ExportMode::updates(&v1)).unwrap();
    let d2 = LoroDoc::new();
    let s = d2.import(&u2).unwrap();
    println!("import later update first: pending={:?} value={:?}", s.pending, d2.get_deep_value());
    let s = d2.import(&u1).unwrap();
    println!("then the earlier: pending={:?} value={:?}", s.pending, d2.get_deep_value());
    let s = d2.import(&u1).unwrap();
    println!("duplicate: success={:?} value={:?}", s.success, d2.get_deep_value());
}
