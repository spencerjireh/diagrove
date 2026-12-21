//! Seeded faults: each removes one guard from the reference stub. The names
//! of 12-evals "Seeded faults" (EV-19) come first; the rest guard other
//! rules of 08 the cases check.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fault {
    AckBeforeCommit,
    BroadcastBeforeValidate,
    ViewerMayWrite,
    ReadTokenMayWrite,
    NoPeerCheck,
    RetiredPeerAccepted,
    NoContainerCheck,
    NoTypeCheck,
    SchemaWritable,
    PassthroughWritable,
    LayerRulesUnchecked,
    WinningOpsOnly,
    GapImported,
    EchoToSender,
    DuplicateLogged,
    CompactionDropsTail,
    SnapshotBeforeLog,
    NoSealOnRead,
    PutIgnoresLiveEdits,
    RestoreRewrites,
    ThinningDropsNamed,
    PresenceSpoofable,
    PresencePersisted,
    RevokedGrantKeepsSocket,
    OriginNotChecked,
    NoFrameCap,
    NoUpdateRate,
    NoSocketCap,
    // Beyond the list in 12-evals.
    ForeignPeerAccepted,
    NoHelloTimeout,
    ListSeals,
    SignOutKeepsSocket,
    DisabledKeepsSocket,
    NoRoleMessage,
    AnonymousListed,
    WrongColour,
    NoLeave,
    NoSyncRate,
    OriginBeforeAuth,
    RejectKeepsSocket,
    PutNotBroadcast,
    NoSubprotocolCheck,
    WelcomeWithoutSync,
    NoAckOrder,
    TokenIsPerson,
    ExpiredLinkKeepsSocket,
    // Images (08 "Images (M3-10)").
    UploadJoinsAtSeal,
    SetFromUploadsOnly,
    SetFromLatestOnly,
    NoRecomputeOnThinning,
    NoRecomputeOnDelete,
    ImageReadableByAnyone,
    ViewerMayUpload,
    RefusedUploadStored,
    ImagesNotCounted,
    DuplicateUploadCounted,
    // Images, seventh amendment.
    UnsealedRefJoins,
    UploadDroppedOnThinning,
    LinkImageAnyHash,
    EditLinkReadsImages,
    DeadLinkReadsImages,
    ImageCountedPerDocument,
    ImageCountedForUploader,
    HashGrantsImage,
    UploaderNotAdmitted,
    TokenReadsBeyondScope,
}

