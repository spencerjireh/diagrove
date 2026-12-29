//! Every string the shell shows, in one place so that translation can replace this
//! module (docs/specs/10-ui.md: localisation-ready, English only at first).

pub const APP_NAME: &str = "Diagrove";

pub const EMPTY_TITLE: &str = "No diagram open";
pub const EMPTY_HINT: &str = "Open a .drawio file from the File menu, or drop one here";

pub const MENU_FILE: &str = "File";
pub const MENU_EDIT: &str = "Edit";
pub const MENU_VIEW: &str = "View";
pub const MENU_HELP: &str = "Help";

pub const OPEN: &str = "Open\u{2026}";
/// What the open dialog offers: `.drawio` files, and Excalidraw scenes as JSON
/// or embedded in an SVG or a PNG. What a file is, is found from its content.
pub const OPEN_ACCEPT: &str = ".drawio,.dio,.xml,.excalidraw,.svg,.png";
pub const SAVE: &str = "Save";
pub const MENU_ARRANGE: &str = "Arrange";
pub const DELETE: &str = "Delete";
pub const DELETE_WITH_EDGES: &str = "Delete with connections";
pub const DUPLICATE: &str = "Duplicate";
pub const TO_FRONT: &str = "To front";
pub const TO_BACK: &str = "To back";
pub const GROUP: &str = "Group";
pub const UNGROUP: &str = "Ungroup";
pub const NUDGE_ONE: &str = "Move by 1";
pub const NUDGE_GRID: &str = "Move by one grid step";
pub const RESIZE_ONE: &str = "Resize by 1";
pub const RESIZE_GRID: &str = "Resize by one grid step";
pub const MODIFIED: &str = "Unsaved changes";
pub const VERSION_HISTORY: &str = "Version history\u{2026}";
pub const UNDO: &str = "Undo";
pub const REDO: &str = "Redo";
pub const SELECT_ALL: &str = "Select all";
pub const SELECT_NONE: &str = "Select none";
pub const SELECT_SHAPES: &str = "Select shapes";
pub const SELECT_EDGES: &str = "Select edges";
pub const ZOOM_IN: &str = "Zoom in";
pub const ZOOM_OUT: &str = "Zoom out";
pub const ZOOM_ACTUAL: &str = "Actual size (100%)";
pub const ZOOM_FIT: &str = "Fit drawing";
pub const ZOOM_FIT_PAGE: &str = "Fit page";
pub const ZOOM_SELECTION: &str = "Zoom to selection";
pub const RESET_VIEW: &str = "Reset view";
pub const GRID: &str = "Grid";
pub const PANEL_SHAPES: &str = "Shapes";
pub const PANEL_FORMAT: &str = "Format";
pub const PANEL_NOTES: &str = "Rendering notes";
pub const THEME: &str = "Theme";
pub const THEME_SYSTEM: &str = "Match system";
pub const THEME_LIGHT: &str = "Light";
pub const THEME_DARK: &str = "Dark";
pub const NEXT_PAGE: &str = "Next page";
pub const PREVIOUS_PAGE: &str = "Previous page";
pub const SHORTCUTS: &str = "Keyboard shortcuts";

pub const SEARCH_SHAPES: &str = "Search shapes";
pub const SHAPES_EMPTY: &str = "No shape libraries yet.";
pub const SHAPES_EMPTY_DETAIL: &str =
    "Shapes will be listed here by category once the libraries are built.";
pub const SHAPES_NO_MATCH: &str = "Nothing matches";

pub const TAB_STYLE: &str = "Style";
pub const TAB_TEXT: &str = "Text";
pub const TAB_ARRANGE: &str = "Arrange";
pub const TAB_DIAGRAM: &str = "Diagram";

pub const NOTHING_SELECTED: &str = "Nothing selected";
pub const LABEL: &str = "Label";
pub const NO_LABEL: &str = "(no label)";
pub const HTML_LABEL: &str = "HTML label";
pub const PLAIN_LABEL: &str = "Plain text label";
pub const GEOMETRY: &str = "Geometry";
pub const STYLE_KEYS: &str = "Style";
pub const NO_STYLE: &str = "(default style)";
pub const PROPERTIES: &str = "Properties";
pub const CONNECTS: &str = "Connects";
pub const PAGE: &str = "Page";
pub const PAGE_SIZE: &str = "Page size";
pub const BACKGROUND: &str = "Background";
pub const DRAWING_SIZE: &str = "Drawing size";
pub const ELEMENTS: &str = "Elements";
pub const LAYERS: &str = "Layers";
pub const FILE: &str = "File";
pub const NONE: &str = "none";

