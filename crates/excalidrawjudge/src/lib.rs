//! The black-box judge for the Excalidraw import: rows X1 and X3 of
//! `docs/specs/12-evals.md`, judged against `docs/specs/07-excalidraw.md`,
//! "Contract (M6, first round): import". See the crate's README.

pub mod check;
pub mod drive;
pub mod emit;
pub mod fault;
pub mod forms;
pub mod gen;
pub mod hand;
pub mod input;
pub mod judge;
pub mod model;
pub mod num;
pub mod report;
pub mod seeded;
pub mod standin;
pub mod suite;
