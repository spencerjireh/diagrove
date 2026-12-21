//! Property tests of the editable model (task M2-3; the convergence test is the
//! seed of the M3 convergence eval in docs/specs/12-evals.md).

mod common;

use common::{base, broken, diff, fork, resolve, same, seed, Seed};
use diagrove_model::Document;
use diagrove_replica::Replica;
use proptest::prelude::*;

macro_rules! prop_same {
    ($a:expr, $b:expr, $($fmt:tt)+) => {
        if let Some(d) = diff($a, $b) {
            prop_assert!(false, "{}\n{}", format!($($fmt)+), d);
        }
    };
}

/// `PROPTEST_CASES` overrides the per-test case count, for long local runs.
fn config(cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(cases);
    ProptestConfig {
        cases,
        max_shrink_iters: 400,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config(192))]

    /// Any sequence of operations, valid or not, leaves a valid document; a refused
    /// operation changes nothing; the incrementally maintained document equals one
    /// rebuilt from storage.
    #[test]
    fn random_operations_keep_the_document_valid(seeds in prop::collection::vec(seed(), 1..60)) {
        let mut r = base();
        let mut counter = 0;
        for s in &seeds {
            let before = r.document().clone();
            let op = resolve(s, &r, "n", &mut counter);
            match r.apply(op.clone()) {
                Ok(_) => {}
                Err(e) => prop_same!(r.document(), &before, "refused {:?} ({}) changed the document", op, e),
            }
            let problems = broken(&r, false);
            prop_assert!(problems.is_empty(), "after {:?}: {:?}", op, problems);
            prop_same!(r.document(), &r.rebuilt_document(), "after {:?}", op);
        }
    }

    /// Undo of any transaction restores the state before it exactly, redo restores
    /// the state after it, all the way down the stack and back up.
    #[test]
    fn undo_and_redo_restore_exact_states(seeds in prop::collection::vec(seed(), 1..40)) {
        let mut r = base();
        let mut counter = 0;
        // states[i] is the document with i undo steps applied on top of the base.
        let mut states: Vec<Document> = vec![r.document().clone()];
        let floor = r.undo_depth();
        for s in &seeds {
            let op = resolve(s, &r, "n", &mut counter);
            let depth = r.undo_depth();
            let _ = r.apply(op.clone());
            if r.undo_depth() > depth {
                states.push(r.document().clone());
            } else {
                prop_same!(r.document(), states.last().unwrap(), "{:?} changed the document without an undo step", op);
            }
        }
        for i in (1..states.len()).rev() {
            prop_same!(r.document(), &states[i], "");
            r.undo().unwrap();
            prop_same!(r.document(), &states[i - 1], "undo of step {}", i);
            prop_same!(r.document(), &r.rebuilt_document(), "");
            prop_assert!(broken(&r, false).is_empty());
        }
        prop_assert_eq!(r.undo_depth(), floor);
        for (i, state) in states.iter().enumerate().skip(1) {
            r.redo().unwrap();
            prop_same!(r.document(), state, "redo of step {}", i);
        }
        prop_assert!(!r.can_redo());
    }

    /// A group of operations is one undo step.
    #[test]
    fn a_group_is_one_undo_step(seeds in prop::collection::vec(seed(), 2..12)) {
        let mut r = base();
        let mut counter = 0;
        let before = r.document().clone();
        let depth = r.undo_depth();
        r.begin_group();
        for s in &seeds {
            let op = resolve(s, &r, "n", &mut counter);
            let _ = r.apply(op);
        }
        r.end_group();
        let after = r.document().clone();
        prop_assert!(r.undo_depth() <= depth + 1);
        if r.undo_depth() > depth {
            r.undo().unwrap();
            prop_same!(r.document(), &before, "");
            r.redo().unwrap();
            prop_same!(r.document(), &after, "");
        } else {
            prop_same!(&after, &before, "");
        }
    }
}

