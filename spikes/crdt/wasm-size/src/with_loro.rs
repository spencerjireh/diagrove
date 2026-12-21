use loro::{ExportMode, LoroDoc, LoroMap, LoroText, TreeParentId, UndoManager};

pub fn run(seed: u32) -> usize {
    let a = LoroDoc::new();
    a.set_peer_id(u64::from(seed) + 1).unwrap();
    let tree = a.get_tree("tree");
    let root = tree.create(TreeParentId::Root).unwrap();
    let mut last = root;
    for i in 0..100u32 {
        let node = tree.create(root).unwrap();
        let m = tree.get_meta(node).unwrap();
        m.insert("id", format!("e{i}")).unwrap();
        m.insert("x", f64::from(i + seed)).unwrap();
        m.insert("y", f64::from(i)).unwrap();
        let label = m.insert_container("label", LoroText::new()).unwrap();
        label.insert(0, "label").unwrap();
        let style = m.insert_container("style", LoroMap::new()).unwrap();
        style.insert("fillColor", "#ffffff").unwrap();
        last = node;
    }
    a.commit();
    let snapshot = a.export(ExportMode::Snapshot).unwrap();
    let b = LoroDoc::from_snapshot(&snapshot).unwrap();
    b.set_peer_id(u64::from(seed) + 2).unwrap();
    let mut undo = UndoManager::new(&a);
    let before = a.oplog_vv();
    tree.get_meta(last).unwrap().insert("x", 1.5).unwrap();
    tree.mov(last, TreeParentId::Root).unwrap();
    a.commit();
    b.import(&a.export(ExportMode::updates(&before)).unwrap()).unwrap();
    undo.undo().unwrap();
    snapshot.len() + b.get_tree("tree").nodes().len()
}
