// The judge's reference client of the sync contract (docs/specs/08, "Sync protocol
// contract", "Presence"). It offers the part of the editor's check handle that the
// runner uses (window.diagrove.state() and command("select a")), moves the
// selected element with the arrow keys, and follows 08 on every message and close
// code. `?fault=<name>` removes one behaviour (the seeded faults of the README),
// so that the runner can show each of its checks fails when the behaviour is
// missing. Its CRDT replica lives in the scripted server's /ref/ routes.
"use strict";

const params = new URLSearchParams(location.search);
const docId = params.get("doc") || "d1";
const fault = params.get("fault") || "";
const F = (name) => fault === name;

const FATAL = { 4400: "The editor sent something the server could not read. Reload the page.",
  4401: "Your session ended. Sign in again to keep editing.",
  4403: "Your account is disabled.",
  4404: "Your access to this document was removed.",
  4413: "A change was too large for the server.",
  4426: "This editor is out of date. Reload the page." };
const BACKOFF = [0, 1, 2, 4, 8, 16, 30];

const st = {
  rid: null, peer: null, ws: null, welcomed: false, seq: 0,
  unacked: [], unsent: [], fatal: false, roleReadonly: false, graceExpired: false,
  graceTimer: null, retryTimer: null, attempt: 0, resetting: false, selected: null,
  notice: null, undo: 0, x: null, opened: false, grace: 10, lastPresence: 0,
  pendingPresence: null, presenceTimer: null,
};

