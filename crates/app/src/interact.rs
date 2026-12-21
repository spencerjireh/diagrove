//! The editor without a window: a script of pointer and key events replayed
//! through the same commands the canvas and the keyboard send
//! ([`Command::PointerDown`], [`Command::PointerMove`], [`Command::PointerUp`] and
//! the shortcut table of [`crate::shell::key_command`]).
//!
//! `diagrove interact` reads the script from JSON; the format is in
//! docs/specs/10-ui.md.

use diagrove_geom::Point;

use crate::edit::Mods;
use crate::editor::{Command, Editor, Viewport};

/// One scripted event. Coordinates are page units.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Down { point: Point, mods: Mods },
    Move { point: Point, mods: Mods },
    Up { point: Point, mods: Mods },
    Key { key: String, mods: Mods },
    Select { ids: Vec<String> },
}

/// A script: the view it runs in, whether the grid snaps, and the events.
#[derive(Clone, Debug, PartialEq)]
pub struct Script {
    /// draw.io's view scale and translate: `screen = (page + (dx, dy)) * scale`.
    pub scale: f64,
    pub dx: f64,
    pub dy: f64,
    pub grid: bool,
    pub events: Vec<Event>,
}

/// Why a script could not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Open(String),
    NoPage(String),
    UnknownKey(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Open(e) => write!(f, "{e}"),
            Error::NoPage(id) => write!(f, "no page with the ID {id:?}"),
            Error::UnknownKey(k) => write!(f, "unknown key {k:?}"),
        }
    }
}

/// Opens `bytes` in a new editor at the page with ID `page` (the first page
/// without one), replays `script` and returns the document as `.drawio` text.
pub fn run(name: &str, bytes: &[u8], script: &Script, page: Option<&str>) -> Result<String, Error> {
    let mut editor = Editor::new();
    editor.set_canvas_size(1200.0, 800.0);
    editor.apply(Command::Open {
        name: name.to_owned(),
        bytes: bytes.to_vec(),
    });
    if let Some(e) = editor.error() {
        return Err(Error::Open(e.to_owned()));
    }
    if let Some(id) = page {
        let count = editor.page_names().len();
        let index = (0..count)
            .find(|&i| {
                editor.apply(Command::SetPage(i));
                editor.page().is_some_and(|p| p.id == id)
            })
            .ok_or_else(|| Error::NoPage(id.to_owned()))?;
        editor.apply(Command::SetPage(index));
    }
    replay(&mut editor, script)?;
    editor
        .export()
        .ok_or_else(|| Error::Open("nothing to save".to_owned()))
}

