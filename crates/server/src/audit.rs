//! The append-only audit log (08, "Audit"). Rows never hold a token, cookie, code,
//! state value or secret: only ids, addresses, actions and short reasons.

use crate::auth::{Ctx, Principal};
use crate::AppState;
use diagrove_store::AuditEntry;
use serde_json::Value;

#[allow(clippy::too_many_arguments)]
pub async fn record(
    state: &AppState,
    actor_kind: &str,
    actor_id: Option<&str>,
    ip: Option<&str>,
    action: &str,
    target: Option<&str>,
    detail: Value,
) {
    let entry = AuditEntry {
        at: state.clock.now(),
        actor_kind,
        actor_id,
        ip,
        action,
        target,
        detail,
    };
    if let Err(e) = state.store.audit(entry).await {
        tracing::error!(error = %e, action, "audit write failed");
    }
}

/// An audit row for an action by a signed-in caller. A token's actions are recorded as
/// its user's, marked with the token id (09, "Tokens").
pub async fn by(
    state: &AppState,
    p: &Principal,
    ctx: &Ctx,
    action: &str,
    target: Option<&str>,
    mut detail: Value,
) {
    let ip = ctx.ip_string();
    let actor_id = match p.token() {
        Some(t) => {
            if let Value::Object(m) = &mut detail {
                m.insert("user".into(), Value::String(p.user.id.clone()));
                m.insert("agent".into(), Value::Bool(true));
            }
            t.id.clone()
        }
        None => p.user.id.clone(),
    };
    record(
        state,
        p.actor_kind(),
        Some(&actor_id),
        Some(&ip),
        action,
        target,
        detail,
    )
    .await;
}
