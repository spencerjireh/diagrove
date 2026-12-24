//! M1: the structure `--structure` prints equals what upstream Mermaid extracts from
//! the same source, in the contract's JSON form. The first difference is reported by
//! its path.

use crate::drive::Ran;
use crate::structure::Diagram;
use serde_json::Value;

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 80 {
        format!("{}...", s.chars().take(80).collect::<String>())
    } else {
        s
    }
}

/// The first place where `got` is not `expected`, as `path: what`.
pub fn first_difference(expected: &Value, got: &Value, path: &str) -> Option<String> {
    match (expected, got) {
        (Value::Object(e), Value::Object(g)) => {
            for (k, ev) in e {
                let at = format!("{path}.{k}");
                match g.get(k) {
                    Some(gv) => {
                        if let Some(d) = first_difference(ev, gv, &at) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{at}: missing; expected {}", short(ev))),
                }
            }
            g.keys()
                .find(|k| !e.contains_key(*k))
                .map(|k| format!("{path}.{k}: not in the contract's form"))
        }
        (Value::Array(e), Value::Array(g)) => {
            for (i, ev) in e.iter().enumerate() {
                let at = format!("{path}[{i}]");
                match g.get(i) {
                    Some(gv) => {
                        if let Some(d) = first_difference(ev, gv, &at) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{at}: missing; expected {}", short(ev))),
                }
            }
            (g.len() > e.len())
                .then(|| format!("{path}[{}]: not expected: {}", e.len(), short(&g[e.len()])))
        }
        (e, g) if e == g => None,
        (e, g) => Some(format!(
            "{path}: {} where upstream has {}",
            short(g),
            short(e)
        )),
    }
}

pub fn check(expected: &Value, ran: &Ran) -> Result<(), String> {
    if ran.timed_out || ran.status != Some(0) {
        return Err(format!("--structure: {}", ran.describe()));
    }
    let got: Value = serde_json::from_slice(&ran.stdout)
        .map_err(|e| format!("standard output is not JSON: {e}"))?;
    if let Some(d) = first_difference(expected, &got, "$") {
        return Err(d);
    }
    serde_json::from_value::<Diagram>(got)
        .map(|_| ())
        .map_err(|e| format!("not the contract's form: {e}"))
}
