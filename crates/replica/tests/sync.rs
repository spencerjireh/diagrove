//! The server side of sync (08 "Sync protocol contract"): the update check V1 to V7
//! against honest replicas (which must always pass, undo and redo and imported
//! files included) and against hand-made updates that break each rule; writing a
//! plain document as one change.

mod common;

use common::{base, fork, resolve, same, seed, Seed, PAGE};
use diagrove_replica::{read_update, Limits, LiveDoc, Refusal, Replica};
use loro::{
    ExportMode, LoroDoc, LoroList, LoroText, LoroValue, TreeID, TreeParentId, ValueOrContainer,
};
use proptest::prelude::*;

/// Container names of page `p` (`k` plus the hex of the key).
const TREE: &str = "tree:k70";
const PAGE_MAP: &str = "page:k70";

/// Writes `doc` into `live` as the server does for a save.
fn write(live: &mut LiveDoc, doc: &diagrove_model::Document, peer: u64) -> Option<Vec<u8>> {
    let u = live.diff_to(doc, peer).unwrap();
    if let Some(u) = &u {
        live.accept(u).unwrap();
    }
    u
}

fn live_from(r: &Replica) -> LiveDoc {
    LiveDoc::load(&r.snapshot()).unwrap()
}

/// A raw Loro copy of the server's state writing as `peer`, for hand-made updates.
fn raw_client(live: &LiveDoc, peer: u64) -> LoroDoc {
    let doc = LoroDoc::new();
    doc.import(&live.snapshot()).unwrap();
    doc.set_peer_id(peer).unwrap();
    doc
}

fn node(doc: &LoroDoc, id: &str) -> TreeID {
    let tree = doc.get_tree(TREE);
    tree.get_nodes(false)
        .into_iter()
        .map(|n| n.id)
        .find(|n| {
            matches!(tree.get_meta(*n).unwrap().get("id"),
                Some(ValueOrContainer::Value(LoroValue::String(s))) if s.as_str() == id)
        })
        .unwrap_or_else(|| panic!("no node {id}"))
}

/// Commits `doc`'s pending edits and returns them as one update.
fn update_of(doc: &LoroDoc, since: &loro::VersionVector) -> Vec<u8> {
    doc.commit();
    doc.export(ExportMode::updates(since)).unwrap()
}

/// Makes a hand-made edit on a fresh client of `live` and checks it.
fn judge(live: &mut LiveDoc, edit: impl FnOnce(&LoroDoc)) -> Result<bool, Refusal> {
    judge_with(live, &Limits::default(), edit)
}

fn judge_with(
    live: &mut LiveDoc,
    limits: &Limits,
    edit: impl FnOnce(&LoroDoc),
) -> Result<bool, Refusal> {
    let doc = raw_client(live, 77);
    let vv = doc.oplog_vv();
    edit(&doc);
    let bytes = update_of(&doc, &vv);
    live.check(&bytes, 77, limits, 0).map(|c| c.added)
}

fn rule(r: Result<bool, Refusal>) -> &'static str {
    match r {
        Err(Refusal::Invalid { rule, .. }) => rule,
        Err(Refusal::TooLarge(_)) => "V7",
        other => panic!("expected a rule refusal, got {other:?}"),
    }
}

#[test]
fn read_update_names_peers_and_refuses_snapshots() {
    let mut r = base();
    r.take_updates();
    let mut client = fork(&r, 42);
    client
        .apply(diagrove_replica::Op::Move {
            page: PAGE.into(),
            id: "a".into(),
            to: diagrove_geom::Point::new(5.0, 5.0),
        })
        .unwrap();
    let updates = client.take_updates();
    let info = read_update(&updates[0]).unwrap();
    assert_eq!(info.peers, vec![42]);
    assert!(matches!(
        read_update(&r.snapshot()),
        Err(Refusal::NotAnUpdate(_))
    ));
    assert!(matches!(
        read_update(&r.shallow_snapshot()),
        Err(Refusal::NotAnUpdate(_))
    ));
    assert!(matches!(
        read_update(b"not loro"),
        Err(Refusal::NotAnUpdate(_))
    ));
}