pub const NOTES_NONE: &str = "Everything on this page was rendered as intended.";
pub const NOTES_INTRO: &str = "Not rendered faithfully on this page:";
pub const IMPORT_WARNINGS: &str = "Import warnings:";
pub const EXCALIDRAW_EXPORT: &str = "Export as Excalidraw";
pub const EXCALIDRAW_EXPORTED: &str = "Exported as Excalidraw:";
pub const EXCALIDRAW_NOT_LOSSLESS: &str = "The Excalidraw export is not lossless: it keeps \
     what Excalidraw can hold. Keep the .drawio file as the original.";
pub const EXCALIDRAW_EXPORT_NOTES: &str = "Left out or approximated in the exported file:";

pub const DISMISS: &str = "Dismiss";
pub const RASTERISING: &str = "sharpening";

pub const EDIT_REFUSED: &str = "The change could not be applied";
pub const PASTE_REFUSED: &str = "The pasted drawing could not be read";

// ---- accounts (docs/specs/10-ui.md, "Accounts") ----------------------------

pub const SIGN_IN: &str = "Sign in";
pub const SIGN_IN_WITH: &str = "Sign in with";
pub const SIGN_OUT: &str = "Sign out";
pub const NO_PROVIDERS: &str = "No sign-in providers are set up on this server.";
pub const SIGN_IN_WHY: &str =
    "Sign in to save diagrams on this server, open documents shared with you, and share your own.";
pub const SIGN_IN_LEAVES: &str = "Signing in leaves this page for a moment: changes not yet \
     saved here will be lost. Use \"Download a copy\" first to keep them.";
pub const SIGN_IN_REFUSED: &str = "Sign-in refused";
pub const KEEP_LOCAL: &str = "You can keep using the editor with files on this computer.";
pub const TRY_AGAIN: &str = "Try again";
pub const CONTINUE_SIGNED_OUT: &str = "Continue without signing in";
pub const MY_DOCUMENTS: &str = "My documents";
pub const SHARED_WITH_ME: &str = "Shared with me";
pub const DOCUMENTS: &str = "Documents";
pub const TOKENS: &str = "Access tokens";
pub const ACCOUNT: &str = "Account";
pub const DOWNLOAD_COPY: &str = "Download a copy";
pub const SAVE_TO_SERVER: &str = "Save to my documents\u{2026}";
pub const SAVE_OPEN_HERE: &str = "Save the open diagram here\u{2026}";
pub const RENAME: &str = "Rename\u{2026}";
pub const SHARE: &str = "Share";
pub const WHO_HAS_ACCESS: &str = "Who has access";
pub const DELETE_FROM_SERVER: &str = "Delete from server\u{2026}";
pub const DELETE_DOCUMENT: &str = "Delete document";
pub const DELETE_DOCUMENT_DETAIL: &str =
    "Everyone it is shared with loses access, and its links stop working. This cannot be undone.";
pub const CANCEL: &str = "Cancel";
pub const ORIGIN_SERVER: &str = "On the server";
pub const ORIGIN_READ_ONLY: &str = "On the server, view only";
pub const ORIGIN_LINK: &str = "Shared link, view only";
pub const REFRESH: &str = "Refresh";
pub const QUOTA_FULL: &str =
    "You have reached your storage limit. Delete documents to save new ones.";
pub const NO_OWNED: &str = "No documents yet.";
pub const NO_SHARED: &str = "Nothing has been shared with you yet.";
pub const OPEN_REPLACES: &str =
    "Opening a document replaces the diagram open now, which has unsaved changes.";
pub const TITLE: &str = "Title";
pub const SIZE: &str = "Size";
pub const OWNER: &str = "Owner";
pub const ACCESS: &str = "Access";
pub const UPDATED: &str = "Updated";
pub const UNTITLED: &str = "Untitled";
pub const CONFLICT: &str = "This document changed on the server";
pub const RELOAD_THEIRS: &str = "Reload their version";
pub const RELOAD_THEIRS_DETAIL: &str =
    "Opens the newest version from the server; your changes here are dropped.";
