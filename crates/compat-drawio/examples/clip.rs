//! Prints the clipboard XML for cells of a file: `clip <file.drawio> [id...]`
//! (with no ID: every cell directly in a visible layer, which is what "select
//! all" selects in draw.io).
use diagrove_compat_drawio::clipboard::{encode, ModelView};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: clip <file.drawio> [id...]");
    let import = diagrove_compat_drawio::import(&std::fs::read(path).unwrap()).unwrap();
    let page = &import.document.pages[0];
    let mut ids: Vec<String> = args.collect();
    if ids.is_empty() {
        let layers: Vec<&str> = page
            .layers()
            .iter()
            .filter(|l| l.visible)
            .map(|l| l.id.as_str())
            .collect();
        ids = page
            .elements()
            .iter()
            .filter(|e| e.parent.as_deref().is_some_and(|p| layers.contains(&p)))
            .map(|e| e.id.clone())
            .collect();
    }
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    println!("{}", encode(page, &ids, &ModelView));
}
