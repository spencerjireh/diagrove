//! DM1 spike: the shared scenario on Yrs. Prints `key<TAB>value` lines.
//!
//! Model: root map `elements` (id -> nested Y.Map record). Scalars are map entries
//! (last-writer-wins), `style` is a nested Y.Map, `label` a Y.Text, `points` one atomic
//! `Any::Array`, `passthrough` one atomic JSON string.

use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use scenario::{Elem, Op};
use yrs::types::text::YChange;
use yrs::types::Attrs;
use yrs::undo::UndoManager;
use yrs::updates::decoder::Decode;
use yrs::{
    Any, Doc, GetString, Map, MapPrelim, MapRef, Out, ReadTxn, StateVector, Text, TextPrelim,
    TextRef, Transact, TransactionMut, Update,
};

const RUNS: usize = 5;

fn out(key: &str, value: impl std::fmt::Display) {
    println!("{key}\t{value}");
}

// ---------- passthrough as one JSON string (array of [key, value] pairs) ----------

fn json_str(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o.push('"');
}

fn passthrough_encode(p: &[(String, String)]) -> String {
    let mut o = String::from("[");
    for (i, (k, v)) in p.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('[');
        json_str(k, &mut o);
        o.push(',');
        json_str(v, &mut o);
        o.push(']');
    }
    o.push(']');
    o
}

fn passthrough_decode(s: &str) -> Vec<(String, String)> {
    let mut strings = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut cur = String::new();
            loop {
                match chars.next().expect("unterminated string") {
                    '\\' => cur.push(chars.next().unwrap()),
                    '"' => break,
                    c => cur.push(c),
                }
            }
            strings.push(cur);
        }
    }
    strings.chunks(2).map(|c| (c[0].clone(), c[1].clone())).collect()
}

fn style_pairs(style: &str) -> Vec<(&str, &str)> {
    style
        .split(';')
        .filter(|s| !s.is_empty())
        .map(|kv| kv.split_once('=').unwrap_or((kv, "")))
        .collect()
}

fn style_sorted(style: &str) -> String {
    let mut p = style_pairs(style);
    p.sort();
    p.iter().map(|(k, v)| format!("{k}={v};")).collect()
}

// ---------- document model ----------

fn opt_any(v: &Option<String>) -> Any {
    match v {
        Some(s) => Any::from(s.as_str()),
        None => Any::Null,
    }
}

fn insert_record(txn: &mut TransactionMut, elements: &MapRef, e: &Elem, ord: &str) {
    let rec: MapRef = elements.insert(txn, e.id.as_str(), MapPrelim::default());
    rec.insert(txn, "kind", e.kind as i64);
    rec.insert(txn, "parent", opt_any(&e.parent));
    rec.insert(txn, "ord", ord);
    rec.insert(txn, "x", e.x);
    rec.insert(txn, "y", e.y);
    rec.insert(txn, "w", e.w);
    rec.insert(txn, "h", e.h);
    let style: MapRef = rec.insert(txn, "style", MapPrelim::default());
    for (k, v) in style_pairs(&e.style) {
        style.insert(txn, k, v);
    }
    rec.insert(txn, "label", TextPrelim::new(e.label.as_str()));
    rec.insert(txn, "source", opt_any(&e.source));
    rec.insert(txn, "target", opt_any(&e.target));
    rec.insert(txn, "points", Any::from(e.points.clone()));
    rec.insert(txn, "passthrough", passthrough_encode(&e.passthrough));
}

fn build(diagram: &[Elem]) -> Doc {
    let doc = Doc::with_client_id(100);
    let elements = doc.get_or_insert_map("elements");
    {
        let mut txn = doc.transact_mut();
        for (i, e) in diagram.iter().enumerate() {
            insert_record(&mut txn, &elements, e, &format!("{i:08}"));
        }
    }
    doc
}

fn load(client: u64, snapshot_v1: &[u8]) -> (Doc, MapRef) {
    let doc = Doc::with_client_id(client);
    let elements = doc.get_or_insert_map("elements");
    doc.transact_mut()
        .apply_update(Update::decode_v1(snapshot_v1).unwrap())
        .unwrap();
    (doc, elements)
}

fn rec_of<T: ReadTxn>(txn: &T, elements: &MapRef, id: &str) -> Option<MapRef> {
    match elements.get(txn, id) {
        Some(Out::YMap(m)) => Some(m),
        _ => None,
    }
}

