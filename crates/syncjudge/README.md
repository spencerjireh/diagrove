# diagrove-syncjudge

The protocol judge for real-time sync: EV-19, rows C1 to C11 and C13 of
`docs/specs/12-evals.md` ("Collaborative editor with server"). It drives a server over
HTTP and the sync WebSocket only, with its own clients, and judges what comes back
against `docs/specs/08-collaboration-and-server.md` ("Sync protocol contract",
"Presence", "Version history", the fifth amendment). Every case names the section of
08 it checks.

It was written from 08 and 12-evals alone. It does not read `crates/server`,
`crates/store`, the migrations or the editor's sync client. As 12-evals allows, it uses
`diagrove-replica` as a client library through its public API (learned from its
rustdoc, not its source), `diagrove-model` and `diagrove-compat-drawio` for documents,
Loro directly to write updates no honest replica would, and `diagrove-authjudge` for
sign-ins through the fake identity provider, the test clock and the audit route.

## Running it against a server

The owner runs this at merge. The judge's author never has.

```bash
cargo build --release -p diagrove-syncjudge -p diagrove-server
target/release/diagrove-syncjudge env --public-url http://127.0.0.1:8080 --out judge.env
# add DIAGROVE_DATABASE_URL (an empty database), DIAGROVE_DATA_DIR, DIAGROVE_STATIC_DIR
# and DIAGROVE_SESSION_SECRET to judge.env, then either start the server yourself:
set -a; . ./judge.env; set +a
target/release/diagrove-server > server.log 2>&1 &
target/release/diagrove-syncjudge run --env judge.env --server-log server.log
# or let the judge start it, so the cases that kill it (C1, C3) run too:
target/release/diagrove-syncjudge run --env judge.env --server-log server.log \
  --server-cmd target/release/diagrove-server
```

`env` writes the auth judge's settings (fake providers with secrets generated at that
moment, `DIAGROVE_TEST_CLOCK=1`, quotas, rate buckets) plus `DIAGROVE_RATE_SYNC=120/60`,
which keeps the randomised runs (they reconnect often) clear of the sync bucket except
in the case about it. `run --env` refuses a file without that line.

With `--server-cmd`, the judge starts `sh -c CMD` with the file's variables, appends
its output to `--server-log`, waits for `/healthz`, kills it with SIGKILL where a case
needs that and starts it again from the same database, and kills it at the end. Without
it the kill cases are reported as skipped, and the trim case judges the reset only.
After each restart, and before each case, the fake providers take their time from the
server's test clock (`GET /api/test/clock`). 08 does not say the clock's offset survives a
restart, and the judge assumes neither way.

Options of `run`:

| Option | Default | |
|---|---|---|
| `--only <text>` | all | cases whose name contains the text, or whose row (`C1`..`C11`) or area is the text |
| `--seed <n>` | a fresh one, printed | the randomised runs and random kills; a failing run is replayed with the same seed |
| `--runs <n>` | 2 | randomised runs per client mix |
| `--heavy` | off | adds the 20 and 50 socket mixes to C1 |
| `--fast` | off | leaves out the real-time cases (hello timeout, keepalive and silence at 45 s, 4429, the 11 s partition) |
| `--out <dir>` | `parity-out/sync` | `summary.json`, `table.txt`, `report.html`, and `logs/` with the frame log of each failing randomised run |

Standard output ends with `N of M cases pass; F fail; U not judged` (and skipped, when
any), a line per row, the ack and broadcast latency percentiles of the load case, the
randomised runs and operations, and the first failures. The exit status is 1 when any
case fails.

## The reference stub and seeded faults

As for the auth judge, a reference stub inside the crate (`src/stub`, in memory, written
from 08 for this purpose only) passes every case, and each seeded fault removes one
guard and must fail at least one case:

```bash
target/release/diagrove-syncjudge run --stub                  # the control
target/release/diagrove-syncjudge run --stub --fault no-peer-check
target/release/diagrove-syncjudge run --list-faults
target/release/diagrove-syncjudge run --seeded-faults --jobs 6  # control and every fault
```

