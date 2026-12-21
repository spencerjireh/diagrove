//! The sync client against the scripted stand-in server (`live::standin`), in
//! memory: no network. Time is driven by the tests.

use super::protocol::{self, close};
use super::standin::{error, Out, StandIn, DOC, SAMPLE};
use super::*;
use crate::account::api::{Method, Role};
use crate::account::Opened;
use crate::editor::Command;
use crate::shell::Shell;

/// One editor tab: the shell (editor, account, live) of a signed-in user or an
/// anonymous view-link reader.
struct Client {
    shell: Shell,
    user: Option<String>,
    /// The socket: its serial on the client and its connection on the server.
    socket: Option<(u64, u64)>,
    opens: Vec<f64>,
}

struct World {
    server: StandIn,
    clients: Vec<Client>,
    now: f64,
}

impl World {
    fn new() -> Self {
        World {
            server: StandIn::new(),
            clients: Vec::new(),
            now: 1_000.0,
        }
    }

    /// A tab that opened document d1 from its `.drawio` text, as the account code
    /// does, and started live editing.
    fn open(&mut self, user: Option<&str>, link: bool) -> usize {
        let mut shell = Shell::new();
        shell.live = Live::with_seed(42 + self.clients.len() as u64);
        let role = user
            .and_then(|u| self.server.roles.get(u))
            .map_or(Role::Viewer, |r| Role::parse(r));
        shell.account.opened = Some(Opened {
            id: if link { String::new() } else { DOC.into() },
            title: "Plan".into(),
            role: if link { Role::Viewer } else { role },
            version: "3".into(),
            link: link.then(|| "L1".to_owned()),
        });
        shell.editor.apply(Command::Open {
            name: "Plan".into(),
            bytes: SAMPLE.as_bytes().to_vec(),
        });
        shell.editor.set_canvas_size(800.0, 600.0);
        let target = if link {
            Target::Link("L1".into())
        } else {
            Target::Document(DOC.into())
        };
        let can_edit = !link && role.can_edit();
        shell.live.start(target, can_edit);
        shell.live.csrf = Some("csrf-token".into());
        self.clients.push(Client {
            shell,
            user: user.map(str::to_owned),
            socket: None,
            opens: Vec::new(),
        });
        let i = self.clients.len() - 1;
        self.sync_read_only(i);
        i
    }

    fn sync_read_only(&mut self, i: usize) {
        let now = self.now;
        let shell = &mut self.clients[i].shell;
        if let Some(ro) = shell.live.read_only(now) {
            if shell.editor.is_read_only() != ro {
                shell.editor.apply(Command::SetReadOnly(ro));
            }
        }
    }

    /// Runs everyone until nothing moves.
    fn pump(&mut self) {
        for _ in 0..200 {
            let mut moved = false;
            for i in 0..self.clients.len() {
                moved |= self.step_client(i);
            }
            self.server.process();
            moved |= self.deliver();
            if !moved {
                return;
            }
        }
        panic!("the exchange did not settle");
    }

