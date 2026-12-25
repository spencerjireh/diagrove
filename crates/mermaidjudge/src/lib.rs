//! The black-box judge for Mermaid support: rows M1 to M4 of docs/specs/12-evals.md
//! ("Mermaid"), written from docs/specs/06-mermaid.md ("Contract (M5, first round)"
//! and "Contract (M5, second round): live blocks") alone. See the README beside this
//! crate.

pub mod cells;
pub mod corpus;
pub mod drawn;
pub mod drive;
pub mod graph;
pub mod judge;
pub mod report;
pub mod seeded;
pub mod structure;
pub mod stub;