pub const SAVE_MINE_AS_COPY: &str = "Save mine as a copy";
pub const SAVE_MINE_DETAIL: &str =
    "Keeps your version as a new document in your documents; theirs stays as it is.";
pub const PEOPLE: &str = "People";
pub const ONLY_OWNER_SHARES: &str = "Only the owner can change who has access.";
pub const PENDING: &str = "pending";
pub const PENDING_DETAIL: &str =
    "No account has this email yet. Access starts when they first sign in with it.";
pub const REMOVE: &str = "Remove";
pub const NO_GRANTS: &str = "Not shared with anyone.";
pub const EMAIL_HINT: &str = "name@example.com";
pub const ADD: &str = "Add";
pub const LINKS: &str = "Links";
pub const LINKS_DETAIL: &str = "A view link opens the document read-only for anyone who has \
     it, signed in or not. An edit link asks for sign-in and then gives edit access.";
pub const NEVER_EXPIRES: &str = "never expires";
pub const REVOKED: &str = "revoked";
pub const COPY_LINK: &str = "Copy link";
pub const COPY: &str = "Copy";
pub const REVOKE: &str = "Revoke";
pub const CREATE_LINK: &str = "Create link";
pub const YOU: &str = "you";
pub const TOKENS_DETAIL: &str = "Tokens let programs and AI agents read or edit your documents \
     through the API. A token can never do more than you can, and never manages sharing, \
     tokens or your account.";
pub const TOKEN_ONCE: &str =
    "Copy this token now. It is shown only once and cannot be shown again.";
pub const DONE: &str = "Done";
pub const NEW_TOKEN: &str = "New token";
pub const NAME: &str = "Name";
pub const TOKEN_NAME_HINT: &str = "What it is for";
pub const SCOPE: &str = "Access";
pub const SCOPE_READ: &str = "Read";
pub const SCOPE_EDIT: &str = "Read and edit";
pub const ALL_DOCUMENTS: &str = "All documents";
pub const CHOSEN_DOCUMENTS: &str = "Only these";
pub const EXPIRES: &str = "Expires";
pub const CREATE_TOKEN: &str = "Create token";
pub const YOUR_TOKENS: &str = "Your tokens";
pub const NO_TOKENS: &str = "No tokens.";
pub const NEVER_USED: &str = "never used";
pub const SIGN_IN_METHODS: &str = "Sign-in methods";
pub const LINK_PROVIDER: &str = "Link";
pub const EXPORT: &str = "Export";
pub const EXPORT_DETAIL: &str =
    "Download every document you own as .drawio files, with their images, in one zip file.";
pub const EXPORT_BUTTON: &str = "Download export";
pub const DELETE_ACCOUNT: &str = "Delete account";
pub const DELETE_ACCOUNT_DETAIL: &str = "Your account is closed at once: you are signed out, \
     your tokens and links stop working, and documents you own are deleted after 30 days. \
     Documents others own are not affected.";
pub const DELETE_ACCOUNT_BUTTON: &str = "Delete my account";

pub const MENU_INSERT: &str = "Insert";
pub const MERMAID_DIAGRAM: &str = "Mermaid diagram";
pub const MERMAID_SOURCE: &str = "Mermaid source";
pub const MERMAID_EDIT_SOURCE: &str = "Edit source";
pub const MERMAID_DETACH: &str = "Detach to shapes";
pub const MERMAID_SAVE_SOURCE: &str = "Save source";
pub const MERMAID_EXPORT: &str = "Export structure as Mermaid";
pub const MERMAID_CLOSE: &str = "Close";
pub const MERMAID_TYPE: &str = "Type";
pub const MERMAID_FLOWCHART: &str = "Flowchart";
pub const MERMAID_SEQUENCE: &str = "Sequence diagram";
pub const MERMAID_CLASS: &str = "Class diagram";
pub const MERMAID_STATE: &str = "State diagram";
pub const MERMAID_ER: &str = "ER diagram";
pub const MERMAID_UNKNOWN: &str = "Not recognised";
pub const MERMAID_READ_ONLY: &str = "Read-only";
pub const MERMAID_ERROR_BADGE: &str = "!";