    fn step_client(&mut self, i: usize) -> bool {
        let now = self.now;
        let mut moved = false;
        {
            let c = &mut self.clients[i];
            c.shell.live.tick(&mut c.shell.editor, now);
        }
        self.sync_read_only(i);
        let ops = self.clients[i].shell.live.take_socket_ops();
        for op in ops {
            moved = true;
            match op {
                SocketOp::Open { serial, path } => {
                    self.clients[i].opens.push(now);
                    if let Some((_, conn)) = self.clients[i].socket.take() {
                        self.server.gone(conn);
                    }
                    let expected = if self.clients[i]
                        .shell
                        .account
                        .opened
                        .as_ref()
                        .unwrap()
                        .link
                        .is_some()
                    {
                        "/api/links/L1/sync"
                    } else {
                        "/api/documents/d1/sync"
                    };
                    assert_eq!(path, expected);
                    if self.server.down || self.server.refuse.is_some() {
                        let c = &mut self.clients[i];
                        c.shell.live.socket_closed(
                            &mut c.shell.editor,
                            serial,
                            close::ABNORMAL,
                            now,
                        );
                        continue;
                    }
                    let user = self.clients[i].user.clone();
                    let conn = self.server.accept(i, user);
                    let c = &mut self.clients[i];
                    c.socket = Some((serial, conn));
                    c.shell.live.socket_opened(&c.shell.editor, serial, now);
                }
                SocketOp::Text { serial, text } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            if let Some(c) = self.server.conns.get_mut(&conn) {
                                c.inbox.push_back(Ok(text));
                            }
                        }
                    }
                }
                SocketOp::Binary { serial, bytes } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            if let Some(c) = self.server.conns.get_mut(&conn) {
                                c.inbox.push_back(Err(bytes));
                            }
                        }
                    }
                }
                SocketOp::Close { serial, .. } => {
                    if let Some((s, conn)) = self.clients[i].socket {
                        if s == serial {
                            self.clients[i].socket = None;
                            self.server.gone(conn);
                        }
                    }
                }
            }
        }
        let requests = self.clients[i].shell.live.take_requests();
        for (id, request) in requests {
            moved = true;
            let user = self.clients[i].user.clone();
            let response = self.server.http(user.as_deref(), &request);
            let c = &mut self.clients[i];
            c.shell.live.receive(&mut c.shell.editor, id, response, now);
        }
        self.sync_read_only(i);
        moved
    }

    fn deliver(&mut self) -> bool {
        let now = self.now;
        let mut moved = false;
        let mut ids: Vec<u64> = self.server.conns.keys().copied().collect();
        ids.sort_unstable();
        for conn in ids {
            let (client, out) = {
                let c = self.server.conns.get_mut(&conn).unwrap();
                (c.client, std::mem::take(&mut c.out))
            };
            for o in out {
                moved = true;
                let Some((serial, _)) = self.clients[client].socket.filter(|(_, k)| *k == conn)
                else {
                    continue;
                };
                let c = &mut self.clients[client];
                match o {
                    Out::Text(t) => c
                        .shell
                        .live
                        .socket_text(&mut c.shell.editor, serial, &t, now),
                    Out::Binary(b) => {
                        c.shell
                            .live
                            .socket_binary(&mut c.shell.editor, serial, &b, now)
                    }
                    Out::Close(code) => {
                        c.socket = None;
                        c.shell
                            .live
                            .socket_closed(&mut c.shell.editor, serial, code, now);
                        self.server.gone(conn);
                        break;
                    }
                }
            }
        }
        moved
    }

    fn advance(&mut self, ms: f64) {
        self.now += ms;
        self.pump();
    }

    fn shell(&mut self, i: usize) -> &mut Shell {
        &mut self.clients[i].shell
    }

    /// Moves element `id` by `dx` with an arrow-key nudge.
    fn nudge(&mut self, i: usize, id: &str, dx: f64) {
        self.now += 1_000.0; // separate undo steps
        let now = self.now;
        let editor = &mut self.clients[i].shell.editor;
        editor.apply(Command::SelectElements(vec![id.into()]));
        editor.apply(Command::Nudge {
            dx,
            dy: 0.0,
            now_ms: now,
        });
    }

    fn x(&mut self, i: usize, id: &str) -> f64 {
        x_of(
            self.clients[i]
                .shell
                .editor
                .page()
                .unwrap()
                .get(id)
                .unwrap(),
        )
    }

    fn server_x(&self, id: &str) -> f64 {
        let key = self.server.doc.page_keys().next().unwrap().to_owned();
        x_of(self.server.doc.page(&key).unwrap().get(id).unwrap())
    }

    fn status(&self, i: usize) -> Option<Status> {
        self.clients[i].shell.live.status(self.now)
    }

    fn notice(&mut self, i: usize) -> String {
        self.clients[i]
            .shell
            .live
            .notice
            .take()
            .map(|(t, _)| t)
            .unwrap_or_default()
    }
}

fn x_of(e: &diagrove_model::Element) -> f64 {
    e.geometry.as_ref().unwrap().x
}

fn live(w: &mut World, i: usize) -> &mut Live {
    &mut w.clients[i].shell.live
}

// ---- the tests ----------------------------------------------------------------

