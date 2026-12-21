use diagrove_replica::Replica;
use diagrove_syncjudge::gen::Gen;
use diagrove_syncjudge::rng::Rng;
use diagrove_syncjudge::stub::validate::{check, index_of, Checks};
use std::collections::BTreeMap;

fn main() {
    let dir = std::env::args().nth(1).unwrap();
    let rounds: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "drawio"))
        .collect();
    files.sort();
    let mut n_ok = 0;
    let mut n_bad = 0;
    for (fi, f) in files.iter().enumerate() {
        let bytes = std::fs::read(f).unwrap();
        let Ok(imp) = diagrove_compat_drawio::import(&bytes) else {
            continue;
        };
        let Ok(base) = Replica::from_document(&imp.document, 1) else {
            continue;
        };
        let server = loro::LoroDoc::new();
        server.import(&base.snapshot()).unwrap();
        let mut index = index_of(&server);
        let mut reps: Vec<Replica> = (0..3)
            .map(|i| Replica::load(&base.snapshot(), 100 + i).unwrap())
            .collect();
        let mut rng = Rng::new(fi as u64 * 7 + 1);
        for _ in 0..rounds {
            let i = rng.below(reps.len());
            let r = &mut reps[i];
            let before = r.version();
            let roll = rng.below(10);
            let what;
            if roll == 0 {
                what = "undo".to_string();
                let _ = r.undo();
            } else if roll == 1 {
                what = "redo".to_string();
                let _ = r.redo();
            } else {
                let Some(ops) = (Gen { rng: &mut rng }).ops(r) else {
                    continue;
                };
                what = format!("{:?}", ops[0])
                    .split([' ', '{', '('])
                    .next()
                    .unwrap_or("")
                    .to_string();
                if r.transact(ops).is_err() {
                    continue;
                }
            }
            let up = r.updates_since(&before).unwrap();
            if diagrove_syncjudge::client::spans(&up).is_empty() {
                continue;
            }
            match check(&server, &index, &up, r.peer(), 0, Checks::default()) {
                Ok(a) => {
                    n_ok += 1;
                    server.import(&up).unwrap();
                    index = a.index;
                    for (j, o) in reps.iter_mut().enumerate() {
                        if j != i {
                            let _ = o.import(&up);
                        }
                    }
                }
                Err(v) => {
                    n_bad += 1;
                    let k = format!("{what}: {v:?}");
                    seen.entry(k)
                        .or_default()
                        .push(f.file_name().unwrap().to_string_lossy().into_owned());
                    // keep replicas in step anyway
                    server.import(&up).unwrap();
                    index = index_of(&server);
                    for (j, o) in reps.iter_mut().enumerate() {
                        if j != i {
                            let _ = o.import(&up);
                        }
                    }
                }
            }
        }
    }
    println!("accepted {n_ok}, refused {n_bad}");
    for (k, v) in &seen {
        println!("{:4} {k:.300}  e.g. {}", v.len(), v[0]);
    }
}
