//! The editable document (docs/specs/03-document-model.md).
//!
//! A [`Replica`] is one participant's copy of a document. It stores the document in
//! a CRDT (Loro), applies typed [`Op`]s through one entry point, reports [`Change`]s
//! precise enough to repaint only what changed, undoes and redoes this
//! participant's own operations, and exchanges updates with other replicas so that
//! all of them converge on the same document.
//!
//! Readers (the scene builder, the exporter, a UI) use [`Replica::document`], the
//! same plain [`diagrove_model::Document`] the importer produces.
//!
//! ```
//! use diagrove_geom::{Point, Rect};
//! use diagrove_replica::{ElementInit, Op, Place, Replica};
//!
//! let mut replica = Replica::new(1);
//! replica
//!     .apply(Op::AddPage { key: Some("p".into()), name: "Page-1".into(), index: 0 })
//!     .unwrap();
//! replica
//!     .apply(Op::CreateElement {
//!         page: "p".into(),
//!         id: Some("a".into()),
//!         parent: "1".into(),
//!         place: Place::Top,
//!         init: Box::new(ElementInit::shape("rounded=1;", "A", Rect::new(0.0, 0.0, 120.0, 60.0))),
//!     })
//!     .unwrap();
//! replica
//!     .apply(Op::Move { page: "p".into(), id: "a".into(), to: Point::new(40.0, 40.0) })
//!     .unwrap();
//! replica.undo().unwrap();
//! let a = replica.page("p").unwrap().get("a").unwrap();
//! assert_eq!(a.geometry.as_ref().unwrap().x, 0.0);
//! ```

mod apply;
mod diff;
mod graph;
mod ops;
mod replica;
mod schema;
mod sync;

pub use ops::{Change, ElementInit, End, Fields, Flag, Op, OpError, PageKey, Place, StyleValue};
pub use replica::{migrate, LoadError, Replica, TransactError};
pub use schema::SCHEMA_VERSION;
pub use sync::{check_document, read_update, Checked, Limits, LiveDoc, Refusal, UpdateInfo};