async function ref(path, body) {
  const r = await fetch(`/ref/${path}`, { method: body ? "POST" : "GET",
    headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
  return r.json();
}
const b64 = (u8) => btoa(String.fromCharCode(...u8));
const unb64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

function pending() { return st.unacked.length + st.unsent.length; }
function editable() {
  if (F("edit-while-readonly")) return st.rid !== null && !st.fatal;
  return st.rid !== null && !st.fatal && !st.roleReadonly && !st.graceExpired;
}
function notice(text) { st.notice = text; render(); }
function render() {
  const dirty = F("saved-before-ack") ? st.unsent.length > 0 : pending() > 0;
  document.getElementById("status").textContent =
    `${dirty ? "Unsaved changes" : "Saved"}${editable() ? "" : " - read-only"} - x=${st.x}`;
  document.getElementById("notice").textContent = st.notice ?? "";
}

window.diagrove = {
  state: () => JSON.stringify({
    dirty: F("saved-before-ack") ? st.unsent.length > 0 : pending() > 0,
    can_undo: st.undo > 0,
    account: { server: "Present", signed_in: "judge@example.com", read_only: !editable(),
               notice: st.notice, busy: false,
               opened: st.opened ? { id: docId, role: "owner", version: "1", title: "Judge document" } : null },
  }),
  command: (line) => { if (line.startsWith("select ")) st.selected = line.slice(7).trim(); },
};

function sendUpdate(bytes) {
  st.seq += 1;
  const frame = new Uint8Array(5 + bytes.length);
  frame[0] = 1;
  new DataView(frame.buffer).setUint32(1, st.seq);
  frame.set(bytes, 5);
  st.ws.send(frame);
  st.unacked.push({ seq: st.seq, bytes });
}

async function edit(dx) {
  if (!editable() || st.selected !== "a") return;
  const r = await ref(`${st.rid}/move`, { dx });
  st.undo += 1;
  st.x = r.x;
  for (const u of r.updates) {
    const bytes = unb64(u);
    if (st.ws && st.welcomed && st.ws.readyState === 1 && !st.resetting) sendUpdate(bytes);
    else st.unsent.push(bytes);
  }
  render();
}

async function hello() {
  let vv = null, peer = null;
  if (st.rid !== null && !F("hello-keeps-vv-null")) {
    vv = (await ref(`${st.rid}/version`)).vv;
    peer = st.peer;
  }
  st.ws.send(JSON.stringify({ type: "hello", protocol: 1, vv, peer, client: "diagrove-judge-reference/1" }));
  if (F("send-before-welcome")) {
    st.ws.send(JSON.stringify({ type: "presence", cursor: { page: "p1", x: 0, y: 0 } }));
  }
}

function connect() {
  clearTimeout(st.retryTimer);
  const url = `${location.origin.replace(/^http/, "ws")}/api/documents/${docId}/sync`;
  const ws = F("no-subprotocol") ? new WebSocket(url) : new WebSocket(url, "diagrove-sync.1");
  ws.binaryType = "arraybuffer";
  st.ws = ws;
  st.welcomed = false;
  st.seq = F("seq-from-zero") ? -1 : 0;
  let opened = false;
  ws.onopen = () => { opened = true; hello(); };
  ws.onmessage = (e) => { queue = queue.then(() => message(ws, e.data)); };
  ws.onclose = (e) => { queue = queue.then(() => closed(ws, e.code, opened)); };
}
let queue = Promise.resolve();

async function message(ws, data) {
  if (ws !== st.ws) return;
  st.lastReceived = Date.now();
  if (typeof data === "string") {
    const m = JSON.parse(data);
    if (m.type === "welcome") return welcome(m);
    if (m.type === "ack") {
      st.unacked = st.unacked.filter((u) => u.seq !== m.seq);
      return render();
    }
    if (m.type === "nack") {
      st.unacked = st.unacked.filter((u) => u.seq !== m.seq);
      if (F("ignore-nack")) return render();
      const s = await ref(`${st.rid}/since`, { vv: m.vv });
      if (!s.empty) sendUpdate(unb64(s.bytes));
      return render();
    }
    if (m.type === "reject") {
      st.resetting = true;
      return;
    }
    if (m.type === "role") {
      if (F("role-ignored")) return;
      st.roleReadonly = m.readonly;
      notice(m.readonly ? "You can now only view this document." : "You can edit this document again.");
      return;
    }
    return;
  }
  const bytes = new Uint8Array(data);
  if (bytes[0] === 2) {
    await ref(`${st.rid}/import`, { bytes: b64(bytes.subarray(1)) });
    await afterSync();
  } else if (bytes[0] === 1 && !F("remote-ignored")) {
    await ref(`${st.rid}/import`, { bytes: b64(bytes.subarray(9)) });
  }
}

let welcomeVv = null;
async function welcome(m) {
  st.grace = m.limits?.grace_seconds ?? 10;
  if (m.schema > 1) {
    // A newer schema than this client reads: stop and ask for a reload (08).
    st.fatal = true;
    st.ws.close(1000);
    notice("This document needs a newer editor. Reload the page.");
    return;
  }
  if (st.rid === null) {
    const peer = F("wrong-peer") ? String(BigInt(m.peer) + 1n) : m.peer;
    st.rid = (await ref("new", { peer })).id;
    st.peer = m.peer;
  }
  st.roleReadonly = m.readonly;
  welcomeVv = m.vv;
  st.welcomed = true;
  st.attempt = 0;
  st.opened = true;
}

async function afterSync() {
  // Everything the server's vv lacks: unsent changes and any whose ack was lost.
  clearTimeout(st.graceTimer);
  st.graceTimer = null;
  const wasExpired = st.graceExpired;
  st.graceExpired = false;
  st.unacked = [];
  st.unsent = [];
  const s = await ref(`${st.rid}/since`, { vv: welcomeVv });
  if (!s.empty) sendUpdate(unb64(s.bytes));
  for (const bytes of st.replay ?? []) sendUpdate(bytes);
  st.replay = [];
  if (wasExpired || st.notice?.startsWith("Reconnecting")) notice(null);
  render();
}

async function closed(ws, code, opened) {
  if (ws !== st.ws || st.fatal) return;
  st.welcomed = false;
  for (const u of st.unacked) st.unsent.push(u.bytes);
  st.unacked = [];
  if (code === 4409) {
    // Reset: a fresh replica, refused and later changes dropped, never replayed.
    const keep = F("reset-replays") ? st.unsent : [];
    if (!F("reset-keeps-replica")) {
      if (st.rid !== null) await ref(`${st.rid}/drop`, {});
      st.rid = null;
      st.peer = null;
    }
    st.unsent = [];
    st.replay = keep;
    st.resetting = false;
    st.undo = 0;
    if (!F("no-reset-notice"))
      notice("An edit was refused by the server, and your changes since it were discarded. The document was reloaded.");
    return connect();
  }
  if (FATAL[code] && !F("reconnect-after-fatal")) {
    st.fatal = true;
    notice(FATAL[code]);
    return;
  }
  if (!opened && !F("no-meta-after-refusal")) {
    // A refused upgrade: the reason comes from the meta route (08).
    const r = await fetch(`/api/documents/${docId}/meta`).catch(() => null);
    if (r && [401, 403, 404].includes(r.status)) {
      st.fatal = true;
      notice(r.status === 401 ? FATAL[4401] : FATAL[4404]);
      return;
    }
  }
  startGrace();
  const base = F("no-backoff") ? 1 : BACKOFF[Math.min(st.attempt, BACKOFF.length - 1)];
  let delay = base * (1 + (Math.random() * 0.2 - 0.1));
  if (code === 4429 || code === 4503) delay = Math.max(delay, 5);
  st.attempt += 1;
  st.retryTimer = setTimeout(connect, delay * 1000);
}

function startGrace() {
  if (st.graceTimer || st.graceExpired) return;
  const expire = () => {
    st.graceTimer = null;
    if (F("grace-forever")) return;
    st.graceExpired = true;
    const n = pending();
    notice(F("no-unsaved-count") ? "Reconnecting to the server. Some changes are not saved yet."
      : `Reconnecting to the server. ${n} ${n === 1 ? "change is" : "changes are"} not saved yet.`);
  };
  if (F("no-grace")) return expire();
  st.graceTimer = setTimeout(expire, st.grace * 1000);
}

function presence(x, y) {
  if (!st.welcomed) return;
  const msg = { type: "presence", cursor: { page: "p1", x, y } };
  if (F("presence-unthrottled")) return st.ws.send(JSON.stringify(msg));
  st.pendingPresence = msg;
  const wait = 50 - (Date.now() - st.lastPresence);
  if (st.presenceTimer) return;
  st.presenceTimer = setTimeout(() => {
    st.presenceTimer = null;
    if (st.welcomed && st.pendingPresence) {
      st.ws.send(JSON.stringify(st.pendingPresence));
      st.lastPresence = Date.now();
      st.pendingPresence = null;
    }
  }, Math.max(0, wait));
}

document.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key === "s") {
    e.preventDefault();
    if (F("ctrl-s-puts"))
      fetch(`/api/documents/${docId}`, { method: "PUT", headers: { "if-match": '"1"', "x-diagrove-csrf": "judge-csrf" }, body: "" });
    return;
  }
  if (e.key === "ArrowRight") { e.preventDefault(); edit(e.shiftKey ? 10 : 1); }
  if (e.key === "ArrowLeft") { e.preventDefault(); edit(e.shiftKey ? -10 : -1); }
});
document.addEventListener("mousemove", (e) => presence(e.clientX, e.clientY));
window.addEventListener("beforeunload", (e) => {
  if (pending() > 0 && !F("no-unload-prompt")) { e.preventDefault(); e.returnValue = ""; }
});

// Keepalive (08 "Close codes"): a ping after 20 s with nothing received.
let pingId = 0;
setInterval(() => {
  if (st.welcomed && Date.now() - (st.lastReceived ?? 0) >= 20000 && Date.now() - (st.lastPing ?? 0) >= 20000) {
    st.lastPing = Date.now();
    st.ws.send(JSON.stringify({ type: "ping", id: ++pingId }));
  }
}, 1000);

render();
// A plain GET to the sync route first, as a client checking for sync may do; the
// judge must tell it apart from the upgrade (08 answers it 400 `invalid`).
fetch(`/api/documents/${docId}/sync`).catch(() => null).finally(connect);