#[test]
fn handshake_loads_the_servers_replica_and_becomes_editable() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    // Read-only from opening until the first welcome.
    assert!(w.shell(a).editor.is_read_only());
    assert_eq!(live(&mut w, a).phase(), Phase::Probing);
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    assert!(!w.shell(a).editor.is_read_only());
    let hello = &w.server.hellos[0];
    assert!(hello["vv"].is_null() && hello["peer"].is_null());
    assert_eq!(live(&mut w, a).peer(), Some(1000));
    assert_eq!(w.shell(a).editor.replica_peer(), Some(1000));
    assert_eq!(w.status(a), Some(Status::Saved));
    // The probe was a plain GET of the sync route.
    assert_eq!(w.server.requests[0].url, "/api/documents/d1/sync");
    assert_eq!(w.server.requests[0].method, Method::Get);
}

#[test]
fn local_edits_are_sent_acknowledged_and_saved() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(w.status(a), Some(Status::Saving(1)));
    assert!(w.shell(a).editor.is_dirty() || live(&mut w, a).unsaved() == 1);
    w.server.paused = false;
    w.pump();
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 50.0);
    assert_eq!(w.server.log_seq, 1);
}

#[test]
fn two_editors_see_each_others_edits_and_converge() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let b = w.open(Some("bob"), false);
    w.pump();
    w.nudge(a, "a", 10.0);
    w.nudge(b, "b", -20.0);
    w.pump();
    for i in [a, b] {
        assert_eq!(w.x(i, "a"), 50.0);
        assert_eq!(w.x(i, "b"), 280.0);
    }
    assert_eq!(w.server_x("b"), 280.0);
    // Undo is local: it undoes only bob's move, and that reaches ann.
    w.shell(b).editor.apply(Command::Undo);
    w.pump();
    assert_eq!(w.x(a, "b"), 300.0);
    assert_eq!(w.x(a, "a"), 50.0);
    assert_eq!(w.x(b, "a"), 50.0);
    // Remote changes are not echoed back.
    assert_eq!(w.status(a), Some(Status::Saved));
}

#[test]
fn lost_connection_grace_then_read_only_then_unsent_edits_are_sent() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Waiting);
    // Editable during the grace; the edit is kept in memory.
    assert!(!w.shell(a).editor.is_read_only());
    w.nudge(a, "a", 10.0);
    w.nudge(a, "b", 10.0);
    w.pump();
    assert_eq!(
        w.clients[a].shell.live.status_text(w.now).unwrap().0,
        "Reconnecting. 2 changes not saved"
    );
    assert_eq!(
        w.status(a),
        Some(Status::Reconnecting {
            unsaved: 2,
            read_only: false
        })
    );
    // 10 s after the loss: read-only, the edit still unsaved.
    w.advance(9_100.0);
    assert!(w.shell(a).editor.is_read_only());
    assert_eq!(
        w.status(a),
        Some(Status::Reconnecting {
            unsaved: 2,
            read_only: true
        })
    );
    assert_eq!(w.x(a, "a"), 50.0);
    let words = w.clients[a].shell.live.status_text(w.now).unwrap();
    assert_eq!(
        words,
        (
            "Reconnecting. 2 changes not saved (read-only until reconnected)".to_owned(),
            true
        )
    );
    w.server.down = false;
    w.advance(40_000.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    assert!(!w.shell(a).editor.is_read_only());
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 50.0);
    assert_eq!(w.server_x("b"), 310.0);
    assert_eq!(
        w.clients[a].shell.live.status_text(w.now).unwrap().0,
        "Saved"
    );
    // The reconnect presented the replica's vv and peer.
    let hello = w.server.hellos.last().unwrap();
    assert_eq!(hello["peer"], "1000");
    assert!(hello["vv"].is_string());
}

