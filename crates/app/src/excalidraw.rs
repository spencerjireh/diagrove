//! The editor's entry for Excalidraw scenes (docs/specs/07-excalidraw.md, "Contract
//! (M6, first round): import", "Editor"): which reader an opened file goes to, the
//! name the imported document gets, and a pasted scene as cells to insert; and for
//! "Export as Excalidraw" ("Contract (M6, third round): export", "Editor"): the
//! name the scene is saved under.
//!
//! Reading a scene is `diagrove_excalidraw::import` and writing one is
//! `diagrove_excalidraw::export`; nothing here looks inside one.

use std::collections::{HashMap, HashSet};

use diagrove_compat_drawio::clipboard::Paste;
use diagrove_model::{Document, Element, ElementKind};

/// The reader the bytes of an opened file go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// The `.drawio` reader, as for every file before the import existed.
    Drawio,
    /// The Excalidraw import: a scene as JSON, or embedded in an SVG or a PNG.
    Excalidraw,
}

/// Chooses by content, never by the file's name (07, "Input").
pub fn reader(bytes: &[u8]) -> Reader {
    if diagrove_excalidraw::is_scene(bytes) {
        Reader::Excalidraw
    } else {
        Reader::Drawio
    }
}

/// True for pasted text that is a scene.
pub fn is_pasted_scene(text: &str) -> bool {
    reader(text.as_bytes()) == Reader::Excalidraw
}

/// The name of the document made from the scene in `file`: the file's name with
/// its extension replaced by `.drawio`. `.excalidraw`, `.excalidraw.svg` and
/// `.excalidraw.png` (in any case) each count as one extension; of any other name
/// the last extension goes, and a name without one gets `.drawio` added. Folders
/// in front of the name stay.
pub fn document_name(file: &str) -> String {
    let start = file.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let name = &file[start..];
    let lower = name.to_lowercase();
    let known = [".excalidraw.svg", ".excalidraw.png", ".excalidraw"];
    let stem = known
        .iter()
        .find(|ext| lower.len() > ext.len() && lower.ends_with(**ext))
        // Lower-casing these ASCII endings keeps their length in bytes.
        .map(|ext| &name[..name.len() - ext.len()])
        .or_else(|| {
            // A leading dot is part of the name, not the start of an extension.
            name.rfind('.').filter(|i| *i > 0).map(|i| &name[..i])
        })
        .unwrap_or(name);
    format!("{}{stem}.drawio", &file[..start])
}

/// The name "Export as Excalidraw" saves under: the document's name with
/// `.excalidraw` in place of a final `.drawio` (in any case), or added to a name
/// that has none.
pub fn export_name(document: &str) -> String {
    const EXT: &str = ".drawio";
    let cut = document.len().saturating_sub(EXT.len());
    let stem = match document.get(cut..) {
        Some(end) if end.eq_ignore_ascii_case(EXT) => &document[..cut],
        _ => document,
    };
    format!("{stem}.excalidraw")
}

