//! The editor shell (docs/specs/10-ui.md): panels, canvas, pan and zoom, selection.
//!
//! Everything here is drawn by this crate on one canvas through `egui`; the page
//! holds no HTML interface. The document is read-only for now. State changes go
//! through [`editor::Editor::apply`], which is where model operations will attach.

pub mod account;
pub mod canvas;
pub mod connect;
pub mod edges;
pub mod edit;
pub mod editor;
pub mod excalidraw;
pub mod geometry;
pub mod guides;
pub mod hit;
pub mod icons;
pub mod interact;
pub mod live;
pub mod mermaid;
#[cfg(test)]
mod mermaid_tests;
pub mod shell;
pub mod source_panel;
pub mod text;
pub mod theme;
pub mod tiles;
pub mod view;
#[cfg(target_arch = "wasm32")]
pub mod web;

/// Milliseconds on a monotonic clock.
#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

/// Milliseconds on a monotonic clock.
#[cfg(not(target_arch = "wasm32"))]
pub fn now_ms() -> f64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Seconds since the Unix epoch, for expiry times.
#[cfg(target_arch = "wasm32")]
pub fn unix_now() -> i64 {
    (js_sys::Date::now() / 1000.0) as i64
}

/// Seconds since the Unix epoch, for expiry times.
#[cfg(not(target_arch = "wasm32"))]
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