fn get_f64<T: ReadTxn>(txn: &T, rec: &MapRef, key: &str) -> f64 {
    match rec.get(txn, key) {
        Some(Out::Any(Any::Number(n))) => n.as_f64().unwrap(),
        other => panic!("{key}: not a number: {other:?}"),
    }
}

fn get_opt_str<T: ReadTxn>(txn: &T, rec: &MapRef, key: &str) -> Option<String> {
    match rec.get(txn, key) {
        Some(Out::Any(Any::String(s))) => Some(s.to_string()),
        Some(Out::Any(Any::Null)) => None,
        other => panic!("{key}: not a string/null: {other:?}"),
    }
}

/// Reads one record back. The style string is re-joined in the map's iteration order.
fn read_elem<T: ReadTxn>(txn: &T, id: &str, rec: &MapRef) -> (String, Elem) {
    let style = match rec.get(txn, "style") {
        Some(Out::YMap(m)) => m
            .iter(txn)
            .map(|(k, v)| format!("{k}={};", v.to_string(txn)))
            .collect::<String>(),
        other => panic!("style: {other:?}"),
    };
    let label = match rec.get(txn, "label") {
        Some(Out::YText(t)) => t.get_string(txn),
        other => panic!("label: {other:?}"),
    };
    let points = match rec.get(txn, "points") {
        Some(Out::Any(Any::Array(a))) => a
            .iter()
            .map(|v| match v {
                Any::Number(n) => n.as_f64().unwrap(),
                _ => panic!("point"),
            })
            .collect(),
        other => panic!("points: {other:?}"),
    };
    let e = Elem {
        id: id.to_owned(),
        parent: get_opt_str(txn, rec, "parent"),
        kind: get_f64(txn, rec, "kind") as u8,
        x: get_f64(txn, rec, "x"),
        y: get_f64(txn, rec, "y"),
        w: get_f64(txn, rec, "w"),
        h: get_f64(txn, rec, "h"),
        style,
        label,
        source: get_opt_str(txn, rec, "source"),
        target: get_opt_str(txn, rec, "target"),
        points,
        passthrough: passthrough_decode(&get_opt_str(txn, rec, "passthrough").unwrap()),
    };
    (get_opt_str(txn, rec, "ord").unwrap(), e)
}

