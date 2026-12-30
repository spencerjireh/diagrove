//! The black-box judge for the Excalidraw import and export: rows X1, X3, X4 and X5 of
//! `docs/specs/12-evals.md`, judged against `docs/specs/07-excalidraw.md`,
//! "Contract (M6, first round): import" and "Contract (M6, third round): export". See
//! the crate's README.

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
pub mod xcheck;
pub mod xfault;
pub mod xgen;
pub mod xjudge;
pub mod xmodel;
pub mod xpage;
pub mod xpic;
pub mod xsuite;
pub mod xtrip;
