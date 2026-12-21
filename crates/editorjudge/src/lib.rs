//! The scripted sync server of the editor judge (docs/specs/12-evals.md, EV-31,
//! C12), written from docs/specs/08-collaboration-and-server.md alone. See
//! README.md for how the browser runner (`browser/judge.mjs`) uses it.

pub mod http;
pub mod reference;
pub mod server;
pub mod ws;
