//! DM1 spike: the shared scenario on Automerge. Prints `key<TAB>value` lines.
//!
//! Model: root key `elements` -> map (id -> nested map record). Scalars are map entries
//! (last-writer-wins with conflict retention), `style` a nested map, `label` a Text
//! object, `points` one atomic Bytes scalar (little-endian f64s; Automerge has no atomic
//! list scalar), `passthrough` one atomic JSON string.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Instant;

use automerge::marks::{ExpandMark, Mark};
use automerge::transaction::Transactable;
use automerge::{
    hydrate, ActorId, AutoCommit, ChangeHash, ObjId, ObjType, ReadDoc, ScalarValue, Span, Value,
    ROOT,
};
use scenario::{Elem, Op};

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

fn opt_scalar(v: &Option<String>) -> ScalarValue {
    match v {
        Some(s) => ScalarValue::from(s.as_str()),
        None => ScalarValue::Null,
    }
}

fn points_encode(p: &[f64]) -> Vec<u8> {
    p.iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn points_decode(b: &[u8]) -> Vec<f64> {
    b.chunks(8).map(|c| f64::from_le_bytes(c.try_into().unwrap())).collect()
}

fn insert_record(doc: &mut AutoCommit, elements: &ObjId, e: &Elem, ord: &str) {
    let rec = doc.put_object(elements, e.id.as_str(), ObjType::Map).unwrap();
    doc.put(&rec, "kind", e.kind as i64).unwrap();
    doc.put(&rec, "parent", opt_scalar(&e.parent)).unwrap();
    doc.put(&rec, "ord", ord).unwrap();
    doc.put(&rec, "x", e.x).unwrap();
    doc.put(&rec, "y", e.y).unwrap();
    doc.put(&rec, "w", e.w).unwrap();
    doc.put(&rec, "h", e.h).unwrap();
    let style = doc.put_object(&rec, "style", ObjType::Map).unwrap();
    for (k, v) in style_pairs(&e.style) {
        doc.put(&style, k, v).unwrap();
    }
    let label = doc.put_object(&rec, "label", ObjType::Text).unwrap();
    if !e.label.is_empty() {
        doc.splice_text(&label, 0, 0, &e.label).unwrap();
    }
    doc.put(&rec, "source", opt_scalar(&e.source)).unwrap();
    doc.put(&rec, "target", opt_scalar(&e.target)).unwrap();
    doc.put(&rec, "points", points_encode(&e.points)).unwrap();
    doc.put(&rec, "passthrough", passthrough_encode(&e.passthrough)).unwrap();
}

fn actor(n: u8) -> ActorId {
    ActorId::from([n; 16])
}

fn build(diagram: &[Elem]) -> AutoCommit {
    let mut doc = AutoCommit::new().with_actor(actor(100));
    let elements = doc.put_object(ROOT, "elements", ObjType::Map).unwrap();
    for (i, e) in diagram.iter().enumerate() {
        insert_record(&mut doc, &elements, e, &format!("{i:08}"));
    }
    doc.commit();
    doc
}

/// Same document through `batch_create_object` with a hydrate value tree.
fn build_batch(diagram: &[Elem]) -> AutoCommit {
    let mut doc = AutoCommit::new().with_actor(actor(100));
    let enc = doc.text_encoding();
    let s = |v: &Option<String>| hydrate::Value::Scalar(opt_scalar(v));
    let mut all: HashMap<String, hydrate::Value> = HashMap::new();
    for (i, e) in diagram.iter().enumerate() {
        let mut r: HashMap<String, hydrate::Value> = HashMap::new();
        r.insert("kind".into(), hydrate::Value::scalar(e.kind as i64));
        r.insert("parent".into(), s(&e.parent));
        r.insert("ord".into(), hydrate::Value::scalar(format!("{i:08}")));
        r.insert("x".into(), hydrate::Value::scalar(e.x));
        r.insert("y".into(), hydrate::Value::scalar(e.y));
        r.insert("w".into(), hydrate::Value::scalar(e.w));
        r.insert("h".into(), hydrate::Value::scalar(e.h));
        let st: HashMap<String, hydrate::Value> = style_pairs(&e.style)
            .into_iter()
            .map(|(k, v)| (k.to_owned(), hydrate::Value::scalar(v)))
            .collect();
        r.insert("style".into(), hydrate::Value::Map(st.into()));
        r.insert("label".into(), hydrate::Value::text(enc, &e.label));
        r.insert("source".into(), s(&e.source));
        r.insert("target".into(), s(&e.target));
        r.insert("points".into(), hydrate::Value::scalar(points_encode(&e.points)));
        r.insert("passthrough".into(), hydrate::Value::scalar(passthrough_encode(&e.passthrough)));
        all.insert(e.id.clone(), hydrate::Value::Map(r.into()));
    }
    doc.batch_create_object(ROOT, "elements", &hydrate::Value::Map(all.into()), false)
        .unwrap();
    doc.commit();
    doc
}

fn elements_of(doc: &AutoCommit) -> ObjId {
    match doc.get(ROOT, "elements").unwrap() {
        Some((Value::Object(ObjType::Map), id)) => id,
        other => panic!("elements: {other:?}"),
    }
}

fn load(n: u8, snapshot: &[u8]) -> (AutoCommit, ObjId) {
    let doc = AutoCommit::load(snapshot).unwrap().with_actor(actor(n));
    let elements = elements_of(&doc);
    (doc, elements)
}

fn rec_of(doc: &AutoCommit, elements: &ObjId, id: &str) -> Option<ObjId> {
    match doc.get(elements, id).unwrap() {
        Some((Value::Object(ObjType::Map), rec)) => Some(rec),
        _ => None,
    }
}

fn get_f64(doc: &AutoCommit, rec: &ObjId, key: &str) -> f64 {
    match doc.get(rec, key).unwrap() {
        Some((Value::Scalar(s), _)) => match s.as_ref() {
            ScalarValue::F64(f) => *f,
            ScalarValue::Int(i) => *i as f64,
            other => panic!("{key}: not a number: {other:?}"),
        },
        other => panic!("{key}: {other:?}"),
    }
}

fn get_opt_str(doc: &AutoCommit, rec: &ObjId, key: &str) -> Option<String> {
    match doc.get(rec, key).unwrap() {
        Some((Value::Scalar(s), _)) => match s.as_ref() {
            ScalarValue::Str(s) => Some(s.to_string()),
            ScalarValue::Null => None,
            other => panic!("{key}: not a string/null: {other:?}"),
        },
        other => panic!("{key}: {other:?}"),
    }
}

/// Reads one record back. The style string is re-joined in the map's iteration order.
fn read_elem(doc: &AutoCommit, id: &str, rec: &ObjId) -> (String, Elem) {
    let style = match doc.get(rec, "style").unwrap() {
        Some((Value::Object(ObjType::Map), st)) => doc
            .keys(&st)
            .map(|k| {
                let v = get_opt_str(doc, &st, &k).unwrap();
                format!("{k}={v};")
            })
            .collect::<String>(),
        other => panic!("style: {other:?}"),
    };
    let label = match doc.get(rec, "label").unwrap() {
        Some((Value::Object(ObjType::Text), t)) => doc.text(&t).unwrap(),
        other => panic!("label: {other:?}"),
    };
    let points = match doc.get(rec, "points").unwrap() {
        Some((Value::Scalar(s), _)) => match s.as_ref() {
            ScalarValue::Bytes(b) => points_decode(b),
            other => panic!("points: {other:?}"),
        },
        other => panic!("points: {other:?}"),
    };
    let e = Elem {
        id: id.to_owned(),
        parent: get_opt_str(doc, rec, "parent"),
        kind: get_f64(doc, rec, "kind") as u8,
        x: get_f64(doc, rec, "x"),
        y: get_f64(doc, rec, "y"),
        w: get_f64(doc, rec, "w"),
        h: get_f64(doc, rec, "h"),
        style,
        label,
        source: get_opt_str(doc, rec, "source"),
        target: get_opt_str(doc, rec, "target"),
        points,
        passthrough: passthrough_decode(&get_opt_str(doc, rec, "passthrough").unwrap()),
    };
    (get_opt_str(doc, rec, "ord").unwrap(), e)
}

fn read_all(doc: &AutoCommit, elements: &ObjId) -> Vec<(String, Elem)> {
    let mut v: Vec<(String, Elem)> = doc
        .keys(elements)
        .map(|id| {
            let rec = rec_of(doc, elements, &id).expect("record");
            read_elem(doc, &id, &rec)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Alternative read path: one `hydrate` call for the whole elements map, then plain Rust.
fn read_all_hydrate(doc: &AutoCommit, elements: &ObjId) -> Vec<(String, Elem)> {
    use hydrate::Value as H;
    let H::Map(all) = doc.hydrate(elements, None).unwrap() else { panic!("elements") };
    let f = |m: &hydrate::Map, k: &str| match m.get(k) {
        Some(H::Scalar(ScalarValue::F64(f))) => *f,
        Some(H::Scalar(ScalarValue::Int(i))) => *i as f64,
        other => panic!("{k}: {other:?}"),
    };
    let s = |m: &hydrate::Map, k: &str| match m.get(k) {
        Some(H::Scalar(ScalarValue::Str(s))) => Some(s.to_string()),
        Some(H::Scalar(ScalarValue::Null)) => None,
        other => panic!("{k}: {other:?}"),
    };
    let mut v: Vec<(String, Elem)> = all
        .iter()
        .map(|(id, rec)| {
            let H::Map(rec) = &rec.value else { panic!("record") };
            let Some(H::Map(st)) = rec.get("style") else { panic!("style") };
            let style = st
                .iter()
                .map(|(k, _)| format!("{k}={};", s(st, k).unwrap()))
                .collect::<String>();
            let Some(H::Text(label)) = rec.get("label") else { panic!("label") };
            let Some(H::Scalar(ScalarValue::Bytes(points))) = rec.get("points") else { panic!("points") };
            let e = Elem {
                id: id.clone(),
                parent: s(rec, "parent"),
                kind: f(rec, "kind") as u8,
                x: f(rec, "x"),
                y: f(rec, "y"),
                w: f(rec, "w"),
                h: f(rec, "h"),
                style,
                label: String::from(label),
                source: s(rec, "source"),
                target: s(rec, "target"),
                points: points_decode(points),
                passthrough: passthrough_decode(&s(rec, "passthrough").unwrap()),
            };
            (s(rec, "ord").unwrap(), e)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// Deterministic plain dump of all elements, for convergence checks.
fn dump(doc: &AutoCommit, elements: &ObjId) -> String {
    let mut m = BTreeMap::new();
    for (ord, mut e) in read_all(doc, elements) {
        e.style = style_sorted(&e.style);
        m.insert(e.id.clone(), format!("{ord} {e:?}"));
    }
    m.into_iter().map(|(k, v)| format!("{k}: {v}\n")).collect()
}

/// Applies one op and commits it as its own change. Returns false if it was skipped.
fn apply(doc: &mut AutoCommit, elements: &ObjId, op: &Op, ord_tag: &str, n: usize) -> bool {
    match op {
        Op::Move { id, x, y } => {
            let Some(rec) = rec_of(doc, elements, id) else { return false };
            doc.put(&rec, "x", *x).unwrap();
            doc.put(&rec, "y", *y).unwrap();
        }
        Op::Style { id, key, value } => {
            let Some(rec) = rec_of(doc, elements, id) else { return false };
            let Some((Value::Object(ObjType::Map), style)) = doc.get(&rec, "style").unwrap() else {
                return false;
            };
            doc.put(&style, *key, value.as_str()).unwrap();
        }
        Op::Type { id, at, ch } => {
            let Some(rec) = rec_of(doc, elements, id) else { return false };
            let Some((Value::Object(ObjType::Text), label)) = doc.get(&rec, "label").unwrap() else {
                return false;
            };
            let len = doc.length(&label);
            let mut buf = [0u8; 4];
            doc.splice_text(&label, (*at).min(len), 0, ch.encode_utf8(&mut buf)).unwrap();
        }
        Op::Reparent { id, parent } => {
            let Some(rec) = rec_of(doc, elements, id) else { return false };
            doc.put(&rec, "parent", parent.as_str()).unwrap();
            doc.put(&rec, "ord", format!("r{ord_tag}{n:08}")).unwrap();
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
            insert_record(doc, elements, &e, &format!("c{ord_tag}{n:08}"));
        }
        Op::Delete { id } => {
            if rec_of(doc, elements, id).is_none() {
                return false;
            }
            doc.delete(elements, id.as_str()).unwrap();
        }
    }
    doc.commit();
    true
}

fn apply_all(doc: &mut AutoCommit, elements: &ObjId, ops: &[Op], tag: &str) -> usize {
    let mut skipped = 0;
    for (n, op) in ops.iter().enumerate() {
        if !apply(doc, elements, op, tag, n) {
            skipped += 1;
        }
    }
    skipped
}

fn set<V: Into<ScalarValue>>(doc: &mut AutoCommit, elements: &ObjId, id: &str, key: &str, v: V) {
    let rec = rec_of(doc, elements, id).unwrap();
    doc.put(&rec, key, v).unwrap();
    doc.commit();
}

/// Sends everything `from` has that `to` lacks (as a `save_after` byte update).
fn sync_one_way(from: &mut AutoCommit, to: &mut AutoCommit) {
    let heads: Vec<ChangeHash> = to.get_heads();
    let u = from.save_after(&heads);
    to.load_incremental(&u).unwrap();
}

fn main() {
    let diagram = scenario::diagram();
    out("library", "automerge 0.12.0");
    out("elements", diagram.len());

    // 1. build
    let (build_ms, mut doc) = scenario::time_ms(RUNS, || build(&diagram));
    out("build_ms", format!("{build_ms:.3} (put/put_object/splice_text per field, one commit)"));
    let (build_batch_ms, mut doc_batch) = scenario::time_ms(RUNS, || build_batch(&diagram));
    out("build_batch_ms", format!("{build_batch_ms:.3} (one batch_create_object of a hydrate::Value tree, one commit; excludes nothing: tree construction is inside the timer)"));

    // 2. snapshot
    let snapshot = doc.save();
    out("snapshot_bytes", format!("{} (AutoCommit::save, compressed columnar document)", snapshot.len()));
    out("snapshot_nocompress_bytes", format!("{} (save_nocompress)", doc.save_nocompress().len()));
    out("snapshot_batch_built_bytes", doc_batch.save().len());
    let (save_ms, _) = scenario::time_ms(RUNS, || doc.save());
    out("snapshot_encode_ms", format!("{save_ms:.3}"));

    // 3. load + read back
    let (load_ms, read) = scenario::time_ms(RUNS, || {
        let (d, els) = load(1, &snapshot);
        read_all(&d, &els)
    });
    out("load_ms", format!("{load_ms:.3} (AutoCommit::load + read all elements with get/keys/text per field)"));
    let (load_hydrate_ms, read_h) = scenario::time_ms(RUNS, || {
        let (d, els) = load(1, &snapshot);
        read_all_hydrate(&d, &els)
    });
    out("load_hydrate_ms", format!("{load_hydrate_ms:.3} (AutoCommit::load + one hydrate() of the elements map + convert)"));
    assert_eq!(read_h.len(), read.len());
    for (h, g) in read_h.iter().zip(read.iter()) {
        let (mut x, mut y) = (h.1.clone(), g.1.clone());
        x.style = style_sorted(&x.style);
        y.style = style_sorted(&y.style);
        assert_eq!((&h.0, x), (&g.0, y));
    }
    let (load_only_ms, _) = scenario::time_ms(RUNS, || load(1, &snapshot));
    out("load_only_ms", format!("{load_only_ms:.3} (AutoCommit::load, no read)"));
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
    {
        let els = elements_of(&doc_batch);
        assert_eq!(dump(&doc_batch, &els), dump(&doc, &elements_of(&doc)));
    }
    out("readback_equal", "true (5002 elements, sorted by ord, styles compared as sorted key/value sets; batch-built doc dumps identically)");
    out("style_order_preserved", order_preserved);

    // 4. apply 10k ops, each its own commit
    let ops_a = scenario::ops(11, "a", 10_000);
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..RUNS {
        let (mut d, els) = load(1, &snapshot);
        let before = d.get_heads();
        let t = Instant::now();
        let skipped = apply_all(&mut d, &els, &ops_a, "a");
        times.push(t.elapsed().as_secs_f64() * 1e3);
        last = Some((d, before, skipped));
    }
    let (mut d, before, skipped) = last.unwrap();
    out("apply_10k_ms", format!("{:.3} (10000 commits, {skipped} ops skipped)", scenario::median(times)));
    out("update_10k_bytes", format!("{} (save_after(heads before): 10000 concatenated change chunks)", d.save_after(&before).len()));
    out("changes_after_10k", d.get_changes(&[]).len());
    out("snapshot_after_10k_bytes", d.save().len());
    drop(d);

    // 5. merge
    let ops_ma = scenario::ops(21, "a", 5_000);
    let ops_mb = scenario::ops(22, "b", 5_000);
    let (mut t_ab, mut t_ba, mut t_sum) = (Vec::new(), Vec::new(), Vec::new());
    let mut last = None;
    for _ in 0..RUNS {
        let (mut a, ea) = load(1, &snapshot);
        let (mut b, eb) = load(2, &snapshot);
        let (ha, hb) = (a.get_heads(), b.get_heads());
        apply_all(&mut a, &ea, &ops_ma, "a");
        apply_all(&mut b, &eb, &ops_mb, "b");
        let ua = a.save_after(&ha);
        let ub = b.save_after(&hb);
        let t = Instant::now();
        a.load_incremental(&ub).unwrap();
        let ab = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        b.load_incremental(&ua).unwrap();
        let ba = t.elapsed().as_secs_f64() * 1e3;
        t_ab.push(ab);
        t_ba.push(ba);
        t_sum.push(ab + ba);
        last = Some((a, ea, b, eb, ua.len(), ub.len()));
    }
    let (mut a, ea, mut b, eb, ua_len, ub_len) = last.unwrap();
    out(
        "merge_ms",
        format!(
            "{:.3} (A imports B: {:.3}, B imports A: {:.3}; load_incremental of 5000 changes each)",
            scenario::median(t_sum),
            scenario::median(t_ab),
            scenario::median(t_ba)
        ),
    );
    assert_eq!(dump(&a, &ea), dump(&b, &eb));
    assert_eq!(a.get_heads(), b.get_heads());
    out("converged", "true");
    out("merged_elements", a.length(&ea));
    out("merge_update_bytes", format!("A: {ua_len}, B: {ub_len} (save_after)"));
    out("snapshot_after_merge_bytes", a.save().len());
    {
        // conflicts are retained, not discarded: count keys with more than one value
        let mut conflicted = 0;
        for id in a.keys(&ea).collect::<Vec<_>>() {
            let rec = rec_of(&a, &ea, &id).unwrap();
            for k in ["x", "y", "parent", "ord"] {
                if a.get_all(&rec, k).unwrap().len() > 1 {
                    conflicted += 1;
                }
            }
        }
        out("merge_conflicted_registers", format!("{conflicted} (x/y/parent/ord keys where get_all returns >1 value; get returns one deterministic winner)"));
    }

    // 6a. parent cycle
    {
        let (mut a, ea) = load(1, &snapshot);
        let (mut b, eb) = load(2, &snapshot);
        set(&mut a, &ea, "s300", "parent", "s301");
        set(&mut b, &eb, "s301", "parent", "s300");
        sync_one_way(&mut a, &mut b);
        sync_one_way(&mut b, &mut a);
        let p = |id: &str| get_opt_str(&a, &rec_of(&a, &ea, id).unwrap(), "parent");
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
                "cycle={cycle}; after merge s300.parent={:?}, s301.parent={:?}; both writes survive (independent registers), nothing in the library detects it",
                p("s300"),
                p("s301")
            ),
        );
    }

    // 6b. native move
    out(
        "probe_move_dup",
        "no native move in automerge 0.12.0: Transactable has put/put_object/insert/insert_object/delete/splice/splice_text/mark/unmark/split_block/join_block/replace_block/update_* only; no move op for list items or map entries (an object cannot be re-homed: a nested record under a new key is a new object). A move is delete+insert and duplicates under concurrent moves. Not run.",
    );

    // 6c/6d. undo
    out(
        "probe_undo_scope",
        "no undo manager in the automerge 0.12.0 Rust crate (grep for undo/redo finds only transaction rollback of uncommitted ops). Not run. Building one needs: per local commit, capture the prior value of every key written (get/get_at at the heads before) and emit inverse puts/deletes as a new change; inverse splices for text positioned with cursors (get_cursor) so remote edits shift them; and for a deleted record, re-creating the whole subtree from hydrate(obj, Some(heads_before)) under NEW object ids (concurrent remote edits addressed to the old object id are then lost). Selective skipping of keys overwritten remotely must be hand-written (compare op ids via get_all).",
    );
    out(
        "probe_undo_grouping",
        "not applicable: no undo manager. Changes can be grouped at commit level only (several ops before one commit() are one change); there is no notion of an undo step.",
    );

    // 6e. rich text
    {
        let mut a = AutoCommit::new().with_actor(actor(1));
        let ta = a.put_object(ROOT, "t", ObjType::Text).unwrap();
        a.splice_text(&ta, 0, 0, "hello world").unwrap();
        a.commit();
        let mut b = a.fork().with_actor(actor(2));
        a.mark(&ta, Mark::new("bold".to_owned(), true, 0, 5), ExpandMark::After).unwrap();
        a.commit();
        b.splice_text(&ta, 3, 0, "XX").unwrap();
        b.commit();
        sync_one_way(&mut a, &mut b);
        sync_one_way(&mut b, &mut a);
        let runs = |d: &AutoCommit| {
            d.spans(&ta)
                .unwrap()
                .map(|s| match s {
                    Span::Text { text, marks } => {
                        let m = match marks {
                            Some(m) => m.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(","),
                            None => "-".to_owned(),
                        };
                        format!("[{text:?} {m}]")
                    }
                    Span::Block(_) => "[block]".to_owned(),
                })
                .collect::<String>()
        };
        let marks = a
            .marks(&ta)
            .unwrap()
            .iter()
            .map(|m| format!("{}={} {}..{}", m.name(), m.value(), m.start, m.end))
            .collect::<Vec<_>>()
            .join(", ");
        let (ra, rb) = (runs(&a), runs(&b));
        out(
            "probe_richtext",
            format!(
                "text={:?}; runs on A={ra}; runs on B={rb}; replicas equal={}; marks()=[{marks}]; read with ReadDoc::spans(obj) (text runs + MarkSet) or ReadDoc::marks(obj) (Vec<Mark> with start/end); written with Transactable::mark(obj, Mark::new(name, value, start, end), ExpandMark::After)",
                a.text(&ta).unwrap(),
                ra == rb
            ),
        );
    }
}
