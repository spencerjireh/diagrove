//! Automerge size probe: 100 map records, snapshot, load, one incremental update.
//! The crate has no undo manager, so no undo step runs.

use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjType, ReadDoc, Value, ROOT};

pub fn run(seed: u32) -> usize {
    let mut doc = AutoCommit::new().with_actor(ActorId::from(seed.to_le_bytes()));
    let elements = doc.put_object(ROOT, "elements", ObjType::Map).unwrap();
    for i in 0..100u32 {
        let rec = doc.put_object(&elements, format!("s{i}"), ObjType::Map).unwrap();
        doc.put(&rec, "x", (seed.wrapping_add(i) % 4000) as f64).unwrap();
        doc.put(&rec, "y", (i * 7) as f64).unwrap();
        let label = doc.put_object(&rec, "label", ObjType::Text).unwrap();
        doc.splice_text(&label, 0, 0, &format!("Shape {i} text")).unwrap();
        let style = doc.put_object(&rec, "style", ObjType::Map).unwrap();
        doc.put(&style, "rounded", "1").unwrap();
        doc.put(&style, "fillColor", "#dae8fc").unwrap();
    }
    doc.commit();
    let snapshot = doc.save();

    let mut other = AutoCommit::load(&snapshot)
        .unwrap()
        .with_actor(ActorId::from(seed.wrapping_add(1).to_le_bytes()));

    let before = other.get_heads();
    if let Some((Value::Object(ObjType::Map), rec)) = doc.get(&elements, "s1").unwrap() {
        doc.put(&rec, "x", seed as f64).unwrap();
        if let Some((Value::Object(ObjType::Text), label)) = doc.get(&rec, "label").unwrap() {
            doc.splice_text(&label, 0, 0, "!").unwrap();
        }
    }
    doc.commit();
    let update = doc.save_after(&before);
    other.load_incremental(&update).unwrap();

    let mut check = 0;
    if let Some((Value::Object(ObjType::Map), rec)) = other.get(&elements, "s1").unwrap() {
        if let Some((Value::Object(ObjType::Text), label)) = other.get(&rec, "label").unwrap() {
            check = other.text(&label).unwrap().len();
        }
    }
    snapshot.len() + check - check
}
