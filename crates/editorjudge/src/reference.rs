//! The reference page: a small client of the sync contract written for the
//! judge (`reference/`), served in place of the editor to show that every case
//! passes against a client that follows 08, and that each seeded fault
//! (`?fault=<name>`) fails at least one case.
//!
//! The page keeps its CRDT replica here, behind `/ref/`, so it needs no Loro build
//! of its own: these routes are a replica library over HTTP (create, import, move
//! the element, version vector, updates since), not part of what is judged. The
//! frames the page sends and receives are its own.

use std::collections::HashMap;

use diagrove_geom::Point;
use diagrove_replica::{Op, Replica};
use loro::{LoroDoc, VersionVector};
use serde_json::{json, Value};

use crate::http::{Request, Response};
use crate::server::{b64, unb64, ELEMENT};

pub const PAGE: &str = include_str!("../reference/index.html");
pub const SCRIPT: &str = include_str!("../reference/reference.js");

pub fn route(
    refs: &mut HashMap<u64, Replica>,
    page: &str,
    rest: &str,
    request: &Request,
) -> Response {
    let body = request.json();
    let bytes = |name: &str| body.get(name).and_then(Value::as_str).and_then(unb64);
    if rest == "new" {
        let Some(peer) = body
            .get("peer")
            .and_then(Value::as_str)
            .and_then(|p| p.parse::<u64>().ok())
        else {
            return Response::error(400, "invalid");
        };
        let id = refs.keys().max().copied().unwrap_or(0) + 1;
        refs.insert(id, Replica::new(peer));
        return Response::json(200, &json!({"id": id}));
    }
    let (id, action) = rest.split_once('/').unwrap_or((rest, ""));
    let Some(id) = id.parse::<u64>().ok() else {
        return Response::error(404, "not_found");
    };
    if action == "drop" {
        refs.remove(&id);
        return Response::json(200, &json!({}));
    }
    let Some(replica) = refs.get_mut(&id) else {
        return Response::error(404, "not_found");
    };
    match action {
        "import" => match bytes("bytes").map(|b| replica.import(&b)) {
            Some(Ok(_)) => Response::json(200, &json!({})),
            _ => Response::error(400, "invalid"),
        },
        "version" => Response::json(200, &json!({"vv": b64(&replica.version())})),
        "since" => {
            let Some(vv) = bytes("vv") else {
                return Response::error(400, "invalid");
            };
            match replica.updates_since(&vv) {
                Ok(update) => {
                    let empty = LoroDoc::decode_import_blob_meta(&update, false)
                        .map(|m| m.change_num == 0)
                        .unwrap_or(true);
                    Response::json(200, &json!({"bytes": b64(&update), "empty": empty}))
                }
                Err(_) => Response::error(400, "invalid"),
            }
        }
        "move" => {
            let dx = body.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
            let key = replica.page_keys().next().unwrap_or(page).to_owned();
            let Some(g) = replica
                .page(&key)
                .and_then(|p| p.get(ELEMENT))
                .and_then(|e| e.geometry.clone())
            else {
                return Response::error(400, "invalid");
            };
            let op = Op::Move {
                page: key,
                id: ELEMENT.into(),
                to: Point {
                    x: g.x + dx,
                    y: g.y,
                },
            };
            match replica.apply(op) {
                Ok(_) => {
                    let updates: Vec<String> =
                        replica.take_updates().iter().map(|u| b64(u)).collect();
                    Response::json(200, &json!({"updates": updates, "x": g.x + dx}))
                }
                Err(e) => Response::error(400, &e.to_string()),
            }
        }
        "includes" => {
            // Whether this replica has seen everything in `vv` (for the page's own
            // bookkeeping of what the server already has).
            let mine = VersionVector::decode(&replica.version()).unwrap_or_default();
            let Some(other) = bytes("vv").and_then(|b| VersionVector::decode(&b).ok()) else {
                return Response::error(400, "invalid");
            };
            Response::json(200, &json!({"includes": mine.includes_vv(&other)}))
        }
        _ => Response::error(404, "not_found"),
    }
}