#[test]
fn reconnect_delays_follow_the_schedule_within_twenty_percent() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    for _ in 0..1_000 {
        w.advance(100.0);
    }
    let opens = &w.clients[a].opens;
    // The first reconnect is at once.
    let lost_at = opens[0];
    assert!(opens.len() >= 8, "{opens:?}");
    let mut previous = lost_at;
    let first = opens[1] - previous;
    assert!(first <= 100.0, "at once: {first}");
    previous = opens[1];
    for (n, base) in [1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0].iter().enumerate() {
        let delay = opens[n + 2] - previous;
        let base = base * 1000.0;
        assert!(
            delay >= base * 0.8 - 1.0 && delay <= base * 1.2 + 100.0,
            "delay {n}: {delay} for {base}"
        );
        previous = opens[n + 2];
    }
    // The schedule restarts after a welcome.
    w.server.down = false;
    w.advance(31_000.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    let count = w.clients[a].opens.len();
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    assert_eq!(
        w.clients[a].opens.len(),
        count + 1,
        "reconnects at once again"
    );
    w.advance(500.0);
    assert_eq!(
        w.clients[a].opens.len(),
        count + 1,
        "then waits about a second"
    );
}

#[test]
fn a_gap_nack_is_answered_with_a_resend() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.nack_next = true;
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.nudge(a, "a", 10.0);
    w.pump();
    w.server.paused = false;
    w.pump();
    // Frame 1 nacked; frame 2 depends on it and is nacked too; one resend
    // carries both and is acknowledged.
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server_x("a"), 60.0);
    assert_eq!(w.clients[a].shell.live.phase(), Phase::Open);
}

#[test]
fn a_lost_ack_is_settled_by_the_reconnect() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.drop_acks = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(live(&mut w, a).unsaved(), 1);
    w.server.drop_acks = false;
    w.server.drop_all();
    w.pump();
    w.advance(100.0);
    // The server already had the edit: nothing to resend, all saved.
    assert_eq!(w.status(a), Some(Status::Saved));
    assert_eq!(w.server.log_seq, 1);
}

#[test]
fn a_rejected_edit_resets_to_a_fresh_replica_with_a_notice() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let b = w.open(Some("bob"), false);
    w.pump();
    w.nudge(a, "b", 5.0);
    w.pump();
    w.notice(a);
    let old_peer = live(&mut w, a).peer().unwrap();
    w.server.reject_next = Some("V2: a size must not be negative".into());
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(live(&mut w, a).unsaved(), 2);
    w.server.paused = false;
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    // A fresh replica: a new peer, the refused edits gone and not replayed, no
    // undo history.
    let hello = w.server.hellos.last().unwrap().clone();
    assert!(hello["vv"].is_null() && hello["peer"].is_null());
    assert_ne!(live(&mut w, a).peer(), Some(old_peer));
    assert!(w.server.peers[&old_peer].1, "the old peer is retired");
    assert_eq!(w.x(a, "a"), 40.0);
    assert_eq!(w.x(a, "b"), 305.0);
    assert!(!w.shell(a).editor.can_undo());
    assert!(!w.shell(a).editor.is_read_only());
    let notice = w.notice(a);
    assert!(
        notice.contains("refused an edit (V2: a size must not be negative)"),
        "{notice}"
    );
    assert!(
        notice.contains("2 unsaved changes were discarded"),
        "{notice}"
    );
    assert_eq!(w.server_x("a"), 40.0);
    assert_eq!(w.x(b, "a"), 40.0);
    // Editing works again under the new peer.
    w.nudge(a, "a", 1.0);
    w.pump();
    assert_eq!(w.server_x("a"), 41.0);
    assert_eq!(w.x(b, "a"), 41.0);
}

#[test]
fn a_history_trim_resets_on_reconnect() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.trimmed = true;
    w.server.drop_all();
    w.pump();
    w.advance(100.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
    let notice = w.notice(a);
    assert_eq!(notice, "The document was reloaded from the server.");
    assert!(w.server.hellos.last().unwrap()["vv"].is_null());
}

