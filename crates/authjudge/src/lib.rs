//! The black-box judge for accounts and permissions (docs/specs/12-evals.md,
//! "Accounts and permissions", S1 to S6). It drives a server only through the
//! HTTP API contract of docs/specs/08-collaboration-and-server.md, runs its
//! own fake identity providers, and proves itself on a reference stub with
//! seeded faults. It never reads the server's code.

pub mod http;
pub mod idp;
pub mod judge;
pub mod jwt;
pub mod report;
pub mod seeded;
pub mod setup;
pub mod stub;
pub mod time;
pub mod zip;