#[test]
fn steps_three_to_five() {
    let mut live = live_from(&base());
    // Another peer's change.
    let doc = raw_client(&live, 5);
    let vv = doc.oplog_vv();
    doc.get_map(PAGE_MAP).insert("name", "x").unwrap();
    let bytes = update_of(&doc, &vv);
    assert_eq!(
        live.check(&bytes, 6, &Limits::default(), 0),
        Err(Refusal::Peer(5))
    );
    // A snapshot.
    assert!(matches!(
        live.check(&live.snapshot(), 6, &Limits::default(), 0),
        Err(Refusal::NotAnUpdate(_))
    ));
    // A gap: the second of two updates alone.
    let vv1 = doc.oplog_vv();
    doc.get_map(PAGE_MAP).insert("name", "y").unwrap();
    let second = update_of(&doc, &vv1);
    assert_eq!(
        live.check(&second, 5, &Limits::default(), 0),
        Err(Refusal::Gap)
    );
    // Then in order: accepted; again: nothing added.
    let c = live.check(&bytes, 5, &Limits::default(), 0).unwrap();
    assert!(c.added);
    live.accept(&bytes).unwrap();
    assert!(live.check(&second, 5, &Limits::default(), 0).unwrap().added);
    live.accept(&second).unwrap();
    assert!(!live.check(&second, 5, &Limits::default(), 0).unwrap().added);
    assert_eq!(live.document().pages[0].name, "y");
}

#[test]
fn v1_containers() {
    let mut live = live_from(&base());
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("other")
            .insert("x", 1)
            .unwrap())),
        "V1"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("page:k71")
            .insert("name", "q")
            .unwrap())),
        "V1"
    );
    assert_eq!(
        rule(judge(&mut live, |d| {
            d.get_tree("tree:k71").create(TreeParentId::Root).unwrap();
        })),
        "V1"
    );
    // A list where the layout has a map.
    assert_eq!(
        rule(judge(&mut live, |d| {
            d.get_list("meta").insert(0, 1).unwrap();
        })),
        "V1"
    );
    // A container nested where the layout has none.
    assert_eq!(
        rule(judge(&mut live, |d| {
            let m = d.get_tree(TREE).get_meta(node(d, "a")).unwrap();
            let style = match m.get("style") {
                Some(ValueOrContainer::Container(c)) => c.into_map().unwrap(),
                _ => unreachable!(),
            };
            style
                .insert_container("fillColor", LoroList::new())
                .unwrap();
        })),
        "V2"
    );
    // Marks on a label.
    assert_eq!(
        rule(judge(&mut live, |d| {
            let m = d.get_tree(TREE).get_meta(node(d, "a")).unwrap();
            let label = match m.get("label") {
                Some(ValueOrContainer::Container(c)) => c.into_text().unwrap(),
                _ => unreachable!(),
            };
            label.mark(0..1, "bold", true).unwrap();
        })),
        "V1"
    );
    // A page key the update adds to `pages` makes its containers writable.
    assert_eq!(
        judge(&mut live, |d| {
            d.get_map("pages").insert("71", false).unwrap();
            d.get_map("page:k71").insert("name", "q").unwrap();
        }),
        Ok(true)
    );
}

#[test]
fn v2_keys_and_types() {
    let mut live = live_from(&base());
    let on_a = |k: &'static str, v: LoroValue| {
        move |d: &LoroDoc| {
            d.get_tree(TREE)
                .get_meta(node(d, "a"))
                .unwrap()
                .insert(k, v)
                .unwrap();
        }
    };
    for (k, v) in [
        ("colour", LoroValue::from("red")),
        (
            "pos",
            LoroValue::from(vec![LoroValue::from(f64::NAN), LoroValue::from(1.0)]),
        ),
        ("pos", LoroValue::from(vec![LoroValue::from(1.0)])),
        (
            "size",
            LoroValue::from(vec![LoroValue::from(-1.0), LoroValue::from(1.0)]),
        ),
        ("pts", LoroValue::from(vec![LoroValue::from(1.0)])),
        ("alt", LoroValue::from(vec![LoroValue::from(1.0); 3])),
        ("vis", LoroValue::from("no")),
        ("src", LoroValue::from(3)),
        ("pt", LoroValue::from(vec![LoroValue::from("k")])),
    ] {
        assert_eq!(
            rule(judge(&mut live, on_a(k, v.clone()))),
            "V2",
            "{k} = {v:?}"
        );
    }
    let style = |k: &'static str, v: LoroValue| {
        move |d: &LoroDoc| {
            let m = d.get_tree(TREE).get_meta(node(d, "a")).unwrap();
            let style = match m.get("style") {
                Some(ValueOrContainer::Container(c)) => c.into_map().unwrap(),
                _ => unreachable!(),
            };
            style.insert(k, v).unwrap();
        }
    };
    assert_eq!(
        rule(judge(&mut live, style("fill;Color", LoroValue::from("x")))),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, style("a=b", LoroValue::from("x")))),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, style("fillColor", LoroValue::from("x;y")))),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, style("fillColor", LoroValue::from(2)))),
        "V2"
    );
    assert_eq!(
        judge(&mut live, style("fillColor", LoroValue::from("#fff"))),
        Ok(true)
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map(PAGE_MAP)
            .insert("grid", 1)
            .unwrap())),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map(PAGE_MAP)
            .insert("pw", f64::INFINITY)
            .unwrap())),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("pages")
            .insert("zz", true)
            .unwrap())),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("pages")
            .insert("71", 1)
            .unwrap())),
        "V2"
    );
}

