//! Parity measurement (docs/specs/11-testing-and-parity.md): compares Diagrove's
//! renders with reference renders from draw.io and writes a report.

pub mod census;
pub mod corpus;
pub mod diff;
pub mod edits;
pub mod gallery;
pub mod interact;
pub mod known;
pub mod report;
pub mod roundtrip;
pub mod scorecard;
pub mod strict;

pub use diff::{diff, DiffOptions, DiffResult};
pub use report::{
    reference_path, run, run_pages, run_pages_with, CaseResult, Cause, PageRender, Rendered,
    Report, Status,
};
pub use strict::{strict_diff, StrictOptions, StrictResult, TextMask, TextRegion};
