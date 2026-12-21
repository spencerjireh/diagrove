//! The black-box protocol judge for real-time sync (docs/specs/12-evals.md,
//! "Collaborative editor with server", EV-19, C1 to C11). It drives a server
//! over HTTP and the sync WebSocket only, with its own clients, written from
//! docs/specs/08-collaboration-and-server.md, and proves itself on a reference
//! stub with seeded faults. It never reads the server's code.

pub mod client;
pub mod control;
pub mod gen;
pub mod judge;
pub mod proto;
pub mod report;
pub mod rng;
pub mod seeded;
pub mod setup;
pub mod stub;
pub mod ws;
