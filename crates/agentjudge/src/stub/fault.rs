//! The seeded faults: each removes one guard from the reference stub or bends
//! one rule of the contract, and at least one case must fail with it.

macro_rules! faults {
    ($( $variant:ident, $name:literal, $group:literal, $what:literal; )*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Fault {
            $( $variant, )*
        }

        /// The fault, its name on the command line and what it does.
        pub const FAULTS: &[(Fault, &str, &str)] = &[
            $( (Fault::$variant, $name, $what), )*
        ];

        /// The group (G1 to G8) whose cases the fault is seeded for.
        pub fn group(f: Fault) -> &'static str {
            match f {
                $( Fault::$variant => $group, )*
            }
        }
    };
}

faults! {
    // G1 pages and elements
    GeometryAbsolute, "geometry-absolute", "G1",
        "`geometry` of a nested element is given in page coordinates instead of as stored";
    BoundsRelative, "bounds-relative", "G1",
        "`bounds` of a nested element is its stored geometry, not its box on the page";
    TextKeepsMarkup, "text-keeps-markup", "G1",
        "`text` of an HTML label keeps its markup and entities";
    IdsFilterIgnored, "ids-filter-ignored", "G1",
        "`elements?ids=` returns every element";
    UnknownIdIgnored, "unknown-id-ignored", "G1",
        "an unknown id in `ids` is left out instead of 404";
    PageIndexFromZero, "page-index-from-zero", "G1",
        "`@N` counts pages from 0";
    PaintOrderReversed, "paint-order-reversed", "G1",
        "`elements` lists siblings front to back";
    PageCountsLayers, "page-counts-layers", "G1",
        "`pages` counts layers and the root among `elements`";
    StateConstant, "state-constant", "G1",
        "`X-Diagrove-State` never changes";
    // G2 outline
    OutlineNoEscape, "outline-no-escape", "G2",
        "outline strings are written without escaping `\\`, `\"` and line breaks";
    OutlineNoTruncation, "outline-no-truncation", "G2",
        "outline strings are not cut at 200 characters";
    OutlineIndentFour, "outline-indent-four", "G2",
        "the outline indents four spaces per level";
    OutlineHiddenOmitted, "outline-hidden-omitted", "G2",
        "the outline leaves out `hidden` and `collapsed`";
    OutlineKindShapeOnly, "outline-kind-shape-only", "G2",
        "the outline's kind ignores a bare style token";
    OutlineEndsAsZero, "outline-ends-as-zero", "G2",
        "an unconnected end without a point is written `(0,0)`";
    OutlineLabelsFlat, "outline-labels-flat", "G2",
        "a label cell on an edge is not indented under the edge";
    OutlineDocumentOrder, "outline-layers-reversed", "G2",
        "the outline lists layers front to back";
    OutlineIdsUnquoted, "outline-ids-unquoted", "G2",
        "an id with a space or parenthesis is written bare";
    // G3 image and export
    ImageIgnoresScale, "image-ignores-scale", "G3",
        "the PNG is always drawn at scale 1";
    ImageIgnoresRegion, "image-ignores-region", "G3",
        "`region` is ignored: the whole page is drawn";
    ImageIgnoresIds, "image-ignores-ids", "G3",
        "`ids` is ignored: the whole page is drawn";
    ImageNoPixelCap, "image-no-pixel-cap", "G3",
        "a picture over 16,000,000 pixels is not refused";
    ImageStatic, "image-static", "G3",
        "the picture does not depend on the document's content";
    ImageEmptyPageBlank, "image-empty-page-blank", "G3",
        "an empty page is a 100 by 100 picture";
    ImageBothAccepted, "image-both-accepted", "G3",
        "`ids` and `region` together are accepted";
    SvgAsPng, "svg-as-png", "G3",
        "`format=svg` answers with `image/png`";
    ExportNoDisposition, "export-no-disposition", "G3",
        "the export has no `Content-Disposition`";
    ExportSealed, "export-sealed", "G3",
        "the `.drawio` export is the latest sealed version, not the live document";
    ReadsSeal, "reads-seal", "G3",
        "reading through the agent routes seals a version";
    // G4 batch
    NonAtomic, "non-atomic", "G4",
        "the operations before a refused one stay applied";
    IfStateIgnored, "if-state-ignored", "G4",
        "`if_state` is not compared";
    WrongOpIndex, "wrong-op-index", "G4",
        "a refusal reports the index counted from 1";
    RefusalWithoutCode, "refusal-without-code", "G4",
        "a refusal has no `code`";
    CreatedMissing, "created-missing", "G4",
        "`created` is always empty";
    ChangedKeepsRemoved, "changed-keeps-removed", "G4",
        "`changed` lists elements the batch removed";
    IdsNotKept, "ids-not-kept", "G4",
        "a caller-chosen id is replaced by a generated one";
    OpsCapIgnored, "ops-cap-ignored", "G4",
        "a batch of more than 500 operations is applied";
    EmptyOpsAccepted, "empty-ops-accepted", "G4",
        "an empty `ops` answers 200";
    MalformedAsRefusal, "malformed-as-refusal", "G4",
        "an unknown operation is answered 422 with an `op` index";
    OversizeLabelAccepted, "oversize-label-accepted", "G4",
        "a label over 1 MiB is stored";
    SealedSizeIgnored, "sealed-size-ignored", "G4",
        "a batch that takes the sealed text over 10 MB is applied";
    BatchStateStale, "batch-state-stale", "G4",
        "the batch answer's `state` is the state before the batch";
    // G5 layout
    LayoutOverlap, "layout-overlap", "G5",
        "layout places shapes at a fixed step whatever their size";
    LayoutNoSpacing, "layout-no-spacing", "G5",
        "layout ignores `spacing`";
    LayoutDirectionIgnored, "layout-direction-ignored", "G5",
        "layout always flows down";
    LayoutMovesOrigin, "layout-moves-origin", "G5",
        "layout does not keep the top-left of the set's box";
    LayoutResizes, "layout-resizes", "G5",
        "layout changes the size of the shapes";
    LayoutKeepsWaypoints, "layout-keeps-waypoints", "G5",
        "layout leaves the waypoints of the edges that took part";
    LayoutNondeterministic, "layout-nondeterministic", "G5",
        "layout orders a rank at random";
    TreeAcceptsDag, "tree-accepts-dag", "G5",
        "`tree` lays out a graph that is not a forest";
    LayoutMixedParents, "layout-mixed-parents", "G5",
        "layout accepts shapes of different parents";
    LayoutChildrenLeft, "layout-children-left", "G5",
        "the children of a moved container stay where they were";
    TreeNotCentred, "tree-not-centred", "G5",
        "`tree` puts a parent over its first child";
    GridWrongWidth, "grid-wrong-width", "G5",
        "`grid` fills rows of `floor(sqrt(n))` shapes";
    // G6 live effects
    BatchPerOp, "batch-per-op", "G6",
        "a batch reaches sockets as one update per operation";
    NoBroadcast, "no-broadcast", "G6",
        "a batch is not sent to the sockets on the document";
    SocketEditsUnseen, "socket-edits-unseen", "G6",
        "the agent routes read the latest sealed version, not the live document";
    NoAgentJoin, "no-agent-join", "G6",
        "a token that writes is not listed to the sockets";
    NoAgentLeave, "no-agent-leave", "G6",
        "an agent participant never leaves";
    AgentLeavesAtOnce, "agent-leaves-at-once", "G6",
        "an agent participant leaves right after its batch";
    AgentIsPerson, "agent-is-person", "G6",
        "the agent participant is of kind `person` without its token";
    NoSelection, "no-selection", "G6",
        "the agent's presence has no `selection`";
    SessionListed, "session-listed", "G6",
        "a session that uses the route is listed as a participant";
    NoAttribution, "no-attribution", "G6",
        "the sealed version's authors list the user without the token";
    BatchSeals, "batch-seals", "G6",
        "a batch seals a version";
    NoBatchAudit, "no-batch-audit", "G6",
        "a batch is not recorded in the audit log";
    // G7 MCP
    McpAcceptsCookie, "mcp-accepts-cookie", "G7",
        "`/mcp` accepts a session cookie";
    McpNoChallenge, "mcp-no-challenge", "G7",
        "the 401 of `/mcp` has no `WWW-Authenticate`";
    McpErrorsNotFlagged, "mcp-errors-not-flagged", "G7",
        "a refused tool call has no `isError`";
    McpMissingTool, "mcp-missing-tool", "G7",
        "`export_document` is not offered";
    McpNoSchema, "mcp-no-schema", "G7",
        "tools have an empty argument schema";
    McpOutlineNoState, "mcp-outline-no-state", "G7",
        "`read_outline` has no `state` line";
    McpOffersResources, "mcp-offers-resources", "G7",
        "the server announces resources";
    McpIssuesSession, "mcp-issues-session", "G7",
        "the server issues a session id and requires it";
    McpOldProtocol, "mcp-old-protocol", "G7",
        "the server answers with protocol revision 2024-11-05";
    McpImageAsText, "mcp-image-as-text", "G7",
        "`view_page` returns the PNG as base64 text";
    McpStaleElements, "mcp-default-page-two", "G7",
        "the MCP tools default `page` to `@2`";
    // G8 permissions
    ViewerMayWrite, "viewer-may-write", "G8",
        "a viewer's batch is applied";
    ReadTokenMayWrite, "read-token-may-write", "G8",
        "a `read` token's batch is applied";
    TokenBeyondDocuments, "token-beyond-documents", "G8",
        "a token limited to a list of documents reaches the user's other documents";
    TokenBeyondUser, "token-beyond-user", "G8",
        "an `edit` token writes a document its user only views";
    StrangerForbidden, "stranger-forbidden", "G8",
        "a caller without access gets 403 `forbidden` instead of 404";
    RevokedTokenWorks, "revoked-token-works", "G8",
        "a revoked token still works";
    ExpiredTokenWorks, "expired-token-works", "G8",
        "an expired token still works";
    DisabledUserWorks, "disabled-user-works", "G8",
        "the token of a disabled user still works";
    NoCsrfOnOps, "no-csrf-on-ops", "G8",
        "a session's batch needs no CSRF header";
    NoRateLimit, "no-rate-limit", "G8",
        "batches are never rate limited";
    ReadonlyWritable, "readonly-writable", "G8",
        "a document that is read-only for its size still takes batches";
    McpSkipsPermission, "mcp-skips-permission", "G8",
        "`apply_operations` over MCP does not check the token's scope";
    SignedOutReads, "signed-out-reads", "G8",
        "the read routes answer a caller without a session or token";
}

pub fn name(f: Fault) -> &'static str {
    FAULTS
        .iter()
        .find(|(g, _, _)| *g == f)
        .map(|(_, n, _)| *n)
        .unwrap_or("")
}

pub fn by_name(n: &str) -> Option<Fault> {
    FAULTS.iter().find(|(_, m, _)| *m == n).map(|(f, _, _)| *f)
}