`--seeded-faults` writes `detection.txt`, `.json` and `.html` (the fault, the cases that
failed with it, their rows) and the control's reports under `control/`. It reports a
case the control fails as over-strict and a fault no case catches as missed.
`cargo test -p diagrove-syncjudge` runs the control on every case (without the
real-time ones) and each fault on the cases named for it (`stub::fault::caught_by`).

The faults are the 28 that 12-evals lists and 18 more: `foreign-peer-accepted`,
`no-hello-timeout`, `list-seals`, `sign-out-keeps-socket`, `disabled-keeps-socket`,
`no-role-message`, `anonymous-listed`, `wrong-colour`, `no-leave`, `no-sync-rate`,
`origin-before-auth`, `reject-keeps-socket`, `put-not-broadcast`,
`no-subprotocol-check`, `welcome-without-sync`, `no-ack-order`, `token-is-person`,
`expired-link-keeps-socket`. For images (C13), ten more: `upload-joins-at-seal`,
`set-from-uploads-only`, `set-from-latest-only`, `no-recompute-on-thinning`,
`no-recompute-on-delete`, `image-readable-by-anyone`, `viewer-may-upload`,
`refused-upload-stored`, `images-not-counted`, `duplicate-upload-counted`; and for 08's
seventh amendment ten more: `unsealed-ref-joins`, `upload-dropped-on-thinning`,
`link-image-any-hash`, `edit-link-reads-images`, `dead-link-reads-images`,
`image-counted-per-document`, `image-counted-for-uploader`, `hash-grants-image`,
`uploader-not-admitted`, `token-reads-beyond-scope`.

## What the rows cover

- **C1** randomised runs (2 and 5 sockets; 20 and 50 with `--heavy`): editors by
  session, an agent by `edit` token, a second tab, a viewer, a commenter, an anonymous
  link, a read token, and an editor that sometimes sends an invalid update; documents
  from `corpus/judge/roundtrip` or a small one; operations from the judge's own
  generator over every `Op` with undo and redo. Each client talks through its own fault
  proxy (delays up to 500 ms, cuts at a random byte in either direction, partitions of a
  group, one of 11 s per run in real-time mode); clients send frames twice, send a later
  update before an earlier one, replay old ones after reconnecting and import the
  server's frames shuffled and duplicated; the server is killed and restarted; grants
  are lowered and raised, saves and restores are made over HTTP. Then quiescence and
  the oracles O1 to O6 of 12-evals. O7 (history) is judged by the C5 cases.
- **C2** the nine scripted merge pairs of 12-evals, each judged against 03's rule
  written in the case and against the same two updates merged by the judge's own
  replica offline, a fresh client, the sealed text and `rebuilt_document()`.
- **C3** kills right after acks and at random moments, after compaction, with log rows
  after the snapshot; a history trim and a client with an older `vv` reset 4409; a load
  step (4 documents, 16 sockets) whose ack and broadcast latency are reported.
- **C4** the server's side: script payloads relayed and stored verbatim and served as
  XML with `nosniff`; nothing a document names fetched (a canary listener); entities not
  expanded; oversized content as CRDT updates refused. Whether the editor runs a script
  is EV-31's to judge, in a browser.
- **C5** version numbering, the 10-minute checkpoint and the last-socket seal (test
  clock), naming (201 and 200, trimming, PATCH null), restore (a new `restore` version,
  broadcast, nothing rewritten, audited `version_restored`), authors (person and agent
  with token), thinning with authors merged forward, the 100-version cap, who may list,
  read, name and restore.
- **C6** every check before the upgrade and its order, the handshake and welcome, frame
  rules (4400 cases), peers kept, foreign and unknown peers 4409, acks in order,
  duplicates, gap nacks, no echo, keepalive.
- **C7** each of V1 to V7 broken alone by a raw Loro update, read-only senders of each
  kind, other and retired peers, not-an-update bytes, snapshots, the order of checks, a
  losing operation; O5 judged through an observer socket, a fresh client and the retired
  peer.