/// Replays `script` on an open editor.
pub fn replay(editor: &mut Editor, script: &Script) -> Result<(), Error> {
    let zoom = if script.scale.is_finite() && script.scale > 0.0 {
        script.scale
    } else {
        1.0
    };
    editor.viewport = Viewport {
        origin: Point::new(-script.dx, -script.dy),
        zoom,
    };
    editor.grid = script.grid;
    // Keys far apart in time: each arrow key press is its own undo step.
    let mut clock = 0.0;
    for event in &script.events {
        clock += 10_000.0;
        let command = match event {
            Event::Down { point, mods } => Command::PointerDown {
                point: *point,
                mods: *mods,
            },
            Event::Move { point, mods } => Command::PointerMove {
                point: *point,
                mods: *mods,
            },
            Event::Up { point, mods } => Command::PointerUp {
                point: *point,
                mods: *mods,
            },
            Event::Select { ids } => Command::SelectElements(ids.clone()),
            Event::Key { key, mods } => {
                match crate::shell::key_command(editor, key, *mods, clock) {
                    Some(command) => command,
                    None if egui::Key::from_name(key).is_some() => continue,
                    None => return Err(Error::UnknownKey(key.clone())),
                }
            }
        };
        editor.apply(command);
    }
    // A press still held at the end is released where it is.
    if editor.is_pressed() {
        editor.apply(Command::CancelGesture);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four shapes and four edges; the expected results below were measured
    /// with the same scripts in draw.io at the pinned commit.
    const EDGES: &str = r#"<mxfile><diagram id="p1" name="Page-1"><mxGraphModel grid="1" gridSize="10"><root><mxCell id="0"/><mxCell id="1" parent="0"/>
<mxCell id="a" value="A" style="rounded=0;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="40" y="40" width="120" height="60" as="geometry"/></mxCell>
<mxCell id="b" value="B" style="rounded=0;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="280" y="40" width="120" height="60" as="geometry"/></mxCell>
<mxCell id="c" value="C" style="ellipse;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="280" y="200" width="80" height="80" as="geometry"/></mxCell>
<mxCell id="d" value="D" style="rounded=0;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="40" y="240" width="120" height="60" as="geometry"/></mxCell>
<mxCell id="e1" style="html=1;endArrow=classic;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>
<mxCell id="e2" style="edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;" edge="1" parent="1" source="a" target="c"><mxGeometry relative="1" as="geometry"/></mxCell>
<mxCell id="e3" style="edgeStyle=elbowEdgeStyle;html=1;" edge="1" parent="1" source="d" target="c"><mxGeometry relative="1" as="geometry"/></mxCell>
<mxCell id="e4" value="hello" style="html=1;endArrow=classic;" edge="1" parent="1" source="d" target="b"><mxGeometry relative="1" as="geometry"><Array as="points"><mxPoint x="220" y="160"/></Array></mxGeometry></mxCell>
</root></mxGraphModel></diagram></mxfile>"#;

    fn drag(select: Option<&str>, from: (f64, f64), via: (f64, f64), to: (f64, f64)) -> Script {
        let p = |(x, y): (f64, f64)| Point::new(x, y);
        let m = Mods::default();
        let mut events = Vec::new();
        if let Some(id) = select {
            events.push(Event::Select {
                ids: vec![id.to_owned()],
            });
        }
        events.extend([
            Event::Move {
                point: p(from),
                mods: m,
            },
            Event::Down {
                point: p(from),
                mods: m,
            },
            Event::Move {
                point: p(via),
                mods: m,
            },
            Event::Move {
                point: p(to),
                mods: m,
            },
            Event::Up {
                point: p(to),
                mods: m,
            },
        ]);
        Script {
            scale: 1.0,
            dx: 0.0,
            dy: 0.0,
            grid: true,
            events,
        }
    }

    /// Hovers shape `a` first, so that its hover arrows show.
    fn from_arrow(via: (f64, f64), to: (f64, f64)) -> Script {
        let mut script = drag(None, (178.0, 70.0), via, to);
        script.events.insert(
            0,
            Event::Move {
                point: Point::new(100.0, 70.0),
                mods: Mods::default(),
            },
        );
        script
    }

    fn edited(script: &Script) -> diagrove_model::Page {
        let out = run("edges.drawio", EDGES.as_bytes(), script, None).unwrap();
        let import = diagrove_compat_drawio::import(out.as_bytes()).unwrap();
        import.document.pages[0].clone()
    }

    #[test]
    fn dragging_a_hover_arrow_to_a_connection_point_draws_an_edge() {
        let page = edited(&from_arrow((250.0, 72.0), (341.0, 101.0)));
        let new: Vec<_> = page
            .elements()
            .iter()
            .filter(|e| {
                !["0", "1", "a", "b", "c", "d", "e1", "e2", "e3", "e4"].contains(&e.id.as_str())
            })
            .collect();
        assert_eq!(new.len(), 1);
        let e = new[0];
        assert_eq!(
            e.style.to_string(),
            "edgeStyle=orthogonalEdgeStyle;rounded=0;orthogonalLoop=1;jettySize=auto;html=1;entryX=0.5;entryY=1;entryDx=0;entryDy=0;defaultLabelBackgroundColor=page;labelPadding=0 4;"
        );
        assert_eq!(
            (e.source.as_deref(), e.target.as_deref()),
            (Some("a"), Some("b"))
        );
        // Inserted directly below its source.
        let order: Vec<&str> = page.elements().iter().map(|e| e.id.as_str()).collect();
        let at = order.iter().position(|id| *id == e.id).unwrap();
        assert_eq!(order[at + 1], "a");
    }

    #[test]
    fn a_dangling_edge_ends_on_the_grid() {
        let page = edited(&from_arrow((190.0, 200.0), (203.0, 417.0)));
        let e = page
            .elements()
            .iter()
            .find(|e| e.kind == diagrove_model::ElementKind::Edge && e.target.is_none())
            .cloned()
            .unwrap();
        assert_eq!(
            e.geometry.unwrap().target_point,
            Some(Point::new(200.0, 420.0))
        );
    }

    #[test]
    fn edge_handles_reconnect_add_waypoints_and_move_segments() {
        let page = edited(&drag(
            Some("e1"),
            (280.0, 70.0),
            (300.0, 150.0),
            (320.0, 201.0),
        ));
        let e1 = page.get("e1").unwrap();
        assert_eq!(e1.target.as_deref(), Some("c"));
        assert_eq!(
            e1.style.to_string(),
            "html=1;endArrow=classic;entryX=0.5;entryY=0;entryDx=0;entryDy=0;"
        );

        let page = edited(&drag(
            Some("e1"),
            (280.0, 70.0),
            (400.0, 300.0),
            (503.0, 397.0),
        ));
        let e1 = page.get("e1").unwrap();
        assert_eq!(e1.target, None);
        assert_eq!(
            e1.geometry.as_ref().unwrap().target_point,
            Some(Point::new(500.0, 400.0))
        );

        let page = edited(&drag(
            Some("e1"),
            (220.0, 70.0),
            (221.0, 100.0),
            (222.0, 143.0),
        ));
        assert_eq!(
            page.get("e1").unwrap().geometry.as_ref().unwrap().points,
            vec![Point::new(220.0, 140.0)]
        );

        let page = edited(&drag(
            Some("e2"),
            (240.0, 70.0),
            (240.0, 50.0),
            (243.0, 21.0),
        ));
        assert_eq!(
            page.get("e2").unwrap().geometry.as_ref().unwrap().points,
            vec![Point::new(100.0, 20.0), Point::new(320.0, 20.0)]
        );

        let page = edited(&drag(
            Some("e3"),
            (220.0, 255.0),
            (230.0, 255.0),
            (247.0, 258.0),
        ));
        assert_eq!(
            page.get("e3").unwrap().geometry.as_ref().unwrap().points,
            vec![Point::new(250.0, 260.0)]
        );

        // The label of the edge keeps where it is shown (keepEdgeLabelPositions).
        let page = edited(&drag(
            Some("e2"),
            (320.0, 135.0),
            (340.0, 135.0),
            (378.0, 137.0),
        ));
        let geo = page.get("e2").unwrap().geometry.clone().unwrap();
        assert_eq!(
            geo.points,
            vec![Point::new(380.0, 70.0), Point::new(380.0, 240.0)]
        );
        assert_eq!(geo.x, -0.2927);
    }

    #[test]
    fn an_edge_drawn_is_one_undo_step() {
        let mut script = from_arrow((250.0, 72.0), (330.0, 75.0));
        script.events.push(Event::Key {
            key: "Z".to_owned(),
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        });
        let page = edited(&script);
        assert_eq!(page.elements().len(), 10);
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;

    #[test]
    fn a_pointer_drag_moves_a_shape_and_ends_on_release() {
        let doc = r#"<mxfile><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
<mxCell id="a" value="A" style="rounded=0;html=1;" vertex="1" parent="1"><mxGeometry x="40" y="40" width="120" height="60" as="geometry"/></mxCell>
</root></mxGraphModel></diagram></mxfile>"#;
        let m = Mods::default();
        let p = Point::new;
        let script = Script {
            scale: 1.0,
            dx: 0.0,
            dy: 0.0,
            grid: true,
            events: vec![
                Event::Down {
                    point: p(100.0, 70.0),
                    mods: m,
                },
                Event::Move {
                    point: p(120.0, 80.0),
                    mods: m,
                },
                Event::Move {
                    point: p(141.0, 92.0),
                    mods: m,
                },
                Event::Up {
                    point: p(141.0, 92.0),
                    mods: m,
                },
            ],
        };
        let mut editor = Editor::new();
        editor.apply(Command::Open {
            name: "a.drawio".into(),
            bytes: doc.as_bytes().to_vec(),
        });
        replay(&mut editor, &script).unwrap();
        assert!(!editor.is_pressed() && !editor.is_editing());
        let g = editor
            .page()
            .unwrap()
            .get("a")
            .unwrap()
            .geometry
            .clone()
            .unwrap();
        assert_eq!((g.x, g.y), (80.0, 60.0));
        assert_eq!(editor.selection(), ["a".to_owned()]);
    }
}