#[test]
fn v3_v4_write_once() {
    let mut live = live_from(&base());
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("meta")
            .insert("schema", 2)
            .unwrap())),
        "V3"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map("meta")
            .insert(
                "pt",
                LoroValue::from(vec![LoroValue::from("host"), LoroValue::from("x")])
            )
            .unwrap())),
        "V4"
    );
    let meta = |f: fn(&loro::LoroMap)| {
        move |d: &LoroDoc| f(&d.get_tree(TREE).get_meta(node(d, "a")).unwrap())
    };
    assert_eq!(
        rule(judge(&mut live, meta(|m| m.insert("id", "z").unwrap()))),
        "V4"
    );
    assert_eq!(
        rule(judge(&mut live, meta(|m| m.delete("id").unwrap()))),
        "V4"
    );
    assert_eq!(
        rule(judge(&mut live, meta(|m| m.insert("k", 2).unwrap()))),
        "V4"
    );
    assert_eq!(
        rule(judge(
            &mut live,
            meta(|m| {
                m.insert_container("label", LoroText::new()).unwrap();
            })
        )),
        "V4"
    );
    assert_eq!(
        rule(judge(
            &mut live,
            meta(|m| m
                .insert(
                    "pt",
                    LoroValue::from(vec![LoroValue::from("as"), LoroValue::from("x")])
                )
                .unwrap())
        )),
        "V4"
    );
    // The entries honest operations rewrite may change.
    assert_eq!(
        judge(
            &mut live,
            meta(|m| m
                .insert(
                    "pt",
                    LoroValue::from(vec![
                        LoroValue::from("#wrapper"),
                        LoroValue::from("UserObject")
                    ])
                )
                .unwrap())
        ),
        Ok(true)
    );
    // The same value again is allowed.
    assert_eq!(
        judge(
            &mut live,
            meta(|m| {
                m.insert("id", "a").unwrap();
                m.insert("k", 1).unwrap();
                m.insert("ord", "a0").unwrap();
            })
        ),
        Ok(true)
    );
    assert_eq!(
        rule(judge(&mut live, meta(|m| m.insert("x", 1).unwrap()))),
        "V2"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map(PAGE_MAP)
            .insert("root", "1")
            .unwrap())),
        "V4"
    );
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_map(PAGE_MAP)
            .delete("root")
            .unwrap())),
        "V4"
    );
    // Within one update: a node created and then given a second id.
    assert_eq!(
        rule(judge(&mut live, |d| {
            let t = d.get_tree(TREE);
            let n = t.create(node(d, "1")).unwrap();
            let m = t.get_meta(n).unwrap();
            m.insert("id", "new").unwrap();
            m.insert("k", 1).unwrap();
            d.commit();
            m.insert("id", "other").unwrap();
        })),
        "V4"
    );
}

