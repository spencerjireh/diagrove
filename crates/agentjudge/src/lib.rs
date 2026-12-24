//! The black-box judge for the agent API (docs/specs/12-evals.md, "Agent
//! API", rows A2 and A3). It drives a server over HTTP, the MCP endpoint and
//! the sync WebSocket only, and judges what comes back against
//! docs/specs/09-agent-api.md ("Agent API contract (M4)") and the parts of
//! docs/specs/08-collaboration-and-server.md that contract leans on. It
//! proves itself on a reference stub with seeded faults and never reads the
//! server's code.

pub mod judge;
pub mod report;
pub mod seeded;
pub mod setup;
pub mod stub;