#[test]
fn role_changes_mid_session() {
    let mut w = World::new();
    let b = w.open(Some("bob"), false);
    w.pump();
    assert!(!w.shell(b).editor.is_read_only());
    w.server.set_role("bob", "viewer");
    w.pump();
    assert!(w.shell(b).editor.is_read_only());
    assert_eq!(live(&mut w, b).role, Role::Viewer);
    assert_eq!(w.notice(b), "You can now only view this document.");
    // A drag or a nudge does nothing while read-only.
    w.nudge(b, "a", 10.0);
    w.pump();
    assert_eq!(w.x(b, "a"), 40.0);
    w.server.set_role("bob", "editor");
    w.pump();
    assert!(!w.shell(b).editor.is_read_only());
    assert_eq!(w.notice(b), "You can edit this document again.");
    w.nudge(b, "a", 10.0);
    w.pump();
    assert_eq!(w.server_x("a"), 50.0);
    // Access removed: stopped, read-only, no reconnect.
    w.server.close_user("bob", close::NOT_FOUND);
    w.pump();
    let opens = w.clients[b].opens.len();
    w.advance(60_000.0);
    assert_eq!(w.clients[b].opens.len(), opens);
    assert_eq!(live(&mut w, b).phase(), Phase::Stopped);
    assert!(w.shell(b).editor.is_read_only());
    assert_eq!(w.notice(b), "Your access to this document was removed.");
}

#[test]
fn closes_that_do_not_reconnect() {
    for (code, words, sign_in) in [
        (close::UNAUTHENTICATED, "Your session ended", true),
        (close::DISABLED, "This account is disabled.", false),
        (close::TOO_LARGE, "too large", false),
        (close::PROTOCOL, "Reload the page", false),
        (close::INVALID, "Reload the page", false),
    ] {
        let mut w = World::new();
        let a = w.open(Some("ann"), false);
        w.pump();
        w.server.close_user("ann", code);
        w.pump();
        w.advance(60_000.0);
        assert_eq!(w.clients[a].opens.len(), 1, "{code}");
        assert!(w.shell(a).editor.is_read_only());
        assert!(w.notice(a).contains(words), "{code}");
        assert_eq!(live(&mut w, a).sign_in, sign_in);
        // Ctrl+S repeats the reason, never a PUT.
        w.shell(a).save();
        assert!(w.shell(a).account.take_requests().is_empty());
    }
}

#[test]
fn busy_and_rate_limited_wait_at_least_five_seconds() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.close_user("ann", close::BUSY);
    w.pump();
    w.advance(4_000.0);
    assert_eq!(w.clients[a].opens.len(), 1);
    w.advance(1_100.0);
    assert_eq!(w.clients[a].opens.len(), 2);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn a_refused_upgrade_is_explained_by_the_meta_route() {
    // 404: access lost, stop.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.refuse = Some(error(404, "not_found"));
    w.server.drop_all();
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Stopped);
    assert!(w
        .server
        .requests
        .iter()
        .any(|r| r.url == "/api/documents/d1/meta"));
    // 401: sign in again.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.server.refuse = Some(error(401, "unauthenticated"));
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Stopped);
    assert!(live(&mut w, a).sign_in);
    // 429: wait Retry-After, at least 5 s, then connect.
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.server.refuse = Some(error(429, "rate_limited").with_header("Retry-After", "7"));
    w.pump();
    w.server.refuse = None;
    w.advance(6_500.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Waiting);
    w.advance(600.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn keepalive_pings_after_twenty_seconds_and_gives_up_after_forty_five() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.server.paused = true;
    w.advance(20_100.0);
    let conn = w.clients[a].socket.unwrap().1;
    let ping = w.server.conns[&conn]
        .inbox
        .iter()
        .any(|f| matches!(f, Ok(t) if t.contains("\"ping\"")));
    assert!(ping, "ping sent");
    w.advance(25_000.0);
    // Lost: closed with 4408 and reconnecting (the server is paused, not down).
    assert!(w.clients[a].opens.len() >= 2);
    w.server.paused = false;
    w.advance(100.0);
    assert_eq!(live(&mut w, a).phase(), Phase::Open);
}