pub const FAULTS: &[(Fault, &str, &str)] = &[
    (
        Fault::AckBeforeCommit,
        "ack-before-commit",
        "acks an update before its log row is committed; a kill loses it",
    ),
    (
        Fault::BroadcastBeforeValidate,
        "broadcast-before-validate",
        "broadcasts an update before validating it",
    ),
    (
        Fault::ViewerMayWrite,
        "viewer-may-write",
        "viewer and commenter sockets may write",
    ),
    (
        Fault::ReadTokenMayWrite,
        "read-token-may-write",
        "read tokens may write",
    ),
    (
        Fault::NoPeerCheck,
        "no-peer-check",
        "updates authored by another peer are accepted",
    ),
    (
        Fault::RetiredPeerAccepted,
        "retired-peer-accepted",
        "a hello with a retired peer is accepted",
    ),
    (
        Fault::NoContainerCheck,
        "no-container-check",
        "V1 not checked",
    ),
    (Fault::NoTypeCheck, "no-type-check", "V2 not checked"),
    (
        Fault::SchemaWritable,
        "schema-writable",
        "V3 not checked: clients may write meta.schema",
    ),
    (
        Fault::PassthroughWritable,
        "passthrough-writable",
        "V4 not checked: write-once keys may change",
    ),
    (
        Fault::LayerRulesUnchecked,
        "layer-rules-unchecked",
        "V5 not checked",
    ),
    (
        Fault::WinningOpsOnly,
        "winning-ops-only",
        "checks only the operations that win their race",
    ),
    (
        Fault::GapImported,
        "gap-imported",
        "a pending update is acknowledged instead of nacked",
    ),
    (
        Fault::EchoToSender,
        "echo-to-sender",
        "an update is broadcast back to its sender too",
    ),
    (
        Fault::DuplicateLogged,
        "duplicate-logged",
        "a duplicate gets a new log_seq and is broadcast",
    ),
    (
        Fault::CompactionDropsTail,
        "compaction-drops-tail",
        "compaction deletes the last log row without putting it in the snapshot",
    ),
    (
        Fault::SnapshotBeforeLog,
        "snapshot-before-log",
        "a restart loads the snapshot without the log after it",
    ),
    (
        Fault::NoSealOnRead,
        "no-seal-on-read",
        "HTTP reads return the last sealed version without sealing live edits",
    ),
    (
        Fault::PutIgnoresLiveEdits,
        "put-ignores-live-edits",
        "PUT compares If-Match without sealing live edits first",
    ),
    (
        Fault::RestoreRewrites,
        "restore-rewrites",
        "a restore drops the versions after the restored one and reuses their numbers",
    ),
    (
        Fault::ThinningDropsNamed,
        "thinning-drops-named",
        "thinning removes named versions too",
    ),
    (
        Fault::PresenceSpoofable,
        "presence-spoofable",
        "identity fields in a client's presence are believed",
    ),
    (
        Fault::PresencePersisted,
        "presence-persisted",
        "presence is written into the document",
    ),
    (
        Fault::RevokedGrantKeepsSocket,
        "revoked-grant-keeps-socket",
        "removing a grant leaves the grantee's sockets open",
    ),
    (
        Fault::OriginNotChecked,
        "origin-not-checked",
        "the upgrade does not check Origin",
    ),
    (
        Fault::NoFrameCap,
        "no-frame-cap",
        "frames over their limit are accepted",
    ),
    (
        Fault::NoUpdateRate,
        "no-update-rate",
        "update frames are not rate-limited",
    ),
    (
        Fault::NoSocketCap,
        "no-socket-cap",
        "no cap on sockets per document or per user",
    ),
    (
        Fault::ForeignPeerAccepted,
        "foreign-peer-accepted",
        "a hello with a peer issued to someone else is accepted",
    ),
    (
        Fault::NoHelloTimeout,
        "no-hello-timeout",
        "a socket that never says hello stays open",
    ),
    (
        Fault::ListSeals,
        "list-seals",
        "the document list seals live edits",
    ),
    (
        Fault::SignOutKeepsSocket,
        "sign-out-keeps-socket",
        "signing out leaves the session's sockets open",
    ),
    (
        Fault::DisabledKeepsSocket,
        "disabled-keeps-socket",
        "disabling an account leaves its sockets open",
    ),
    (
        Fault::NoRoleMessage,
        "no-role-message",
        "a role change sends no role message",
    ),
    (
        Fault::AnonymousListed,
        "anonymous-listed",
        "anonymous view-link sockets are listed as participants",
    ),
    (
        Fault::WrongColour,
        "wrong-colour",
        "the colour follows the session, not the user",
    ),
    (
        Fault::NoLeave,
        "no-leave",
        "no leave message when a socket closes",
    ),
    (
        Fault::NoSyncRate,
        "no-sync-rate",
        "the SYNC rate bucket is not applied",
    ),
    (
        Fault::OriginBeforeAuth,
        "origin-before-auth",
        "the upgrade checks Origin before authentication",
    ),
    (
        Fault::RejectKeepsSocket,
        "reject-keeps-socket",
        "a reject leaves the socket open and the peer usable",
    ),
    (
        Fault::PutNotBroadcast,
        "put-not-broadcast",
        "a PUT save does not reach live sockets",
    ),
    (
        Fault::NoSubprotocolCheck,
        "no-subprotocol-check",
        "an upgrade without diagrove-sync.1 is accepted",
    ),
    (
        Fault::WelcomeWithoutSync,
        "welcome-without-sync",
        "no sync frame follows welcome",
    ),
    (
        Fault::NoAckOrder,
        "no-ack-order",
        "a nack does not carry the server's vv",
    ),
    (
        Fault::TokenIsPerson,
        "token-is-person",
        "a token connection is listed as a person",
    ),
    (
        Fault::ExpiredLinkKeepsSocket,
        "expired-link-keeps-socket",
        "a link passing its expiry leaves its sockets open",
    ),
    (
        Fault::UploadJoinsAtSeal,
        "upload-joins-at-seal",
        "an uploaded image joins the document's image set only at the next seal",
    ),
    (
        Fault::SetFromUploadsOnly,
        "set-from-uploads-only",
        "the image set holds uploads only, not images a version's text refers to",
    ),
    (
        Fault::SetFromLatestOnly,
        "set-from-latest-only",
        "the image set follows the latest version's text, not every retained version",
    ),
    (
        Fault::NoRecomputeOnThinning,
        "no-recompute-on-thinning",
        "thinning versions leaves the image set as it was",
    ),
    (
        Fault::NoRecomputeOnDelete,
        "no-recompute-on-delete",
        "a deleted document's images stay readable by those who could read it",
    ),
    (
        Fault::ImageReadableByAnyone,
        "image-readable-by-anyone",
        "any signed-in caller may read any stored image",
    ),
    (
        Fault::ViewerMayUpload,
        "viewer-may-upload",
        "viewers, commenters and read tokens may upload images",
    ),
    (
        Fault::RefusedUploadStored,
        "refused-upload-stored",
        "an upload refused for the quota still joins the image set",
    ),
    (
        Fault::ImagesNotCounted,
        "images-not-counted",
        "images are left out of the owner's byte quota",
    ),
    (
        Fault::DuplicateUploadCounted,
        "duplicate-upload-counted",
        "uploading the same image again to a document counts it again",
    ),
    (
        Fault::UnsealedRefJoins,
        "unsealed-ref-joins",
        "an image named in a live update joins the set before the seal",
    ),
    (
        Fault::UploadDroppedOnThinning,
        "upload-dropped-on-thinning",
        "the recomputation on thinning drops uploads no retained version refers to",
    ),
    (
        Fault::LinkImageAnyHash,
        "link-image-any-hash",
        "a view link reads any stored image, not only its document's set",
    ),
    (
        Fault::EditLinkReadsImages,
        "edit-link-reads-images",
        "an edit link reads its document's images through the link route",
    ),
    (
        Fault::DeadLinkReadsImages,
        "dead-link-reads-images",
        "a revoked or expired link still reads images",
    ),
    (
        Fault::ImageCountedPerDocument,
        "image-counted-per-document",
        "an image in two documents of one owner counts twice",
    ),
    (
        Fault::ImageCountedForUploader,
        "image-counted-for-uploader",
        "an image counts against whoever uploaded it, not the document's owner",
    ),
    (
        Fault::HashGrantsImage,
        "hash-grants-image",
        "any held image a version refers to joins the set, readable or not by its authors",
    ),
    (
        Fault::UploaderNotAdmitted,
        "uploader-not-admitted",
        "having uploaded an image does not let its uploader bring it into a document",
    ),
    (
        Fault::TokenReadsBeyondScope,
        "token-reads-beyond-scope",
        "a token's change brings in images its user reads outside the token's documents",
    ),
];

