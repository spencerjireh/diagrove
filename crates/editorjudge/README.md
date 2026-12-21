# diagrove-editorjudge: EV-31, the editor judge

The collaboration-stage editor judge of `docs/specs/12-evals.md` (EV-31, row C12):
it drives a built editor in headless Chromium against a scripted sync server and
checks what the editor does on each message and close code of
`docs/specs/08-collaboration-and-server.md` ("Sync protocol contract", "Presence",
"Version history"). Written from 08, 10-ui and 12-evals alone (D18): it does not read
the editor's sources (`crates/app/src`) or the real server.

Three parts:

- `src/`: the scripted server (`diagrove-editorjudge`), in Rust on `std::net`. It
  serves the built editor, the HTTP routes the editor needs for one document (`d1`,
  signed in by a fixed session cookie), the sync WebSocket of 08 with real Loro
  updates through `diagrove-replica`, and control routes under `/judge/` with which
  the runner scripts each case and reads a log of every upgrade, frame and answer.
- `browser/judge.mjs`: the runner and the cases.
- `reference/`: the judge's reference client, a small page that follows 08, with
  seeded faults. Its replica sits behind the server's `/ref/` routes, a replica
  library over HTTP that is not part of what is judged.

## Running it

Needs Node 20 or later, `playwright-core` and a Chromium (Playwright's own, or
`CHROMIUM=/path/to/chromium`).

```bash
scripts/build-app.sh
```

```bash
PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core node crates/editorjudge/browser/judge.mjs --editor dist-editor
```

`--editor` takes any built editor directory (one with `index.html`), so an older or
newer build can be judged the same way. `--renderer webgl2` forces WebGL2 as the other
browser tests do. `--only grace,backoff` runs some cases; `--long` adds the 20 s
keepalive case. The runner builds and starts the server itself on a free port and
writes `target/editorjudge/<renderer>/report.json`. Exit status 0 when every judged
case passes.

The seeded-fault proof (as `crates/authjudge` does for EV-30):

```bash
PLAYWRIGHT_CORE=/path/to/node_modules/playwright-core node crates/editorjudge/browser/judge.mjs --all-faults
```

It runs every case against the reference client (all must pass), then against the
reference with each seeded fault (`--jobs 4` at a time, stopping at the first
failure); each fault must fail at least one case. `--reference --fault NAME` runs one.

The server's own tests: `cargo test -p diagrove-editorjudge`.

## What the editor must provide

The runner uses only what the editor's browser checks already use:

- `?doc=d1` opens the server document on load, with the `diagrove_session` cookie
  set (the stub answers `/api/me` for it).
- `window.diagrove.state()`: JSON with `dirty` (the status bar's "Unsaved changes";
  false is "Saved"), `can_undo`, and notices: every string under a key whose name
  contains `notice`, anywhere in the state (`account.notice` today).
- `window.diagrove.command("select a")`, a click at (640, 700) to focus the canvas,
  then ArrowRight moves the element by 1 (10-ui); presses 600 ms apart.

## Cases

Each case opens a fresh page against a fresh server state (element `a` at x = 80);
the runner reads the element's position from the server to see what the editor sent.

| Case | Checks | Source |
|---|---|---|
| upgrade-and-hello | the first WebSocket upgrade offers `diagrove-sync.1`, sends the page's `Origin`, the right path; first frame `hello` with protocol 1, `vv` and `peer` null, `client` at most 100 characters. A plain request to the sync route before it (a client checking for sync) is answered 400, logged as a probe and not judged | 08 Route and authentication; Handshake 1 |
| updates-under-peer | `seq` 1 then +1; Loro updates, never a snapshot; every change under the peer from `welcome` | 08 Frames, Peers, Updates |
| remote-edit | an edit after a remote move, and after a restore made elsewhere, starts from it | 08 Updates (broadcast); Version history, Restore |
| saved-after-acks | unsaved while an ack is held, saved within 2 s of it | 08 Reconnect ("Saved"); 10-ui status bar |
| nack | a `nack` `gap` answered with what the server lacks, then acked | 08 Updates, acks and nacks |
| role | no update after `role` viewer; edits again after `role` editor | 08 Roles during a session; 10-ui Read-only |
| ctrl-s | no `PUT` and no download on a live document | TRACKER M3-24; 08 Whole-document saves |
| presence | shape of 08; at most 20 a second (if the editor sends any) | 08 Presence; 12-evals EV-31 |
| unload | leaving with an unacknowledged update asks; with none, does not | 08 Reconnect and grace |
| refused-upgrade | after a refused upgrade, `GET .../meta` | 08 Route and authentication |
| reset | after `reject` and 4409: reconnects at once with `vv` and `peer` null, a notice, the refused and later changes never sent again, the next edit from the server's state | 08 Updates (reject), Close codes, Reconnect, Peers; A15 |
| close-4401, -4403, -4404, -4413, -4426 | no reconnect, a notice (with "sign in", "access", "reload" where 08 gives the words), edits refused | 08 Close codes; Reconnect |
| newer-schema | `welcome` with schema 2: asks to reload, sends nothing | 08 Handshake 2 |
| grace | editable 3 s after a drop; after 10 s a notice with the count of unsaved changes and edits refused; on `welcome` the reconnect hello carries `vv` and `peer`, nothing before `welcome`, the grace edits sent and the refused one not; editable again | 08 Reconnect and grace (A3, A11); Handshake 1, 4 |
| backoff | at once, then 1, 2, 4, 8 s within 20 percent (plus 250 ms); restart after `welcome`; at least 5 s after 4503 | 08 Reconnect; Close codes |
| keepalive (`--long`) | a `ping` after 20 s with nothing received | 08 Close codes, keepalive |

## Not judged

08 and 10-ui do not decide these closely enough to judge without guessing; the
runner lists them in every report:

- Others' cursors, selections and labels drawn from `presence`, `join`, `leave`;
  follow mode; agents shown apart from people (10-ui "Collaboration" names them, but
  no editor state to read them from is specified, and the judge cannot read the
  canvas).
- The history panel: listing, naming and restoring from the editor (10-ui has no
  history panel section yet). A restore made elsewhere reaching the editor is judged.
- What Ctrl+S shows on a live document (only that no `PUT` is sent is judged).
- Notice wording beyond the words 08 gives; for 4403 and 4413 only that a notice
  appears.
- What the editor does after a refused upgrade whose meta answers 404.
- The backoff tail (16 s, then 30 s), and the 45 s silent-socket rule.

## Seeded faults

Each removes one behaviour from the reference client (`reference/reference.js`):
`no-subprotocol`, `hello-keeps-vv-null`, `send-before-welcome`,
`presence-unthrottled`, `wrong-peer`, `seq-from-zero`, `saved-before-ack`,
`ignore-nack`, `no-grace`, `grace-forever`, `no-unsaved-count`,
`edit-while-readonly`, `no-backoff`, `reset-replays`, `reset-keeps-replica`,
`no-reset-notice`, `role-ignored`, `reconnect-after-fatal`, `no-unload-prompt`,
`ctrl-s-puts`, `remote-ignored`, `no-meta-after-refusal`.

## What this cannot detect

- Mistakes shared by the judge and the editor through `diagrove-replica` or Loro.
- Anything drawn on the canvas, beyond what the state and the frames show.
- Timing finer than about 250 ms; the 45 s keepalive loss.
- Firefox and Safari (Chromium only).