#[test]
fn ctrl_s_on_a_live_document_waits_for_acks_and_sends_no_put() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.shell(a).save();
    assert_eq!(w.notice(a), "Saved.");
    w.server.paused = true;
    w.nudge(a, "a", 10.0);
    w.pump();
    w.shell(a).save();
    assert_eq!(w.notice(a), "");
    assert!(w.shell(a).account.take_requests().is_empty(), "no PUT");
    w.server.paused = false;
    w.pump();
    assert_eq!(w.notice(a), "Saved.");
    // While disconnected it says when it will be saved.
    w.server.down = true;
    w.server.drop_all();
    w.pump();
    w.nudge(a, "a", 10.0);
    w.pump();
    w.shell(a).save();
    assert!(w.notice(a).starts_with("Not connected."));
    w.server.down = false;
    w.advance(2_000.0);
    assert_eq!(w.notice(a), "Saved.");
}

#[test]
fn a_server_without_sync_keeps_put_saves() {
    let mut w = World::new();
    w.server.sync_route = false;
    let a = w.open(Some("ann"), false);
    w.pump();
    assert_eq!(live(&mut w, a).phase(), Phase::Http);
    assert!(!live(&mut w, a).is_live());
    assert!(!w.shell(a).editor.is_read_only());
    assert!(w.clients[a].opens.is_empty());
    w.nudge(a, "a", 10.0);
    w.shell(a).save();
    let requests = w.shell(a).account.take_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1.method, Method::Put);
    // A viewer stays read-only.
    let mut w = World::new();
    w.server.sync_route = false;
    let c = w.open(Some("cat"), false);
    w.pump();
    assert!(w.shell(c).editor.is_read_only());
}

#[test]
fn a_view_link_is_live_read_only_and_anonymous() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    let r = w.open(None, true);
    w.pump();
    assert_eq!(live(&mut w, r).phase(), Phase::Open);
    assert!(w.shell(r).editor.is_read_only());
    assert_eq!(live(&mut w, r).peer(), None);
    assert!(!live(&mut w, r).history_available());
    // Not listed to others.
    assert!(live(&mut w, a).participants.is_empty());
    w.nudge(a, "a", 10.0);
    w.pump();
    assert_eq!(w.x(r, "a"), 50.0);
    assert_eq!(w.status(r), Some(Status::Saved));
}

#[test]
fn presence_participants_and_follow_mode() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    let b = w.open(Some("bob"), false);
    w.pump();
    assert_eq!(live(&mut w, a).participants.len(), 1);
    assert_eq!(live(&mut w, b).participants.len(), 1);
    let bob = live(&mut w, a).participants[0].session.clone();
    let page = w.shell(b).editor.current_page_key().unwrap();
    live(&mut w, b).set_presence(LocalPresence {
        page: Some(page.clone()),
        cursor: Some((100.0, 120.0)),
        selection: vec!["b".into()],
        viewport: Some([0.0, 0.0, 200.0, 150.0]),
    });
    w.advance(200.0);
    let p = live(&mut w, a).participants[0].presence.clone().unwrap();
    assert_eq!(p.cursor.unwrap().x, 100.0);
    assert_eq!(p.selection.unwrap().ids, vec!["b".to_owned()]);
    // Sent only when it changes.
    let conn = w.clients[b].socket.unwrap().1;
    w.server.paused = true;
    w.advance(500.0);
    assert!(w.server.conns[&conn].inbox.is_empty());
    w.server.paused = false;
    // Follow bob: ann's view shows bob's viewport.
    live(&mut w, a).follow(Some(bob.clone()));
    {
        let shell = &mut w.clients[a].shell;
        shell.live.apply_follow(&mut shell.editor);
    }
    let area = w.shell(a).editor.visible_area();
    assert!((area.x + area.width / 2.0 - 100.0).abs() < 1.0, "{area:?}");
    assert!(area.width >= 199.0 && area.height >= 149.0, "{area:?}");
    w.advance(200.0);
    let following = w
        .server
        .conns
        .values()
        .find(|c| c.user.as_deref() == Some("ann"))
        .unwrap()
        .presence["following"]
        .clone();
    assert_eq!(following, bob);
    // Bob leaves: following ends.
    w.shell(b).live.stop();
    w.pump();
    assert!(live(&mut w, a).participants.is_empty());
    assert_eq!(live(&mut w, a).following, None);
}