fn read_all(doc: &Doc, elements: &MapRef) -> Vec<(String, Elem)> {
    let txn = doc.transact();
    let mut v: Vec<(String, Elem)> = elements
        .iter(&txn)
        .map(|(id, val)| match val {
            Out::YMap(rec) => read_elem(&txn, id, &rec),
            other => panic!("record: {other:?}"),
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Deterministic plain dump of all elements, for convergence checks.
fn dump(doc: &Doc, elements: &MapRef) -> String {
    let mut m = BTreeMap::new();
    for (ord, mut e) in read_all(doc, elements) {
        e.style = style_sorted(&e.style);
        m.insert(e.id.clone(), format!("{ord} {e:?}"));
    }
    m.into_iter().map(|(k, v)| format!("{k}: {v}\n")).collect()
}

/// Applies one op in its own transaction. Returns false if it was skipped.
fn apply(doc: &Doc, elements: &MapRef, op: &Op, ord_tag: &str, n: usize) -> bool {
    let mut txn = doc.transact_mut();
    match op {
        Op::Move { id, x, y } => {
            let Some(rec) = rec_of(&txn, elements, id) else { return false };
            rec.insert(&mut txn, "x", *x);
            rec.insert(&mut txn, "y", *y);
        }
        Op::Style { id, key, value } => {
            let Some(rec) = rec_of(&txn, elements, id) else { return false };
            let Some(Out::YMap(style)) = rec.get(&txn, "style") else { return false };
            style.insert(&mut txn, *key, value.as_str());
        }
        Op::Type { id, at, ch } => {
            let Some(rec) = rec_of(&txn, elements, id) else { return false };
            let Some(Out::YText(label)) = rec.get(&txn, "label") else { return false };
            let len = label.len(&txn);
            let mut buf = [0u8; 4];
            label.insert(&mut txn, (*at as u32).min(len), ch.encode_utf8(&mut buf));
        }
        Op::Reparent { id, parent } => {
            let Some(rec) = rec_of(&txn, elements, id) else { return false };
            rec.insert(&mut txn, "parent", parent.as_str());
            rec.insert(&mut txn, "ord", format!("r{ord_tag}{n:08}"));
        }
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
            insert_record(&mut txn, elements, &e, &format!("c{ord_tag}{n:08}"));
        }
        Op::Delete { id } => {
            if elements.remove(&mut txn, id).is_none() {
                return false;
            }
        }
    }
    true
}

fn apply_all(doc: &Doc, elements: &MapRef, ops: &[Op], tag: &str) -> usize {
    let mut skipped = 0;
    for (n, op) in ops.iter().enumerate() {
        if !apply(doc, elements, op, tag, n) {
            skipped += 1;
        }
    }
    skipped
}

fn sv(doc: &Doc) -> StateVector {
    doc.transact().state_vector()
}

fn import(doc: &Doc, update_v1: &[u8]) {
    doc.transact_mut_with("remote")
        .apply_update(Update::decode_v1(update_v1).unwrap())
        .unwrap();
}

fn set_num(doc: &Doc, elements: &MapRef, id: &str, key: &str, v: f64) {
    let mut txn = doc.transact_mut();
    let rec = rec_of(&txn, elements, id).unwrap();
    rec.insert(&mut txn, key, v);
}

fn set_str(doc: &Doc, elements: &MapRef, id: &str, key: &str, v: &str) {
    let mut txn = doc.transact_mut();
    let rec = rec_of(&txn, elements, id).unwrap();
    rec.insert(&mut txn, key, v);
}

fn num(doc: &Doc, elements: &MapRef, id: &str, key: &str) -> f64 {
    let txn = doc.transact();
    get_f64(&txn, &rec_of(&txn, elements, id).unwrap(), key)
}

/// Sends everything `from` has that `to` lacks.
fn sync_one_way(from: &Doc, to: &Doc) {
    let u = from.transact().encode_diff_v1(&sv(to));
    import(to, &u);
}

fn main() {
    let diagram = scenario::diagram();
    out("library", "yrs 0.28.2");
    out("elements", diagram.len());

    // 1. build
    let (build_ms, doc) = scenario::time_ms(RUNS, || build(&diagram));
    out("build_ms", format!("{build_ms:.3}"));

    // 2. snapshot
    let snap_v1 = doc.transact().encode_state_as_update_v1(&StateVector::default());
    let snap_v2 = doc.transact().encode_state_as_update_v2(&StateVector::default());
    out("snapshot_bytes", format!("{} (encode_state_as_update_v1)", snap_v1.len()));
    out("snapshot_v2_bytes", format!("{} (encode_state_as_update_v2)", snap_v2.len()));
    let (enc1, _) = scenario::time_ms(RUNS, || {
        doc.transact().encode_state_as_update_v1(&StateVector::default())
    });
    let (enc2, _) = scenario::time_ms(RUNS, || {
        doc.transact().encode_state_as_update_v2(&StateVector::default())
    });
    out("snapshot_encode_v1_ms", format!("{enc1:.3}"));
    out("snapshot_encode_v2_ms", format!("{enc2:.3}"));

    // 3. load + read back
    let (load_ms, read) = scenario::time_ms(RUNS, || {
        let (d, els) = load(1, &snap_v1);
        read_all(&d, &els)
    });
    out("load_ms", format!("{load_ms:.3} (decode v1 + apply + read all elements)"));
    let (load_only_ms, _) = scenario::time_ms(RUNS, || load(1, &snap_v1));
    out("load_only_ms", format!("{load_only_ms:.3} (decode v1 + apply, no read)"));
    let (load_v2_ms, read_v2) = scenario::time_ms(RUNS, || {
        let d = Doc::with_client_id(1);
        let els = d.get_or_insert_map("elements");
        d.transact_mut()
            .apply_update(Update::decode_v2(&snap_v2).unwrap())
            .unwrap();
        read_all(&d, &els)
    });
    out("load_v2_ms", format!("{load_v2_ms:.3} (decode v2 + apply + read all elements)"));
    assert_eq!(read.len(), diagram.len());
    let mut order_preserved = true;
    for (got, want) in read.iter().zip(diagram.iter()) {
        if got.1.style != want.style {
            order_preserved = false;
        }
        let mut g = got.1.clone();
        let mut w = want.clone();
        g.style = style_sorted(&g.style);
        w.style = style_sorted(&w.style);
        assert_eq!(g, w);
    }
    assert_eq!(
        read_v2.iter().map(|e| &e.1.id).collect::<Vec<_>>(),
        read.iter().map(|e| &e.1.id).collect::<Vec<_>>()
    );
    out("readback_equal", "true (5002 elements, sorted by ord, styles compared as sorted key/value sets)");
    out("style_order_preserved", order_preserved);

    // 4. apply 10k ops, each its own transaction
    let ops_a = scenario::ops(11, "a", 10_000);
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..RUNS {
        let (d, els) = load(1, &snap_v1);
        let before = sv(&d);
        let t = Instant::now();
        let skipped = apply_all(&d, &els, &ops_a, "a");
        times.push(t.elapsed().as_secs_f64() * 1e3);
        last = Some((d, before, skipped));
    }
    let (d, before, skipped) = last.unwrap();
    out("apply_10k_ms", format!("{:.3} (10000 transactions, {skipped} ops skipped)", scenario::median(times)));
    out("update_10k_bytes", format!("{} (encode_diff_v1 against the pre-op state vector)", d.transact().encode_diff_v1(&before).len()));
    out("update_10k_v2_bytes", d.transact().encode_diff_v2(&before).len());
    out("snapshot_after_10k_bytes", d.transact().encode_state_as_update_v1(&StateVector::default()).len());
    out("snapshot_after_10k_v2_bytes", d.transact().encode_state_as_update_v2(&StateVector::default()).len());
    {
        // What the editor would actually send: one update per transaction.
        let (d2, els2) = load(1, &snap_v1);
        let total = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let t2 = total.clone();
        d2.observe_update_v1("size", move |_, e| t2.set(t2.get() + e.update.len()))
            .unwrap();
        apply_all(&d2, &els2, &ops_a, "a");
        out("update_10k_per_txn_sum_bytes", format!("{} (sum of the 10000 per-transaction v1 updates)", total.get()));
    }
    drop(d);

    // 5. merge
    let ops_ma = scenario::ops(21, "a", 5_000);
    let ops_mb = scenario::ops(22, "b", 5_000);
    let (mut t_ab, mut t_ba, mut t_sum) = (Vec::new(), Vec::new(), Vec::new());
    let mut last = None;
    for _ in 0..RUNS {
        let (a, ea) = load(1, &snap_v1);
        let (b, eb) = load(2, &snap_v1);
        let (sa, sb) = (sv(&a), sv(&b));
        apply_all(&a, &ea, &ops_ma, "a");
        apply_all(&b, &eb, &ops_mb, "b");
        let ua = a.transact().encode_diff_v1(&sa);
        let ub = b.transact().encode_diff_v1(&sb);
        let t = Instant::now();
        import(&a, &ub);
        let ab = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        import(&b, &ua);
        let ba = t.elapsed().as_secs_f64() * 1e3;
        t_ab.push(ab);
        t_ba.push(ba);
        t_sum.push(ab + ba);
        last = Some((a, ea, b, eb, ua.len(), ub.len()));
    }
    let (a, ea, b, eb, ua_len, ub_len) = last.unwrap();
    out(
        "merge_ms",
        format!(
            "{:.3} (A imports B: {:.3}, B imports A: {:.3})",
            scenario::median(t_sum),
            scenario::median(t_ab),
            scenario::median(t_ba)
        ),
    );
    let (da, db) = (dump(&a, &ea), dump(&b, &eb));
    assert_eq!(da, db);
    out("converged", "true");
    out("merged_elements", ea.len(&a.transact()));
    out("merge_update_bytes", format!("A: {ua_len}, B: {ub_len} (encode_diff_v1)"));

    // 6a. parent cycle
    {
        let (a, ea) = load(1, &snap_v1);
        let (b, eb) = load(2, &snap_v1);
        set_str(&a, &ea, "s300", "parent", "s301");
        set_str(&b, &eb, "s301", "parent", "s300");
        sync_one_way(&a, &b);
        sync_one_way(&b, &a);
        let txn = a.transact();
        let p = |id: &str| get_opt_str(&txn, &rec_of(&txn, &ea, id).unwrap(), "parent");
        let mut seen = HashSet::new();
        let mut cur = Some("s300".to_owned());
        let mut cycle = false;
        while let Some(id) = cur {
            if !seen.insert(id.clone()) {
                cycle = true;
                break;
            }
            cur = p(&id);
        }
        out(
            "probe_cycle",
            format!(
                "cycle={cycle}; after merge s300.parent={:?}, s301.parent={:?}; both writes survive (independent LWW registers), nothing in the library detects it",
                p("s300"),
                p("s301")
            ),
        );
    }

    // 6b. native move
    out(
        "probe_move_dup",
        "no native move in yrs 0.28.2: the crate source has no move_to/move_range/ContentMove (grep finds nothing), Array exposes insert/insert_range/push/remove only; a move is delete+insert, which duplicates under concurrent moves of the same item. Not run.",
    );

    // 6c. undo scope
    {
        let (a, ea) = load(1, &snap_v1);
        let (b, eb) = load(2, &snap_v1);
        let orig = (num(&a, &ea, "s10", "x"), num(&a, &ea, "s10", "y"), num(&a, &ea, "s11", "x"));
        let mut mgr: UndoManager<()> = UndoManager::new();
        mgr.expand_scope(&a, &ea);
        set_num(&a, &ea, "s10", "x", 111.0);
        mgr.reset();
        set_num(&b, &eb, "s10", "y", 222.0);
        set_num(&b, &eb, "s11", "x", 333.0);
        sync_one_way(&b, &a);
        let stack = mgr.undo_stack().len();
        let did = mgr.undo_blocking();
        let after_undo = (num(&a, &ea, "s10", "x"), num(&a, &ea, "s10", "y"), num(&a, &ea, "s11", "x"));
        let redid = mgr.redo_blocking();
        let after_redo = (num(&a, &ea, "s10", "x"), num(&a, &ea, "s10", "y"), num(&a, &ea, "s11", "x"));
        out(
            "probe_undo_scope",
            format!(
                "UndoManager in crate: yes (yrs::undo::UndoManager, scope = root `elements` map, remote updates applied with origin \"remote\"). original (s10.x,s10.y,s11.x)={orig:?}; undo stack before undo={stack}; undo returned {did} -> {after_undo:?}; redo returned {redid} -> {after_redo:?}"
            ),
        );

        // delete a whole record, then undo
        let before = {
            let txn = a.transact();
            read_elem(&txn, "s12", &rec_of(&txn, &ea, "s12").unwrap())
        };
        mgr.reset();
        ea.remove(&mut a.transact_mut(), "s12");
        let gone = rec_of(&a.transact(), &ea, "s12").is_none();
        mgr.reset();
        let did = mgr.undo_blocking();
        let txn = a.transact();
        let back = rec_of(&txn, &ea, "s12").map(|r| read_elem(&txn, "s12", &r));
        let same = back.as_ref().map(|b| {
            let (mut x, mut y) = (b.1.clone(), before.1.clone());
            x.style = style_sorted(&x.style);
            y.style = style_sorted(&y.style);
            x == y && b.0 == before.0
        });
        out(
            "probe_undo_delete_record",
            format!(
                "deleted={gone}; undo returned {did}; record present={}; all fields equal to before (incl. label text and nested style map)={:?}; label={:?}; style={:?}",
                back.is_some(),
                same,
                back.as_ref().map(|b| b.1.label.clone()),
                back.as_ref().map(|b| b.1.style.clone())
            ),
        );
        drop(txn);

        // local set, then a causally later remote set of the same key, then undo
        let orig13 = num(&a, &ea, "s13", "x");
        mgr.reset();
        set_num(&a, &ea, "s13", "x", 1.0);
        mgr.reset();
        sync_one_way(&a, &b);
        set_num(&b, &eb, "s13", "x", 2.0);
        sync_one_way(&b, &a);
        let did = mgr.undo_blocking();
        out(
            "probe_undo_overwritten",
            format!(
                "original s13.x={orig13}; A set 1, B (having seen it) set 2, A undoes: undo returned {did}, s13.x={} (remote overwrite is kept; A's undo of the overwritten value is a no-op)",
                num(&a, &ea, "s13", "x")
            ),
        );

        // same but truly concurrent (B has not seen A's write)
        let orig14 = num(&a, &ea, "s14", "x");
        mgr.reset();
        set_num(&a, &ea, "s14", "x", 1.0);
        mgr.reset();
        set_num(&b, &eb, "s14", "x", 2.0);
        sync_one_way(&b, &a);
        let merged = num(&a, &ea, "s14", "x");
        let did = mgr.undo_blocking();
        out(
            "probe_undo_concurrent_overwrite",
            format!(
                "original s14.x={orig14}; A (client 1) set 1 and B (client 2) set 2 concurrently; merged value on A={merged}; undo returned {did}, s14.x={}",
                num(&a, &ea, "s14", "x")
            ),
        );

        // Remote update applied WITHOUT an origin: is it captured as a local undo step?
        let (c, ec) = load(3, &snap_v1);
        let mut mgr2: UndoManager<()> = UndoManager::new();
        mgr2.expand_scope(&c, &ec);
        let o = num(&c, &ec, "s20", "x");
        set_num(&b, &eb, "s20", "x", 999.0);
        let u = b.transact().encode_diff_v1(&sv(&c));
        c.transact_mut().apply_update(Update::decode_v1(&u).unwrap()).unwrap();
        let tracked = mgr2.undo_stack().len();
        mgr2.undo_blocking();
        out(
            "probe_undo_origin_filter",
            format!(
                "remote update applied through a plain transact_mut() (no origin): undo stack size={tracked}; after undo s20.x={} (original {o}, remote 999). The manager tracks origin-less transactions by default, so remote imports must carry an origin to be excluded.",
                num(&c, &ec, "s20", "x")
            ),
        );
    }

    // 6d. undo grouping
    {
        let (a, ea) = load(1, &snap_v1);
        let o = num(&a, &ea, "s10", "x");
        let mut mgr: UndoManager<()> = UndoManager::new();
        mgr.expand_scope(&a, &ea);
        for i in 0..20 {
            set_num(&a, &ea, "s10", "x", 1000.0 + i as f64);
        }
        let items_timeout = mgr.undo_stack().len();
        mgr.undo_blocking();
        let x_timeout = num(&a, &ea, "s10", "x");

        mgr.reset();
        for i in 0..20 {
            set_num(&a, &ea, "s10", "x", 2000.0 + i as f64);
            mgr.reset();
        }
        let items_reset = mgr.undo_stack().len();
        mgr.undo_blocking();
        let x_reset = num(&a, &ea, "s10", "x");

        // capture timeout 0: every transaction is its own step unless grouped by the app
        let (c, ec) = load(3, &snap_v1);
        let mut opts = yrs::undo::Options::<()>::default();
        opts.capture_timeout_millis = 0;
        let mut mgr0 = UndoManager::with_options(opts);
        mgr0.expand_scope(&c, &ec);
        for i in 0..20 {
            set_num(&c, &ec, "s10", "x", 3000.0 + i as f64);
        }
        let items_zero = mgr0.undo_stack().len();
        out(
            "probe_undo_grouping",
            format!(
                "20 move transactions inside the default 500 ms capture window -> {items_timeout} stack item(s), one undo gives s10.x={x_timeout} (original {o}); with UndoManager::reset() after each transaction -> {items_reset} item(s), one undo gives s10.x={x_reset}; with capture_timeout_millis=0 -> {items_zero} item(s). Grouping is by time window (Options::capture_timeout_millis, clock injectable via Options::timestamp) and reset() only SPLITS; there is no explicit begin/end group call, so a drag longer than the window is grouped only by using a large timeout plus reset() at gesture boundaries."
            ),
        );
    }

    // 6e. rich text
    {
        let a = Doc::with_client_id(1);
        let ta: TextRef = a.get_or_insert_text("t");
        let b = Doc::with_client_id(2);
        let tb: TextRef = b.get_or_insert_text("t");
        ta.insert(&mut a.transact_mut(), 0, "hello world");
        sync_one_way(&a, &b);
        let bold = Attrs::from([("bold".into(), true.into())]);
        ta.format(&mut a.transact_mut(), 0, 5, bold);
        tb.insert(&mut b.transact_mut(), 3, "XX");
        sync_one_way(&a, &b);
        sync_one_way(&b, &a);
        let runs = |d: &Doc, t: &TextRef| {
            let txn = d.transact();
            t.diff(&txn, YChange::identity)
                .into_iter()
                .map(|c| {
                    let attrs = match c.attributes {
                        Some(a) => {
                            let mut v: Vec<String> = a.iter().map(|(k, v)| format!("{k}={v}")).collect();
                            v.sort();
                            v.join(",")
                        }
                        None => "-".to_owned(),
                    };
                    format!("[{:?} {attrs}]", c.insert.to_string(&txn))
                })
                .collect::<String>()
        };
        let (ra, rb) = (runs(&a, &ta), runs(&b, &tb));
        out(
            "probe_richtext",
            format!(
                "text={:?}; runs on A={ra}; runs on B={rb}; replicas equal={}; read with Text::diff(&txn, YChange::identity) -> Vec<Diff> (insert + optional attributes); written with Text::format(index, len, Attrs)",
                ta.get_string(&a.transact()),
                ra == rb
            ),
        );
    }
}
