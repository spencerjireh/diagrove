//! The judge's model and the hand-written cases must agree: where they do not, one of
//! them misreads the contract.

use diagrove_excalidrawjudge::check;
use diagrove_excalidrawjudge::emit;
use diagrove_excalidrawjudge::fault::Faulty;
use diagrove_excalidrawjudge::hand;
use diagrove_excalidrawjudge::judge::AREAS;
use diagrove_excalidrawjudge::model::{self, Ctx};
use std::path::PathBuf;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/excalidraw")
}

#[test]
fn the_model_gives_what_the_hand_written_cases_expect() {
    let mut failures = Vec::new();
    let mut count = 0;
    for a in AREAS {
        for h in hand::load(&corpus(), a.key).expect("the hand-written cases load") {
            count += 1;
            let name = format!("{}/{}", a.key, h.name);
            let got = model::convert(
                &h.scene,
                &Ctx {
                    fault: Faulty(None),
                    alts: false,
                },
            );
            match (&h.want, got) {
                (None, Err(_)) => {}
                (None, Ok(_)) => failures.push(format!(
                    "{name}: the model reads a scene written as unreadable"
                )),
                (Some(_), Err(e)) => {
                    failures.push(format!("{name}: the model cannot read the scene: {e}"))
                }
                (Some(want), Ok(got)) => {
                    // Through the written file, as the judge sees the product.
                    let file = emit::file(&got.page, Faulty(None), "diagrove", None);
                    let result = check::read(file.as_bytes())
                        .and_then(|page| check::same_page(&want.page, &page))
                        .and_then(|()| {
                            let stderr: String =
                                got.notes.iter().map(|n| format!("{n}\n")).collect();
                            check::same_notes(&want.notes, stderr.as_bytes())
                        });
                    if let Err(e) = result {
                        failures.push(format!("{name}: {e}"));
                    }
                }
            }
        }
    }
    assert!(count >= 100, "only {count} hand-written cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_export_model_gives_what_the_hand_written_cases_expect() {
    use diagrove_excalidrawjudge::{xcheck, xmodel, xpage, xsuite};
    let mut failures = Vec::new();
    let mut count = 0;
    for a in AREAS {
        for h in xsuite::hand(&corpus(), a.key).expect("the hand-written export cases load") {
            count += 1;
            let name = format!("{}/{}", a.key, h.name);
            let pages = match xpage::read(&h.file) {
                Ok(p) => p,
                Err(e) => {
                    if h.want.is_some() {
                        failures.push(format!("{name}: the file is not read: {e}"));
                    }
                    continue;
                }
            };
            let n = h
                .page
                .as_deref()
                .map_or(Some(1), |p| p.parse::<usize>().ok());
            let page = n.and_then(|n| n.checked_sub(1)).and_then(|i| pages.get(i));
            match (&h.want, page) {
                (None, None) => {}
                (None, Some(_)) => failures.push(format!("{name}: the page exists")),
                (Some(_), None) => failures.push(format!("{name}: no such page")),
                (Some(want), Some(page)) => {
                    // Through the written scene, as the judge sees the product.
                    let cx = xmodel::XCtx::expecting();
                    let got = xmodel::export(page, &cx);
                    let text = xmodel::scene_text(&got, &cx, None);
                    let result = xcheck::read(text.as_bytes())
                        .and_then(|scene| {
                            xcheck::same_scene(want, &scene)?;
                            xcheck::references(&scene)
                        })
                        .and_then(|()| {
                            let stderr: String =
                                got.notes.iter().map(|n| format!("{n}\n")).collect();
                            xcheck::same_notes(&want.wanted, stderr.as_bytes())
                        })
                        .and_then(|()| {
                            // The lines the model leaves open are those the case does,
                            // and the cell's box of a drawn shape is the one written.
                            if got.wanted != want.wanted {
                                return Err(format!(
                                    "the model gives the notes {:?}, the case {:?}",
                                    got.wanted, want.wanted
                                ));
                            }
                            for (w, g) in want.elements.iter().zip(&got.elements) {
                                match (&w.drawn, &g.drawn) {
                                    (None, None) => {}
                                    (Some(a), Some(b))
                                        if a.cell
                                            .iter()
                                            .zip(b.cell)
                                            .all(|(p, q)| (p - q).abs() < 1e-9) => {}
                                    _ => {
                                        return Err(format!(
                                            "the model and the case differ on the drawn shape {:?}",
                                            w.text("id").unwrap_or_default()
                                        ))
                                    }
                                }
                            }
                            Ok(())
                        });
                    if let Err(e) = result {
                        failures.push(format!("{name}: {e}"));
                    }
                }
            }
        }
    }
    assert!(count >= 25, "only {count} hand-written export cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