/// The cells of the first page of an imported scene in the form pasted cells
/// have: parents before children and back to front, a cell directly on a layer
/// with no parent. Root and layers are left out; so is anything not below them.
/// IDs are the document's own; inserting gives fresh ones.
pub fn as_paste(document: &Document) -> Paste {
    let Some(page) = document.pages.first() else {
        return Paste::default();
    };
    let cells: Vec<&Element> = page
        .elements()
        .iter()
        .filter(|e| e.kind != ElementKind::Structural)
        .collect();
    let ids: HashSet<&str> = cells.iter().map(|e| e.id.as_str()).collect();
    let layers: HashSet<&str> = page.layers().iter().map(|l| l.id.as_str()).collect();
    let mut children: HashMap<&str, Vec<&Element>> = HashMap::new();
    let mut tops = Vec::new();
    for e in &cells {
        match e.parent.as_deref() {
            Some(p) if ids.contains(p) => children.entry(p).or_default().push(e),
            Some(p) if layers.contains(p) => tops.push(*e),
            _ => {}
        }
    }
    let mut paste = Paste::default();
    let mut seen = HashSet::new();
    let mut stack: Vec<&Element> = tops.into_iter().rev().collect();
    while let Some(e) = stack.pop() {
        if !seen.insert(e.id.as_str()) {
            continue;
        }
        let mut cell = e.clone();
        if !ids.contains(cell.parent.as_deref().unwrap_or("")) {
            cell.parent = None;
        }
        paste.elements.push(cell);
        if let Some(below) = children.get(e.id.as_str()) {
            stack.extend(below.iter().rev());
        }
    }
    paste.dropped = cells.len() - paste.elements.len();
    paste
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_is_named_after_the_document_with_excalidraw_as_extension() {
        for (document, file) in [
            ("plan.drawio", "plan.excalidraw"),
            ("Plan B.DRAWIO", "Plan B.excalidraw"),
            ("plan", "plan.excalidraw"),
            ("plan.xml", "plan.xml.excalidraw"),
            ("plan.drawio.xml", "plan.drawio.xml.excalidraw"),
            ("a.drawio.drawio", "a.drawio.excalidraw"),
            (".drawio", ".excalidraw"),
            ("\u{e9}t\u{e9}.drawio", "\u{e9}t\u{e9}.excalidraw"),
            ("\u{e9}", "\u{e9}.excalidraw"),
            ("", ".excalidraw"),
        ] {
            assert_eq!(export_name(document), file, "{document}");
        }
        // A scene that was opened and is exported again gets its own name back.
        for file in ["x.excalidraw", "x.excalidraw.svg", "x.excalidraw.png"] {
            assert_eq!(export_name(&document_name(file)), "x.excalidraw");
        }
    }

    #[test]
    fn the_document_is_named_after_the_file_with_drawio_as_extension() {
        for (file, name) in [
            ("x.excalidraw", "x.drawio"),
            ("x.excalidraw.svg", "x.drawio"),
            ("x.excalidraw.png", "x.drawio"),
            ("Plan B.EXCALIDRAW.PNG", "Plan B.drawio"),
            ("sketch.svg", "sketch.drawio"),
            ("sketch.png", "sketch.drawio"),
            ("scene.json", "scene.drawio"),
            ("a.b.excalidraw", "a.b.drawio"),
            ("a.b.svg", "a.b.drawio"),
            ("noextension", "noextension.drawio"),
            ("already.drawio", "already.drawio"),
            (".excalidraw", ".excalidraw.drawio"),
            (".hidden", ".hidden.drawio"),
            ("", ".drawio"),
            (
                "/home/me/my.files/x.excalidraw",
                "/home/me/my.files/x.drawio",
            ),
            ("/home/me/my.files/x", "/home/me/my.files/x.drawio"),
            ("C:\\work\\x.excalidraw.svg", "C:\\work\\x.drawio"),
            ("\u{e9}t\u{e9}.excalidraw", "\u{e9}t\u{e9}.drawio"),
        ] {
            assert_eq!(document_name(file), name, "{file}");
        }
    }

    #[test]
    fn what_is_not_a_scene_goes_to_the_drawio_reader() {
        for bytes in [
            &b""[..],
            b"<mxfile><diagram><mxGraphModel/></diagram></mxfile>",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            b"\x89PNG\r\n\x1a\n",
            b"not a diagram",
            b"{\"type\":\"other\",\"elements\":[]}",
            b"[1,2,3]",
            b"{\"elements\":7}",
        ] {
            assert_eq!(reader(bytes), Reader::Drawio);
            assert!(!is_pasted_scene(&String::from_utf8_lossy(bytes)));
        }
    }

    /// The other half of the routing. It follows `is_scene`, so it holds only
    /// once the import is built; with the stub nothing is a scene.
    #[test]
    fn a_scene_goes_to_the_import() {
        let scene = br#"{"type":"excalidraw","elements":[]}"#;
        assert_eq!(
            reader(scene) == Reader::Excalidraw,
            diagrove_excalidraw::is_scene(scene)
        );
        if diagrove_excalidraw::import(scene).is_ok() {
            assert_eq!(reader(scene), Reader::Excalidraw);
            let clip = r#"{"type":"excalidraw/clipboard","elements":[]}"#;
            assert!(is_pasted_scene(clip));
        }
    }

    fn document(xml: &str) -> Document {
        diagrove_compat_drawio::import(xml.as_bytes())
            .unwrap()
            .document
    }

    #[test]
    fn the_cells_of_a_page_come_parents_first_without_root_and_layers() {
        let doc = document(
            r#"<mxfile><diagram name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
            <mxCell id="x1" value="A" vertex="1" parent="1"><mxGeometry x="10" y="20" width="30" height="40" as="geometry"/></mxCell>
            <mxCell id="x2" style="group" vertex="1" parent="1"><mxGeometry x="100" y="100" width="200" height="100" as="geometry"/></mxCell>
            <mxCell id="x3" value="B" vertex="1" parent="x2"><mxGeometry width="50" height="50" as="geometry"/></mxCell>
            <mxCell id="x4" edge="1" parent="1" source="x1" target="x3"><mxGeometry relative="1" as="geometry"/></mxCell>
            <mxCell id="x5" value="lost" vertex="1" parent="nowhere"><mxGeometry width="5" height="5" as="geometry"/></mxCell>
            </root></mxGraphModel></diagram></mxfile>"#,
        );
        let paste = as_paste(&doc);
        let got: Vec<(&str, Option<&str>)> = paste
            .elements
            .iter()
            .map(|e| (e.id.as_str(), e.parent.as_deref()))
            .collect();
        assert_eq!(
            got,
            [("x1", None), ("x2", None), ("x3", Some("x2")), ("x4", None)]
        );
        assert!(paste.layers.is_empty());
        let top: Vec<&str> = paste.top_level().map(|e| e.id.as_str()).collect();
        assert_eq!(top, ["x1", "x2", "x4"]);
        assert_eq!(paste.elements[3].source.as_deref(), Some("x1"));
        assert_eq!(as_paste(&Document::default()), Paste::default());
    }

    // ---- in the editor -----------------------------------------------------

    use crate::editor::{Command, Editor};

    const FLOWCHART: &[u8] = include_bytes!("../../../corpus/unit/structure-flowchart.drawio");
    const CELLS: &str = r#"<mxfile><diagram name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
        <mxCell id="x1" value="A" vertex="1" parent="1"><mxGeometry x="5000" y="-3000" width="100" height="40" as="geometry"/></mxCell>
        <mxCell id="x2" style="group" vertex="1" parent="1"><mxGeometry x="5200" y="-3000" width="200" height="100" as="geometry"/></mxCell>
        <mxCell id="x3" value="B" vertex="1" parent="x2"><mxGeometry x="10" y="20" width="50" height="50" as="geometry"/></mxCell>
        <mxCell id="x4" edge="1" parent="1" source="x1" target="x3"><mxGeometry relative="1" as="geometry"><mxPoint x="5100" y="-2980" as="sourcePoint"/><mxPoint x="5210" y="-2960" as="targetPoint"/></mxGeometry></mxCell>
        </root></mxGraphModel></diagram></mxfile>"#;
    /// A scene as Excalidraw puts it on the clipboard, written for this test.
    const CLIPBOARD: &str = r#"{"type":"excalidraw/clipboard","elements":[
        {"id":"a","type":"rectangle","x":900,"y":700,"width":120,"height":60},
        {"id":"b","type":"ellipse","x":1200,"y":700,"width":80,"height":80},
        {"id":"c","type":"arrow","x":1020,"y":730,"points":[[0,0],[180,10]],
         "startBinding":{"elementId":"a"},"endBinding":{"elementId":"b"}},
        {"id":"d","type":"hexagon","x":0,"y":0,"width":10,"height":10}],"files":{}}"#;

    fn opened() -> Editor {
        let mut editor = Editor::new();
        editor.set_canvas_size(800.0, 600.0);
        editor.apply(Command::Open {
            name: "flowchart.drawio".into(),
            bytes: FLOWCHART.to_vec(),
        });
        assert!(editor.error().is_none());
        editor
    }

    fn ids(editor: &Editor) -> Vec<String> {
        let page = editor.page().unwrap();
        page.elements().iter().map(|e| e.id.clone()).collect()
    }

    #[test]
    fn pasted_cells_get_fresh_ids_follow_each_other_and_are_one_undo_step() {
        let mut editor = opened();
        let before = editor.export().unwrap();
        let had = ids(&editor);
        let layer = edit_layer(&editor);
        editor.insert_paste(as_paste(&document(CELLS)), vec!["a note".to_owned()]);

        let page = editor.page().unwrap();
        let new: Vec<&Element> = page
            .elements()
            .iter()
            .filter(|e| !had.contains(&e.id))
            .collect();
        assert_eq!(new.len(), 4);
        assert!(new.iter().all(|e| !e.id.starts_with('x')));
        let by_label = |label: &str| *new.iter().find(|e| e.label == label).unwrap();
        let (a, b) = (by_label("A"), by_label("B"));
        let group = *new.iter().find(|e| e.style.to_string() == "group").unwrap();
        let edge = *new.iter().find(|e| e.kind == ElementKind::Edge).unwrap();
        // Parents and terminals follow the new IDs; the top cells are on the layer.
        assert_eq!(a.parent.as_deref(), Some(layer.as_str()));
        assert_eq!(group.parent.as_deref(), Some(layer.as_str()));
        assert_eq!(edge.parent.as_deref(), Some(layer.as_str()));
        assert_eq!(b.parent.as_deref(), Some(group.id.as_str()));
        assert_eq!(edge.source.as_deref(), Some(a.id.as_str()));
        assert_eq!(edge.target.as_deref(), Some(b.id.as_str()));
        // On top of what was there, in the order given.
        let order: Vec<&str> = page
            .children(&layer)
            .map(|e| e.id.as_str())
            .filter(|id| !had.iter().any(|h| h == id))
            .collect();
        assert_eq!(order, [a.id.as_str(), group.id.as_str(), edge.id.as_str()]);
        assert!(page
            .children(&layer)
            .skip_while(|e| had.contains(&e.id))
            .all(|e| !had.contains(&e.id)));
        // The box around the top cells sits in the middle of the view, the cells
        // as they were to each other; the child keeps its place in its parent.
        let (ga, gg, gb) = (
            a.geometry.clone().unwrap(),
            group.geometry.clone().unwrap(),
            b.geometry.clone().unwrap(),
        );
        assert_eq!((gg.x - ga.x, gg.y - ga.y), (200.0, 0.0));
        assert_eq!((gb.x, gb.y), (10.0, 20.0));
        let centre = editor.visible_area().center();
        let mid = ((ga.x + gg.x + gg.width) / 2.0, gg.y + gg.height / 2.0);
        assert!((mid.0 - centre.x).abs() <= 0.5 && (mid.1 - centre.y).abs() <= 0.5);
        let ge = edge.geometry.clone().unwrap();
        let sp = ge.source_point.unwrap();
        assert_eq!((sp.x - ga.x, sp.y - ga.y), (100.0, 20.0));
        // Selected: the top cells, not what is inside them.
        let mut selected = editor.selection().to_vec();
        selected.sort();
        let mut tops = vec![a.id.clone(), group.id.clone(), edge.id.clone()];
        tops.sort();
        assert_eq!(selected, tops);
        assert!(editor.is_dirty());
        assert_eq!(editor.import_warnings().last().unwrap(), "a note");

        // One step back is the document as it was.
        editor.apply(Command::Undo);
        assert_eq!(editor.export().unwrap(), before);
        assert_eq!(ids(&editor), had);
        assert!(!editor.can_undo() && editor.selection().is_empty());
        editor.apply(Command::Redo);
        assert_eq!(ids(&editor).len(), had.len() + 4);
    }

    fn edit_layer(editor: &Editor) -> String {
        crate::edit::insert_layer(editor.page().unwrap())
            .unwrap()
            .id
            .clone()
    }

    #[test]
    fn pasting_twice_gives_ids_that_differ() {
        let mut editor = opened();
        let had = ids(&editor).len();
        editor.insert_paste(as_paste(&document(CELLS)), Vec::new());
        editor.insert_paste(as_paste(&document(CELLS)), Vec::new());
        let all = ids(&editor);
        let unique: HashSet<&String> = all.iter().collect();
        assert_eq!(all.len(), had + 8);
        assert_eq!(unique.len(), all.len());
        editor.apply(Command::Undo);
        assert_eq!(ids(&editor).len(), had + 4);
    }

    #[test]
    fn pasted_text_that_is_not_a_scene_does_nothing() {
        let mut editor = opened();
        let before = editor.export().unwrap();
        for text in [
            "hello",
            "",
            "{\"a\":1}",
            "<mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel>",
            "{\"type\":\"other\",\"elements\":[]}",
        ] {
            editor.apply(Command::Paste(text.to_owned()));
        }
        assert_eq!(editor.export().unwrap(), before);
        assert!(!editor.is_dirty() && !editor.can_undo());
        assert!(editor.error().is_none() && editor.selection().is_empty());
        // With no document there is nothing to paste into, scene or not.
        let mut empty = Editor::new();
        empty.apply(Command::Paste(CLIPBOARD.to_owned()));
        assert!(!empty.has_document() && empty.error().is_none());
    }

    #[test]
    fn a_read_only_document_takes_no_paste() {
        let mut editor = opened();
        let before = editor.export().unwrap();
        editor.apply(Command::SetReadOnly(true));
        editor.apply(Command::Paste(CLIPBOARD.to_owned()));
        assert_eq!(editor.export().unwrap(), before);
        assert!(editor.error().is_none());
    }

    #[test]
    fn a_file_that_is_not_a_scene_opens_as_before() {
        let mut editor = Editor::new();
        editor.set_canvas_size(800.0, 600.0);
        editor.apply(Command::Open {
            name: "flowchart.excalidraw".into(),
            bytes: FLOWCHART.to_vec(),
        });
        // The content decides: a `.drawio` file keeps the name it was opened under.
        assert_eq!(editor.document_name(), Some("flowchart.excalidraw"));
        assert!(!editor.is_dirty() && editor.error().is_none());
        let generation = editor.generation();
        editor.apply(Command::Open {
            name: "bad.excalidraw".into(),
            bytes: b"not a diagram".to_vec(),
        });
        assert!(editor
            .error()
            .is_some_and(|e| e.starts_with("bad.excalidraw: ")));
        assert_eq!(editor.generation(), generation);
        assert_eq!(editor.document_name(), Some("flowchart.excalidraw"));
    }

    /// True once `diagrove_excalidraw` reads scenes. With the stub of the first
    /// commit nothing is a scene, and the tests below have nothing to check.
    fn import_is_built() -> bool {
        let built = diagrove_excalidraw::is_scene(CLIPBOARD.as_bytes())
            && diagrove_excalidraw::import(CLIPBOARD.as_bytes()).is_ok();
        if !built {
            eprintln!("the Excalidraw import is a stub: not checked");
        }
        built
    }

    #[test]
    fn a_scene_opens_as_a_new_unsaved_document_with_its_notes() {
        if !import_is_built() {
            return;
        }
        let scene = CLIPBOARD.replace("excalidraw/clipboard", "excalidraw");
        let imported = diagrove_excalidraw::import(scene.as_bytes()).unwrap();
        let mut editor = opened();
        editor.apply(Command::Open {
            name: "sketch.excalidraw".into(),
            bytes: scene.into_bytes(),
        });
        assert!(editor.error().is_none());
        assert_eq!(editor.document_name(), Some("sketch.drawio"));
        assert_eq!(editor.page_names(), ["Page-1"]);
        assert_eq!(editor.import_warnings(), imported.notes);
        assert_eq!(imported.notes, ["left out d: unknown element type hexagon"]);
        assert_eq!(
            editor.export().unwrap(),
            diagrove_compat_drawio::export(&imported.document)
        );
        assert!(editor.is_dirty() && !editor.can_undo());

        // An unreadable scene says why and changes nothing.
        let generation = editor.generation();
        let before = editor.export().unwrap();
        let broken = br#"{"type":"excalidraw","elements":[{"id":"a","type":"rectangle"}"#;
        if diagrove_excalidraw::is_scene(broken) {
            editor.apply(Command::Open {
                name: "broken.excalidraw".into(),
                bytes: broken.to_vec(),
            });
            let error = diagrove_excalidraw::import(broken).unwrap_err();
            assert_eq!(
                editor.error(),
                Some(&*format!("broken.excalidraw: {error}"))
            );
            assert_eq!(editor.generation(), generation);
            assert_eq!(editor.export().unwrap(), before);
            assert_eq!(editor.document_name(), Some("sketch.drawio"));
        }
    }

    #[test]
    fn a_pasted_scene_is_inserted_selected_and_undone_in_one_step() {
        if !import_is_built() {
            return;
        }
        let mut editor = opened();
        let before = editor.export().unwrap();
        let had = ids(&editor);
        let warnings = editor.import_warnings().len();
        editor.apply(Command::Paste(CLIPBOARD.to_owned()));
        assert!(editor.error().is_none());
        let page = editor.page().unwrap();
        let new: Vec<&Element> = page
            .elements()
            .iter()
            .filter(|e| !had.contains(&e.id))
            .collect();
        assert_eq!(new.len(), 3);
        let edge = new.iter().find(|e| e.kind == ElementKind::Edge).unwrap();
        let shapes: Vec<&str> = new
            .iter()
            .filter(|e| e.kind == ElementKind::Shape)
            .map(|e| e.id.as_str())
            .collect();
        assert!(shapes.contains(&edge.source.as_deref().unwrap()));
        assert!(shapes.contains(&edge.target.as_deref().unwrap()));
        assert_ne!(edge.source, edge.target);
        assert_eq!(editor.selection().len(), 3);
        assert_eq!(editor.document_name(), Some("flowchart.drawio"));
        assert_eq!(
            editor.import_warnings()[warnings..],
            ["left out d: unknown element type hexagon"]
        );
        editor.apply(Command::Undo);
        assert_eq!(editor.export().unwrap(), before);
        assert!(!editor.can_undo());
    }
}