#[derive(Clone, Debug)]
enum Step {
    /// Replica `who` applies an operation.
    Local(usize, Seed),
    Undo(usize),
    Redo(usize),
    /// Replica `to` receives one pending message, chosen by `pick`; with `keep` the
    /// message stays in the network and will be delivered again.
    Deliver {
        to: usize,
        pick: usize,
        keep: bool,
    },
}

fn step(replicas: usize) -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (0..replicas, seed()).prop_map(|(w, s)| Step::Local(w, s)),
        1 => (0..replicas).prop_map(Step::Undo),
        1 => (0..replicas).prop_map(Step::Redo),
        5 => (0..replicas, any::<usize>(), prop::bool::weighted(0.2))
            .prop_map(|(to, pick, keep)| Step::Deliver { to, pick, keep }),
    ]
}

/// Runs a schedule over `n` replicas joined by a network that delays, reorders and
/// duplicates messages, then delivers everything and returns the replicas.
fn simulate(n: usize, steps: &[Step], flush_order: &[usize]) -> Vec<Replica> {
    let first = base();
    let mut replicas: Vec<Replica> = (0..n).map(|i| fork(&first, 10 + i as u64)).collect();
    // inbox[i]: messages on their way to replica i.
    let mut inbox: Vec<Vec<Vec<u8>>> = vec![Vec::new(); n];
    let mut counters = vec![0usize; n];
    let broadcast = |from: usize, replicas: &mut Vec<Replica>, inbox: &mut Vec<Vec<Vec<u8>>>| {
        for update in replicas[from].take_updates() {
            for (to, queue) in inbox.iter_mut().enumerate() {
                if to != from {
                    queue.push(update.clone());
                }
            }
        }
    };
    for s in steps {
        match s {
            Step::Local(who, seed) => {
                let tag = format!("r{who}n");
                let op = resolve(seed, &replicas[*who], &tag, &mut counters[*who]);
                let _ = replicas[*who].apply(op);
                broadcast(*who, &mut replicas, &mut inbox);
            }
            Step::Undo(who) => {
                replicas[*who].undo().unwrap();
                broadcast(*who, &mut replicas, &mut inbox);
            }
            Step::Redo(who) => {
                replicas[*who].redo().unwrap();
                broadcast(*who, &mut replicas, &mut inbox);
            }
            Step::Deliver { to, pick, keep } => {
                if inbox[*to].is_empty() {
                    continue;
                }
                let at = pick % inbox[*to].len();
                let message = if *keep {
                    inbox[*to][at].clone()
                } else {
                    inbox[*to].swap_remove(at)
                };
                replicas[*to].import(&message).unwrap();
            }
        }
        for r in &replicas {
            same(r.document(), &r.rebuilt_document(), &format!("after {s:?}"));
            let problems = broken(r, true);
            assert!(problems.is_empty(), "after {s:?}: {problems:?}");
        }
    }
    // Quiescence: deliver what is left, in an arbitrary order, some of it twice.
    for (to, queue) in inbox.iter_mut().enumerate() {
        let mut k = 0;
        while !queue.is_empty() {
            let at = flush_order.get(k).copied().unwrap_or(0) % queue.len();
            k += 1;
            let message = queue.swap_remove(at);
            replicas[to].import(&message).unwrap();
            if k % 5 == 0 {
                replicas[to].import(&message).unwrap();
            }
        }
    }
    replicas
}