#[test]
fn v5_tree_shape() {
    let mut live = live_from(&base());
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_tree(TREE)
            .delete(node(d, "0"))
            .unwrap())),
        "V5"
    );
    assert_eq!(
        rule(judge(&mut live, |d| {
            let t = d.get_tree(TREE);
            let n = t.create(TreeParentId::Root).unwrap();
            let m = t.get_meta(n).unwrap();
            m.insert("id", "top").unwrap();
            m.insert("praw", "x").unwrap();
            t.mov(node(d, "0"), n).unwrap();
        })),
        "V5"
    );
    // A shape directly under the root.
    assert_eq!(
        rule(judge(&mut live, |d| d
            .get_tree(TREE)
            .mov(node(d, "a"), node(d, "0"))
            .unwrap())),
        "V5"
    );
    // A layer under a shape.
    assert_eq!(
        rule(judge(&mut live, |d| {
            let t = d.get_tree(TREE);
            let n = t.create(node(d, "g")).unwrap();
            let m = t.get_meta(n).unwrap();
            m.insert("id", "layer2").unwrap();
            m.insert("k", 0).unwrap();
        })),
        "V5"
    );
    // A new node at the top without `praw`; with it, allowed.
    assert_eq!(
        rule(judge(&mut live, |d| {
            let t = d.get_tree(TREE);
            let n = t.create(TreeParentId::Root).unwrap();
            let m = t.get_meta(n).unwrap();
            m.insert("id", "loose").unwrap();
            m.insert("k", 1).unwrap();
        })),
        "V5"
    );
    assert_eq!(
        judge(&mut live, |d| {
            let t = d.get_tree(TREE);
            let n = t.create(TreeParentId::Root).unwrap();
            let m = t.get_meta(n).unwrap();
            m.insert("id", "loose").unwrap();
            m.insert("k", 1).unwrap();
            m.insert("praw", "gone").unwrap();
        }),
        Ok(true)
    );
    // Removing a page is writing false.
    assert_eq!(
        judge(&mut live, |d| d
            .get_map("pages")
            .insert("70", false)
            .unwrap()),
        Ok(true)
    );
}

#[test]
fn v6_v7_sizes() {
    let mut live = live_from(&base());
    let limits = Limits {
        label_bytes: 9,
        text_bytes: 8,
        elements: 12,
        state_bytes: 1 << 20,
    };
    let label = |text: &'static str| {
        move |d: &LoroDoc| {
            let m = d.get_tree(TREE).get_meta(node(d, "a")).unwrap();
            let label = match m.get("label") {
                Some(ValueOrContainer::Container(c)) => c.into_text().unwrap(),
                _ => unreachable!(),
            };
            label.insert(0, text).unwrap();
        }
    };
    assert_eq!(judge_with(&mut live, &limits, label("12345678")), Ok(true));
    assert_eq!(
        rule(judge_with(&mut live, &limits, label("123456789"))),
        "V6"
    );
    assert_eq!(
        rule(judge_with(&mut live, &limits, |d| d
            .get_map(PAGE_MAP)
            .insert("name", "123456789")
            .unwrap())),
        "V6"
    );
    assert_eq!(
        rule(judge_with(&mut live, &limits, |d| {
            d.get_tree(TREE)
                .get_meta(node(d, "a"))
                .unwrap()
                .insert("style0", "aaaa=bbbbbb")
                .unwrap();
        })),
        "V6"
    );
    // base() has 11 elements on its page: one more is fine, two are not.
    let add = |n: usize| {
        move |d: &LoroDoc| {
            let t = d.get_tree(TREE);
            for i in 0..n {
                let node = t.create(node(d, "1")).unwrap();
                let m = t.get_meta(node).unwrap();
                m.insert("id", format!("n{i}")).unwrap();
                m.insert("k", 1).unwrap();
            }
        }
    };
    assert_eq!(judge_with(&mut live, &limits, add(1)), Ok(true));
    assert_eq!(rule(judge_with(&mut live, &limits, add(2))), "V7");
    // The encoded state.
    let doc = raw_client(&live, 77);
    let vv = doc.oplog_vv();
    doc.get_map(PAGE_MAP).insert("name", "x").unwrap();
    let bytes = update_of(&doc, &vv);
    let small = Limits {
        state_bytes: 1000,
        ..Limits::default()
    };
    assert!(matches!(
        live.check(&bytes, 77, &small, 1000),
        Err(Refusal::TooLarge(_))
    ));
    assert!(live.check(&bytes, 77, &small, 0).is_ok());
}

