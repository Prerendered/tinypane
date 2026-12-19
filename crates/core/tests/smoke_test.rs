// Proves the binaries start and the pinned rendering and API crates link; drop each case once a real test covers it.

use std::process::Command;

use crate::tools::component_host_binary::get_component_host_path;

#[test]
fn core_binary_starts_and_exits_cleanly() {
    let status = Command::new(env!("CARGO_BIN_EXE_tinypane-core"))
        .status()
        .unwrap();

    assert!(status.success());
}

#[test]
fn component_host_binary_is_built_beside_the_core() {
    let status = Command::new(get_component_host_path()).status().unwrap();

    assert!(status.success());
}

#[test]
fn tiny_skia_allocates_a_screen_sized_canvas() {
    let canvas = tiny_skia::Pixmap::new(320, 480).unwrap();

    assert_eq!(canvas.data().len(), 320 * 480 * 4);
}

#[test]
fn cosmic_text_finds_system_fonts() {
    let font_system = cosmic_text::FontSystem::new();

    assert!(!font_system.db().is_empty());
}

#[test]
fn axum_builds_a_router() {
    let router: axum::Router =
        axum::Router::new().route("/v1/status", axum::routing::get(|| async { "ok" }));

    drop(router);
}

#[test]
fn serialport_lists_ports_without_opening_any() {
    assert!(serialport::available_ports().is_ok());
}

#[test]
fn tokio_runs_on_a_single_thread() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    let sum = runtime.block_on(async { 1 + 1 });

    assert_eq!(sum, 2);
}