proptest! {
    #![proptest_config(config(128))]

    /// Replicas that have received the same operations hold equal documents,
    /// whatever the interleaving, delay, reordering and duplication on the way.
    #[test]
    fn replicas_converge(
        n in 2usize..4,
        steps in prop::collection::vec(step(3), 1..80),
        flush in prop::collection::vec(any::<usize>(), 0..64),
    ) {
        let steps: Vec<Step> = steps
            .into_iter()
            .map(|s| match s {
                Step::Local(w, seed) => Step::Local(w % n, seed),
                Step::Undo(w) => Step::Undo(w % n),
                Step::Redo(w) => Step::Redo(w % n),
                Step::Deliver { to, pick, keep } => Step::Deliver { to: to % n, pick, keep },
            })
            .collect();
        let replicas = simulate(n, &steps, &flush);
        for r in &replicas[1..] {
            prop_assert!(replicas[0].same_state(r), "replicas did not receive the same operations");
            prop_same!(replicas[0].document(), r.document(), "");
        }
        for r in &replicas {
            prop_same!(r.document(), &r.rebuilt_document(), "");
            prop_assert!(broken(r, true).is_empty());
            // A snapshot of the merged state loads to the same document.
            let loaded = Replica::load(&r.snapshot(), 99).unwrap();
            prop_same!(loaded.document(), r.document(), "");
        }
    }

    /// The same operations delivered in two different orders give equal documents.
    #[test]
    fn delivery_order_does_not_matter(
        steps in prop::collection::vec(step(2), 1..60),
        flush_a in prop::collection::vec(any::<usize>(), 0..64),
        flush_b in prop::collection::vec(any::<usize>(), 0..64),
    ) {
        // No deliveries during the run: both replicas edit offline, then exchange
        // everything in an order that differs between the two simulations.
        let offline: Vec<Step> = steps
            .into_iter()
            .filter(|s| !matches!(s, Step::Deliver { .. }))
            .collect();
        let a = simulate(2, &offline, &flush_a);
        let b = simulate(2, &offline, &flush_b);
        prop_same!(a[0].document(), b[0].document(), "");
        prop_same!(a[0].document(), a[1].document(), "");
        prop_same!(b[0].document(), b[1].document(), "");
    }

    /// Undo never reverts another replica's work: after a remote operation arrives,
    /// undoing my own step leaves every element I did not touch as the remote left
    /// it.
    #[test]
    fn undo_leaves_remote_operations_alone(
        mine in prop::collection::vec(seed(), 1..12),
        theirs in prop::collection::vec(seed(), 1..6),
    ) {
        let first = base();
        let mut a = fork(&first, 10);
        let mut b = fork(&first, 11);
        let (mut ca, mut cb) = (0, 0);
        // My step: the first generated operation the document accepts. A case in
        // which none is accepted has nothing to undo and is discarded.
        let depth = a.undo_depth();
        for s in &mine {
            let op = resolve(s, &a, "a", &mut ca);
            if a.apply(op).is_ok() && a.undo_depth() > depth {
                break;
            }
        }
        prop_assume!(a.undo_depth() > depth);
        let touched: std::collections::HashSet<String> = a
            .document()
            .pages
            .iter()
            .flat_map(|p| p.elements())
            .filter(|e| first.document().pages.iter().all(|p| p.get(&e.id) != Some(e)))
            .map(|e| e.id.clone())
            .collect();
        for s in &theirs {
            let op = resolve(s, &b, "b", &mut cb);
            let _ = b.apply(op);
        }
        for u in b.take_updates() {
            a.import(&u).unwrap();
        }
        a.undo().unwrap();
        for u in a.take_updates() {
            b.import(&u).unwrap();
        }
        prop_same!(a.document(), b.document(), "");
        prop_assert!(broken(&a, true).is_empty());
        // What only the remote changed is still as the remote alone would have it.
        let mut solo = fork(&first, 11);
        let mut cs = 0;
        for s in &theirs {
            let op = resolve(s, &solo, "b", &mut cs);
            let _ = solo.apply(op);
        }
        if a.document().pages.len() == 1 && solo.document().pages.len() == 1 {
            let (merged, alone) = (&a.document().pages[0], &solo.document().pages[0]);
            for e in alone.elements() {
                let created_by_b = first.document().pages[0].get(&e.id).is_none();
                if created_by_b && !touched.contains(&e.id) {
                    let m = merged.get(&e.id);
                    prop_assert!(m.is_some(), "remote element {} vanished on my undo", e.id);
                    let m = m.unwrap();
                    prop_assert_eq!((&m.label, &m.style, &m.geometry), (&e.label, &e.style, &e.geometry));
                }
            }
        }
    }
}