/// Honest clients, served one at a time by the server in arrival order: every
/// update they make passes the check.
fn serve(start: &Replica, clients: usize, steps: &[(usize, u8, Seed)]) {
    let mut live = live_from(start);
    let mut replicas: Vec<Replica> = (0..clients).map(|i| fork(start, 100 + i as u64)).collect();
    let mut outbox: Vec<Vec<Vec<u8>>> = vec![Vec::new(); clients];
    let mut inbox: Vec<Vec<Vec<u8>>> = vec![Vec::new(); clients];
    let mut counters = vec![0usize; clients];
    let limits = Limits::default();
    for (who, action, seed) in steps {
        let who = who % clients;
        let r = &mut replicas[who];
        match action % 8 {
            0..=3 => {
                let op = resolve(seed, r, &format!("c{who}n"), &mut counters[who]);
                let _ = r.apply(op);
            }
            4 => {
                r.undo().unwrap();
            }
            5 => {
                r.redo().unwrap();
            }
            6 => {
                // The server takes this client's oldest update.
                if !outbox[who].is_empty() {
                    let u = outbox[who].remove(0);
                    let checked = live
                        .check(&u, 100 + who as u64, &limits, 0)
                        .unwrap_or_else(|e| panic!("honest update refused: {e}"));
                    if checked.added {
                        live.accept(&u).unwrap();
                        for (to, q) in inbox.iter_mut().enumerate() {
                            if to != who {
                                q.push(u.clone());
                            }
                        }
                    }
                }
            }
            _ => {
                if !inbox[who].is_empty() {
                    let u = inbox[who].remove(0);
                    r.import(&u).unwrap();
                }
            }
        }
        let fresh = replicas[who].take_updates();
        outbox[who].extend(fresh);
    }
    // Everything left reaches the server, then everyone.
    for (who, out) in outbox.iter_mut().enumerate() {
        for u in std::mem::take(out) {
            let checked = live
                .check(&u, 100 + who as u64, &limits, 0)
                .unwrap_or_else(|e| panic!("honest update refused: {e}"));
            if checked.added {
                live.accept(&u).unwrap();
            }
        }
    }
    let server = live.document();
    for r in &mut replicas {
        r.import(&live.snapshot()).unwrap();
        same(r.document(), &server, "client after catching up");
    }
}

/// Found by `honest_clients_pass` in CI: two edges, a new layer, then an element
/// reparented into that layer, all offline and flushed at the end.
#[test]
fn honest_reparent_into_a_new_layer_passes() {
    let s = |kind: u8, a: usize, b: usize, flag: bool| Seed {
        kind,
        a,
        b,
        n: 0,
        m: 0,
        flag,
        text: String::new(),
    };
    let steps = [
        (0, 16, s(3, 97, 216, false)),
        (0, 16, s(3, 0, 0, false)),
        (0, 72, s(28, 0, 0, true)),
        (0, 56, s(18, 51, 64, true)),
    ];
    serve(&base(), 3, &steps);
}

fn steps() -> impl Strategy<Value = Vec<(usize, u8, Seed)>> {
    prop::collection::vec((0usize..3, any::<u8>(), seed()), 1..60)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn honest_clients_pass(steps in steps()) {
        serve(&base(), 3, &steps);
    }
}

/// A small deterministic generator, for the corpus run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn seed(&mut self) -> Seed {
        let text: String = (0..self.next() % 5)
            .map(|_| b"ab<;= &"[(self.next() % 7) as usize] as char)
            .collect();
        Seed {
            kind: (self.next() % 32) as u8,
            a: (self.next() % 1000) as usize,
            b: (self.next() % 1000) as usize,
            n: (self.next() % 1000) as i32 - 500,
            m: (self.next() % 1000) as i32 - 500,
            flag: self.next() % 2 == 0,
            text,
        }
    }
}

fn corpus_files() -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut out = Vec::new();
    let mut stack: Vec<_> = ["unit", "feature", "real", "judge"]
        .iter()
        .map(|t| root.join(t))
        .collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "drawio") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn imports() -> Vec<(String, diagrove_model::Document)> {
    corpus_files()
        .into_iter()
        .filter_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            let doc = diagrove_compat_drawio::import(&bytes).ok()?.document;
            Some((p.display().to_string(), doc))
        })
        .collect()
}