#[test]
fn version_history_lists_names_and_restores() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.nudge(a, "a", 30.0);
    w.pump();
    assert!(live(&mut w, a).history_available());
    live(&mut w, a).open_history();
    w.pump();
    assert_eq!(live(&mut w, a).history.versions.len(), 3);
    assert_eq!(
        w.server.requests.last().unwrap().url,
        "/api/documents/d1/versions?limit=50"
    );
    live(&mut w, a).name_version("  Before review ");
    w.pump();
    let post = w
        .server
        .requests
        .iter()
        .find(|r| r.method == Method::Post)
        .unwrap()
        .clone();
    assert_eq!(post.header_value("X-Diagrove-CSRF"), Some("csrf-token"));
    assert_eq!(post.body.as_deref(), Some(r#"{"name":"Before review"}"#));
    assert_eq!(
        live(&mut w, a).history.versions[0].name.as_deref(),
        Some("Before review")
    );
    live(&mut w, a).rename_version(2, None);
    w.pump();
    let patch = w
        .server
        .requests
        .iter()
        .find(|r| r.method == Method::Patch)
        .unwrap();
    assert_eq!(patch.url, "/api/documents/d1/versions/2");
    assert_eq!(patch.body.as_deref(), Some(r#"{"name":null}"#));
    // Restore: the content arrives over the socket.
    assert_eq!(w.x(a, "a"), 70.0);
    live(&mut w, a).restore_version(1);
    w.pump();
    assert_eq!(w.x(a, "a"), 40.0);
    assert_eq!(w.notice(a), "Restored version 1 as version 4.");
    assert_eq!(
        live(&mut w, a).history.versions[0].kind_words(),
        "Restored from 1"
    );
    // Older pages ask with `before`.
    live(&mut w, a).history.more = true;
    live(&mut w, a).load_history(true);
    w.pump();
    assert!(w.server.requests.last().unwrap().url.ends_with("&before=1"));
    // A viewer has no history.
    let c = w.open(Some("cat"), false);
    w.pump();
    assert!(!live(&mut w, c).history_available());
}

#[test]
fn stopping_closes_the_socket_normally() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    assert!(w.clients[a].socket.is_some());
    w.shell(a).live.stop();
    w.pump();
    assert!(w.clients[a].socket.is_none());
    assert!(w.server.conns.is_empty());
    assert_eq!(w.clients[a].shell.live.read_only(w.now), None);
}

#[test]
fn opening_a_local_file_ends_live_editing() {
    let mut w = World::new();
    let a = w.open(Some("ann"), false);
    w.pump();
    w.shell(a)
        .open_local("local.drawio".into(), SAMPLE.as_bytes().to_vec());
    w.pump();
    assert!(!live(&mut w, a).is_live());
    assert!(w.server.conns.is_empty());
    assert!(!w.shell(a).editor.is_read_only());
}

#[test]
fn frames_and_messages_round_trip() {
    let frame = protocol::update_frame(258, b"xyz");
    assert_eq!(frame[..5], [1, 0, 0, 1, 2]);
    assert_eq!(
        protocol::read_client_update(&frame),
        Some((258, &b"xyz"[..]))
    );
    let server = protocol::server_update_frame(1 << 40, b"q");
    assert_eq!(
        protocol::read_server_binary(&server),
        Some(protocol::ServerBinary::Update {
            log_seq: 1 << 40,
            bytes: b"q"
        })
    );
    assert_eq!(protocol::read_server_binary(&[1, 0, 0]), None);
    assert_eq!(protocol::read_server_binary(&[9, 1]), None);
    let hello: serde_json::Value = serde_json::from_str(&protocol::hello(
        Some(b"\x01\x02"),
        Some(u64::MAX - 1),
        "t/1",
    ))
    .unwrap();
    assert_eq!(hello["peer"], "18446744073709551614");
    assert_eq!(hello["vv"], "AQI=");
    let unknown = protocol::read_server_text(r#"{"type":"later","x":1}"#);
    assert_eq!(unknown, Some(ServerMessage::Unknown));
    // Unknown extra fields are ignored.
    let ack = protocol::read_server_text(r#"{"type":"ack","seq":3,"log_seq":null,"extra":true}"#);
    assert_eq!(
        ack,
        Some(ServerMessage::Ack {
            seq: 3,
            log_seq: None
        })
    );
}