pub fn by_name(name: &str) -> Option<Fault> {
    FAULTS
        .iter()
        .find(|(_, n, _)| *n == name)
        .map(|(f, _, _)| *f)
}

pub fn name(f: Fault) -> &'static str {
    FAULTS
        .iter()
        .find(|(x, _, _)| *x == f)
        .map(|(_, n, _)| *n)
        .unwrap_or("?")
}

/// Text in the name of a case that fails with `f` on (the test runs only
/// those; `run --seeded-faults` runs every case per fault).
pub fn caught_by(f: Fault) -> &'static str {
    match name(f) {
        "ack-before-commit" => "a kill right after the acks",
        "broadcast-before-validate" => "V1: a write to a root container",
        "viewer-may-write" => "a viewer's update is rejected forbidden",
        "read-token-may-write" => "a read token's update is rejected forbidden",
        "no-peer-check" => "under another socket's peer is rejected peer",
        "retired-peer-accepted" => "a retired peer is refused at hello",
        "no-container-check" => "V1: a write to a root container",
        "no-type-check" => "V2: pos with three numbers",
        "schema-writable" => "V3: meta.schema",
        "passthrough-writable" => "V4: a node's passthrough deleted",
        "layer-rules-unchecked" => "V5: a shape directly under the root",
        "winning-ops-only" => "checked on every operation",
        "gap-imported" => "nack gap",
        "echo-to-sender" => "own update is not echoed",
        "duplicate-logged" => "a duplicate is acknowledged",
        "compaction-drops-tail" => "compaction keeps every row",
        "snapshot-before-log" => "a kill after compaction",
        "no-seal-on-read" => "a read seals live edits",
        "put-ignores-live-edits" => "409 conflict",
        "restore-rewrites" => "restore makes a restore version",
        "thinning-drops-named" => "thinning keeps",
        "presence-spoofable" => "identity fields",
        "presence-persisted" => "presence is never stored",
        "revoked-grant-keeps-socket" => "a removed grant closes 4404",
        "origin-not-checked" => "from another Origin",
        "no-frame-cap" => "over 4 MiB closes 4413",
        "no-update-rate" => "slowed to 30 a second",
        "no-socket-cap" => "21st socket of one user",
        "foreign-peer-accepted" => "issued to another user closes 4409",
        "no-hello-timeout" => "no hello within 10 s",
        "list-seals" => "the document list does not seal",
        "sign-out-keeps-socket" => "signing out closes",
        "disabled-keeps-socket" => "a disabled account's sockets close",
        "no-role-message" => "lowered to viewer sends role",
        "anonymous-listed" => "never listed",
        "wrong-colour" => "keeps the same colour across sessions",
        "no-leave" => "leave reaches others within 1 s",
        "no-sync-rate" => "new sockets beyond DIAGROVE_RATE_SYNC",
        "origin-before-auth" => "authentication is checked before Origin",
        "reject-keeps-socket" => "a snapshot is rejected invalid",
        "put-not-broadcast" => "a current save reaches live clients",
        "no-subprotocol-check" => "without diagrove-sync.1",
        "welcome-without-sync" => "sync frame is a snapshot",
        "no-ack-order" => "nack gap",
        "token-is-person" => "a token socket is an agent",
        "expired-link-keeps-socket" => "a link passing its expiry",
        "upload-joins-at-seal" => "readable at once by an open viewer",
        "set-from-uploads-only" => "an image a live update refers to",
        "set-from-latest-only" => "while a retained version refers to it",
        "no-recompute-on-thinning" => "after thinning removes the last version",
        "no-recompute-on-delete" => "deleting the document",
        "image-readable-by-anyone" => "not readable by a user without access",
        "viewer-may-upload" => "may not upload",
        "refused-upload-stored" => "upload over the byte quota",
        "images-not-counted" => "images count at the seal",
        "duplicate-upload-counted" => "the same image twice",
        "unsealed-ref-joins" => "named only in unsealed live edits",
        "upload-dropped-on-thinning" => "an upload stays in the set after thinning",
        "link-image-any-hash" => "a view link reads",
        "edit-link-reads-images" => "a view link reads",
        "dead-link-reads-images" => "a view link reads",
        "image-counted-per-document" => "one image in two documents",
        "image-counted-for-uploader" => "whoever uploaded it",
        "hash-grants-image" => "could not read that image grants nothing",
        "uploader-not-admitted" => "because they uploaded it",
        "token-reads-beyond-scope" => "within the token's documents",
        _ => "",
    }
}