/// Imported files, as the server builds them, edited by honest clients with undo
/// and redo: every update passes.
#[test]
fn honest_clients_on_imported_files_pass() {
    let files = imports();
    assert!(files.len() > 400, "corpus not found");
    for (n, (name, doc)) in files.iter().enumerate() {
        let start = Replica::from_document(doc, 1).unwrap();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ n as u64);
        let steps: Vec<(usize, u8, Seed)> = (0..40)
            .map(|_| {
                (
                    (rng.next() % 2) as usize,
                    (rng.next() % 256) as u8,
                    rng.seed(),
                )
            })
            .collect();
        eprintln!("{name}");
        serve(&start, 2, &steps);
    }
}

/// A file with a negative width: honest clients write negative sizes back (undo, a
/// resize that scales), and the server takes them (08 V2, eighth amendment).
#[test]
fn honest_clients_on_a_negative_size_pass() {
    let files = imports();
    let (_, doc) = files
        .iter()
        .find(|(name, _)| name.ends_with("geom-zero-and-degenerate.drawio"))
        .expect("corpus not found");
    let start = Replica::from_document(doc, 1).unwrap();
    for n in 0..200u64 {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ n);
        let steps: Vec<(usize, u8, Seed)> = (0..40)
            .map(|_| {
                (
                    (rng.next() % 2) as usize,
                    (rng.next() % 256) as u8,
                    rng.seed(),
                )
            })
            .collect();
        serve(&start, 2, &steps);
    }
}

/// `write_document_diff` makes a replica read as the target document, and clients
/// that import the change agree.
#[test]
fn writing_a_document_reads_back_as_it() {
    let files = imports();
    let (mut live, _) = LiveDoc::from_document(&diagrove_model::Document::default(), 1).unwrap();
    let mut client = live.replica(3);
    for (i, (name, doc)) in files.iter().enumerate() {
        let expected = Replica::from_document(doc, 9).unwrap().document().clone();
        let update = write(&mut live, doc, 1000 + i as u64);
        same(&live.document(), &expected, name);
        if let Some(u) = update {
            client.import(&u).unwrap();
        }
        same(client.document(), &expected, &format!("client: {name}"));
        // Writing it again changes nothing.
        let before = live.snapshot();
        if let Some(u) = write(&mut live, doc, 5000 + i as u64) {
            let d = LoroDoc::new();
            d.import(&before).unwrap();
            let vv = d.oplog_vv();
            d.import(&u).unwrap();
            let js = d
                .export_json_updates_without_peer_compression(&vv, &d.oplog_vv())
                .unwrap();
            let ops: Vec<String> = js
                .changes
                .iter()
                .flat_map(|c| {
                    c.ops
                        .iter()
                        .map(|o| format!("{:?} {:?}", o.container, o.content))
                })
                .take(10)
                .collect();
            panic!("{name}: second write changed {ops:#?}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// From any edited state back to any other: the write gets there.
    #[test]
    fn writing_an_edited_document(a in prop::collection::vec(seed(), 0..30), b in prop::collection::vec(seed(), 0..30)) {
        let start = base();
        let edit = |seeds: &[Seed], peer: u64| {
            let mut r = fork(&start, peer);
            let mut c = 0;
            for s in seeds {
                let op = resolve(s, &r, &format!("p{peer}n"), &mut c);
                let _ = r.apply(op);
            }
            r
        };
        let from = edit(&a, 20);
        let to = edit(&b, 21);
        let mut live = live_from(&from);
        write(&mut live, to.document(), 30);
        let expected = Replica::from_document(to.document(), 31).unwrap();
        prop_assert_eq!(live.document(), expected.document().clone());
    }
}

#[test]
fn a_changed_passthrough_recreates_the_element() {
    let r = base();
    let mut live = live_from(&r);
    let mut doc = r.document().clone();
    let page = &mut doc.pages[0];
    let mut elements = page.elements().to_vec();
    let a = elements.iter_mut().find(|e| e.id == "a").unwrap();
    a.passthrough.push(("tooltip".into(), "hi".into()));
    page.replace_elements(elements);
    let before = live.replica(1);
    let a_node_before = before.document().pages[0].get("a").cloned();
    write(&mut live, &doc, 40);
    same(&live.document(), &doc, "after write");
    assert_ne!(
        a_node_before.unwrap().passthrough,
        live.document().pages[0].get("a").unwrap().passthrough
    );
}
