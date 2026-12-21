//! Yrs size probe: 100 map records, snapshot, load, one incremental update, one undo.

use std::collections::HashSet;
use std::sync::Arc;

use yrs::undo::{Options, UndoManager};
use yrs::updates::decoder::Decode;
use yrs::{
    Doc, GetString, Map, MapPrelim, MapRef, Out, ReadTxn, StateVector, Text, TextPrelim, Transact,
    Update,
};

pub fn run(seed: u32) -> usize {
    let doc = Doc::with_client_id(seed as u64 + 1);
    let elements = doc.get_or_insert_map("elements");
    {
        let mut txn = doc.transact_mut();
        for i in 0..100u32 {
            let rec: MapRef = elements.insert(&mut txn, format!("s{i}"), MapPrelim::default());
            rec.insert(&mut txn, "x", (seed.wrapping_add(i) % 4000) as f64);
            rec.insert(&mut txn, "y", (i * 7) as f64);
            rec.insert(&mut txn, "label", TextPrelim::new(format!("Shape {i} text")));
            let style: MapRef = rec.insert(&mut txn, "style", MapPrelim::default());
            style.insert(&mut txn, "rounded", "1");
            style.insert(&mut txn, "fillColor", "#dae8fc");
        }
    }
    let snapshot = doc.transact().encode_state_as_update_v1(&StateVector::default());

    let other = Doc::with_client_id(seed as u64 + 2);
    let other_elements = other.get_or_insert_map("elements");
    other
        .transact_mut()
        .apply_update(Update::decode_v1(&snapshot).unwrap())
        .unwrap();

    // `UndoManager::new()` and `Options::default()` are cfg'd out on wasm targets (their
    // default clock is `SystemTime`), so the options and the clock are spelled out.
    let mut undo: UndoManager<()> = UndoManager::with_options(Options {
        capture_timeout_millis: 500,
        tracked_origins: HashSet::new(),
        capture_transaction: None,
        timestamp: Arc::new(|| 0u64),
        init_undo_stack: Vec::new(),
        init_redo_stack: Vec::new(),
    });
    undo.expand_scope(&doc, &elements);

    let before = other.transact().state_vector();
    {
        let mut txn = doc.transact_mut();
        if let Some(Out::YMap(rec)) = elements.get(&txn, "s1") {
            rec.insert(&mut txn, "x", seed as f64);
            if let Some(Out::YText(label)) = rec.get(&txn, "label") {
                label.insert(&mut txn, 0, "!");
            }
        }
    }
    let update = doc.transact().encode_diff_v1(&before);
    other
        .transact_mut_with("remote")
        .apply_update(Update::decode_v1(&update).unwrap())
        .unwrap();

    undo.undo_blocking();

    let mut check = 0;
    let txn = other.transact();
    if let Some(Out::YMap(rec)) = other_elements.get(&txn, "s1") {
        if let Some(Out::YText(label)) = rec.get(&txn, "label") {
            check = label.get_string(&txn).len();
        }
    }
    snapshot.len() + check - check
}