- **C8** the "Roles during a session" table: role messages and close codes within 1 s
  (with 12-evals' margin of 250 ms).
- **C9** participants, colours, join and leave (also after a drop and 45 s of silence),
  relay within 1 s and at most 10 a second, spoofed fields, anonymous sockets, nothing
  stored, shapes refused with 4400, a document reopened after everyone left.
- **C10** each row of "Limits": frame caps, update and byte rates, 4429, presence excess,
  sockets per document, user and token, `DIAGROVE_RATE_SYNC` per user and per IP, a
  sealed text over 10 MB and the byte quota making documents read-only until undone.
- **C11** seal before read (document, meta, account export), the list not sealing, the
  auto version's text, 409 on live edits since the client's version, a save reaching
  live clients as one update under a fresh peer, the body as sent, V6 and V7 on saves, a
  document created over HTTP opened live, reads equal to the live document.
- **C13** images (08 "Images (M3-10)", with the seventh amendment): an upload readable
  at once by an open viewer; an image (uploaded to another owner's document, which the
  writer can view) that a sealed live update or a save refers to becomes readable by
  this document's viewers, but not while the reference is only in unsealed live edits;
  a hash written by someone who could not read the image grants nothing (live or saved,
  the reference staying in the text; a hash the server does not hold refuses no save),
  while an image the writer uploaded elsewhere joins even after they lost that
  document; a token's change counts within the token's documents only; still readable
  while an older retained version refers to it, and not once thinning removes the last
  such version, except an upload, kept until the document is deleted;
  not readable through a deleted document (by its viewers or owner) while another
  document's viewers keep it; every role and token of the document may read, no one
  else (no access, a removed grant, a token for another document, an unknown hash);
  viewers, commenters and read tokens may not upload, editors and edit tokens may;
  a signed-out view link reads the document's images through
  `GET /api/links/{link}/images/{hash}` with the same `Content-Type`, and edit, revoked,
  expired and unknown links and hashes outside the set get 404; quota: the same image
  twice to one document counted once, one image in two documents of an owner counted
  once, an editor's upload counted against the owner and not the editor, an upload past
  the quota refused with nothing counted or readable, images counted at the seal that
  makes the owner's documents read-only.

Documents are compared by content: every field of every page and element, without
passthrough. Passthrough (the source text of cells as read, unknown attributes, the
file's own formatting) is write-once in storage (03, V4), so a save whose body is
formatted differently cannot change it while the diagram is the same.

## Not judged: the contract does not say

These cases report "not judged" with the reason:

- C6: what the server does with an update frame whose `seq` skips (08 says the client
  counts by 1, not what follows when it does not).
- C6: a `hello` whose `client` is over 100 characters.
- C7: the reject code for V6. The order of checks gives `invalid` (6. Content, V1 to V6),
  the Limits table `too_large`; the V6 cases accept either.
- C5: whether "the latest of each hour" counts among all versions or among those not
  kept for life, when the hour holds the latest version.

## Found while writing it

The judge's honest clients leave two kinds of operation out (`gen::CONTESTED_OPS`),
because `diagrove-replica` writes them in ways V1 and V4 refuse, so a server that
follows 08 rejects them and the editor would be reset:

1. `SetProperty` writes a node's `pt` (write-once, V4) with a different value, and its
   undo writes it again.
2. Undoing `AddPage` deletes the page map's `root` and `id` and the page's `pages` entry
   (V4, and V1 for the entry).

And `DeleteElements` in a file whose cells carry XML comments rewrites a node's `pt`, so
the randomised runs leave out corpus files containing `<!--`. They also leave out bare
`<mxGraphModel>` files (no `<mxfile>` and `<diagram>`): the exporter keeps that form,
which has no page name, so a page rename never reaches a sealed text. A sealed text then
imports with the old name while the live document has the new one, against 08's "Its
import equals the live document at that moment"; any server that follows 08 shows it.
And they leave out files with an element whose id repeats an earlier one's on the same
page (the importer reports each): 08's seventh amendment keeps those as written and
outside that rule, so no save of one can be judged by reading it back. No corpus file
has one today. `examples/honest.rs` runs
the validator over the generator on the corpus to show these
(`cargo run --release -p diagrove-syncjudge --example honest -- corpus/judge/roundtrip 40`).

## Not covered

- Server memory per document (a C3 metric): not measured; the judge has no view inside
  the process.
- The editor's side of C4 and everything of C12: EV-31.
- Only one partition per run exceeds the 10 s grace, and only in real-time mode.