/// Not a property: reports how many generated operations of each kind are accepted,
/// so a generator that only produces refusals would show. Every kind must be
/// accepted at least once.
#[test]
fn the_generator_exercises_every_operation() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;
    let mut runner = TestRunner::deterministic();
    let mut accepted: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    for _ in 0..150 {
        let mut r = base();
        let mut counter = 0;
        for _ in 0..40 {
            let s = seed().new_tree(&mut runner).unwrap().current();
            let op = resolve(&s, &r, "n", &mut counter);
            let name = format!("{op:?}");
            let name = name.split([' ', '{']).next().unwrap_or_default().to_owned();
            let ok = r.apply(op).is_ok();
            let entry = accepted.entry(name).or_default();
            entry.0 += usize::from(ok);
            entry.1 += 1;
        }
    }
    for (name, (ok, total)) in &accepted {
        println!("{name:<16} accepted {ok:>4} of {total:>4}");
        assert!(*ok > 0, "{name} was never accepted");
    }
    assert_eq!(
        accepted.len(),
        25,
        "an operation kind is missing from the generator"
    );
}

/// M3-22: an edge from a shape to a shape inside it, the edge moved out to the layer,
/// then the first shape moved under the edge. `updateEdgeParent` moves an edge to the
/// nearest common ancestor of its ends, which is now the edge's own child, so draw.io's
/// rule would put the edge below itself. The random test met this once in CI and
/// overflowed the stack walking the cycle (`update_edge_parents`).
fn edge_below_itself_case() {
    use common::PAGE;
    use diagrove_geom::Rect;
    use diagrove_replica::{ElementInit, Op, Place};
    let create = |id: &str, parent: &str, init: ElementInit| Op::CreateElement {
        page: PAGE.into(),
        id: Some(id.into()),
        parent: parent.into(),
        place: Place::Top,
        init: Box::new(init),
    };
    for keep_position in [false, true] {
        let mut r = base();
        let outer = ElementInit::shape("html=1;", "c", Rect::new(10.0, 10.0, 80.0, 80.0));
        let inner = ElementInit::shape("html=1;", "d", Rect::new(5.0, 5.0, 10.0, 10.0));
        r.apply(create("loop-c", "1", outer)).unwrap();
        r.apply(create("loop-d", "loop-c", inner)).unwrap();
        let edge = ElementInit::edge("html=1;", Some("loop-c"), Some("loop-d"));
        r.apply(create("loop-e", "1", edge)).unwrap();
        // Created under the common ancestor of its ends; moved back out to the layer.
        r.apply(Op::Reparent {
            page: PAGE.into(),
            id: "loop-e".into(),
            parent: "1".into(),
            place: Place::Top,
            keep_position,
        })
        .unwrap();
        let before = r.document().clone();
        let res = r.apply(Op::Reparent {
            page: PAGE.into(),
            id: "loop-c".into(),
            parent: "loop-e".into(),
            place: Place::Top,
            keep_position,
        });
        // A legitimate move: the shape goes under the edge, the edge stays on the layer.
        assert!(res.is_ok(), "{res:?}");
        assert!(broken(&r, false).is_empty(), "{:?}", broken(&r, false));
        assert!(diff(r.document(), &r.rebuilt_document()).is_none());
        let page = &r.document().pages[0];
        assert_eq!(
            page.get("loop-c").unwrap().parent.as_deref(),
            Some("loop-e")
        );
        assert_eq!(page.get("loop-e").unwrap().parent.as_deref(), Some("1"));
        // Undo and redo still work from here.
        let after = r.document().clone();
        r.undo().unwrap();
        assert!(diff(r.document(), &before).is_none());
        r.redo().unwrap();
        assert!(diff(r.document(), &after).is_none());
    }
}

#[test]
fn an_edge_is_never_moved_below_itself() {
    // Before the fix this looped for ever or overflowed the stack: fail instead.
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        edge_below_itself_case();
        let _ = done.send(());
    });
    match wait.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(()) => {}
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("the operation did not finish: a cycle in the cell tree")
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("the case failed"),
    }
}
