// Proves the binary starts and the pinned Luau links and sandboxes; drop each case once a real test covers it.

use std::process::Command;

use mlua::Lua;

#[test]
fn component_host_binary_starts_and_exits_cleanly() {
    let status = Command::new(env!("CARGO_BIN_EXE_tinypane-component-host"))
        .status()
        .unwrap();

    assert!(status.success());
}

#[test]
fn sandboxed_luau_evaluates_source() {
    let lua = Lua::new();
    lua.sandbox(true).unwrap();

    let sum: i64 = lua.load("return 1 + 1").eval().unwrap();

    assert_eq!(sum, 2);
}

#[test]
fn sandboxed_luau_has_no_file_or_process_access() {
    let lua = Lua::new();
    lua.sandbox(true).unwrap();

    let has_io: bool = lua
        .load("return io ~= nil or package ~= nil")
        .eval()
        .unwrap();

    assert!(!has_io);
}
