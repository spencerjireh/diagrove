//! The JSON Schema of a batch's operations: the schema `diagrove ops-schema` prints
//! (03 "JSON form", generated from the operation types), extended with `Layout`
//! (09 "Batch").

use diagrove_layout::Layout;
use diagrove_replica::Op;
use serde_json::{json, Value};

/// A schema (draft 2020-12) for an array of operations, `Layout` included.
pub fn ops_schema() -> Value {
    let mut schema =
        serde_json::to_value(schemars::schema_for!(Vec<Op>)).expect("a schema is plain JSON");
    let mut layout =
        serde_json::to_value(schemars::schema_for!(Layout)).expect("a schema is plain JSON");
    let layout_defs = layout
        .as_object_mut()
        .and_then(|o| o.remove("$defs"))
        .unwrap_or_else(|| json!({}));
    if let Some(o) = layout.as_object_mut() {
        o.remove("$schema");
        o.remove("title");
    }
    let defs = schema["$defs"]
        .as_object_mut()
        .expect("the operations schema has definitions");
    if let Value::Object(more) = layout_defs {
        for (k, v) in more {
            defs.entry(k).or_insert(v);
        }
    }
    defs.insert("Layout".into(), layout);
    let variants = defs
        .get_mut("Op")
        .and_then(|op| op.get_mut("oneOf"))
        .and_then(Value::as_array_mut)
        .expect("Op is a choice of operations");
    variants.push(json!({
        "description": "Arranges shapes and reroutes the edges among them.",
        "type": "object",
        "properties": {"Layout": {"$ref": "#/$defs/Layout"}},
        "required": ["Layout"],
        "additionalProperties": false,
    }));
    schema
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_lists_every_operation_and_layout() {
        let s = ops_schema();
        assert_eq!(s["type"], "array");
        assert_eq!(s["items"]["$ref"], "#/$defs/Op");
        let names: Vec<String> = s["$defs"]["Op"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|v| v["required"].as_array().cloned().unwrap_or_default())
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        for name in [
            "CreateElement",
            "Move",
            "SetPageSettings",
            "Detach",
            "Layout",
        ] {
            assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
        }
        assert_eq!(names.len(), 27, "{names:?}");
        let layout = &s["$defs"]["Layout"];
        assert!(layout["properties"]["algorithm"].is_object());
        // Every reference resolves.
        let text = s.to_string();
        for part in text.split("#/$defs/").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(s["$defs"][name].is_object(), "{name} is defined");
        }
    }
}
