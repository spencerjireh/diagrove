//! `diagrove interact`: replay a script of pointer and key events in the editor
//! without a window (docs/specs/10-ui.md, "Scripted interaction").

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use diagrove_app::edit::Mods;
use diagrove_app::interact::{self, Event, Script};
use diagrove_geom::Point;
use serde_json::Value;

pub fn run(
    input: &Path,
    script: &Path,
    output: &Path,
    page: Option<&str>,
) -> Result<ExitCode, String> {
    let bytes = fs::read(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
    let text =
        fs::read_to_string(script).map_err(|e| format!("cannot read {}: {e}", script.display()))?;
    let parsed = parse(&text).map_err(|e| format!("{}: {e}", script.display()))?;
    let name = input.file_name().map_or_else(
        || "input.drawio".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let out = interact::run(&name, &bytes, &parsed, page)
        .map_err(|e| format!("{}: {e}", input.display()))?;
    fs::write(output, out).map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    Ok(ExitCode::SUCCESS)
}

fn number(v: &Value, key: &str, default: f64) -> Result<f64, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(n) => n
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("{key:?} must be a number")),
    }
}

fn mods(v: &Value) -> Result<Mods, String> {
    let mut m = Mods::default();
    let Some(list) = v.get("mods") else {
        return Ok(m);
    };
    for item in list.as_array().ok_or("\"mods\" must be a list")? {
        match item.as_str() {
            Some("shift") => m.shift = true,
            Some("alt") => m.alt = true,
            Some("ctrl" | "meta") => m.ctrl = true,
            _ => return Err(format!("unknown modifier {item}")),
        }
    }
    Ok(m)
}

/// Reads the script format: `{"viewport": {"scale", "dx", "dy"}, "grid", "events"}`.
pub fn parse(text: &str) -> Result<Script, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let vp = v.get("viewport").cloned().unwrap_or(Value::Null);
    let mut events = Vec::new();
    for (i, e) in v
        .get("events")
        .and_then(Value::as_array)
        .ok_or("\"events\" must be a list")?
        .iter()
        .enumerate()
    {
        let at = |what: String| format!("event {i}: {what}");
        let kind = e
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| at("no \"type\"".into()))?;
        let point = || -> Result<Point, String> {
            Ok(Point::new(
                number(e, "x", f64::NAN).map_err(at)?,
                number(e, "y", f64::NAN).map_err(at)?,
            ))
        };
        let button_ok = e
            .get("button")
            .and_then(Value::as_str)
            .is_none_or(|b| b == "left");
        let m = mods(e).map_err(at)?;
        let event = match kind {
            "down" | "move" | "up" => {
                let point = point()?;
                if !point.x.is_finite() || !point.y.is_finite() {
                    return Err(at("\"x\" and \"y\" are needed".into()));
                }
                if !button_ok {
                    continue;
                }
                match kind {
                    "down" => Event::Down { point, mods: m },
                    "move" => Event::Move { point, mods: m },
                    _ => Event::Up { point, mods: m },
                }
            }
            "key" => Event::Key {
                key: e
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| at("no \"key\"".into()))?
                    .to_owned(),
                mods: m,
            },
            "select" => Event::Select {
                ids: e
                    .get("ids")
                    .and_then(Value::as_array)
                    .ok_or_else(|| at("no \"ids\"".into()))?
                    .iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect(),
            },
            other => return Err(at(format!("unknown type {other:?}"))),
        };
        events.push(event);
    }
    Ok(Script {
        scale: number(&vp, "scale", 1.0)?,
        dx: number(&vp, "dx", 0.0)?,
        dy: number(&vp, "dy", 0.0)?,
        grid: v.get("grid").and_then(Value::as_bool).unwrap_or(true),
        events,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_script_format() {
        let s = parse(
            r#"{"viewport": {"scale": 2, "dx": 5, "dy": -3}, "grid": false, "events": [
                {"type": "down", "x": 1, "y": 2, "button": "left", "mods": ["shift", "meta"]},
                {"type": "key", "key": "Delete"},
                {"type": "select", "ids": ["a", "b"]}]}"#,
        )
        .unwrap();
        assert_eq!((s.scale, s.dx, s.dy, s.grid), (2.0, 5.0, -3.0, false));
        assert_eq!(
            s.events[0],
            Event::Down {
                point: Point::new(1.0, 2.0),
                mods: Mods {
                    shift: true,
                    alt: false,
                    ctrl: true
                }
            }
        );
        assert_eq!(s.events.len(), 3);
        assert!(parse(r#"{"events": [{"type": "jump"}]}"#).is_err());
    }
}
