// Proves the helper binary builds and starts; replace with real tests when the helper gains behaviour.

use std::process::Command;

#[test]
fn helper_binary_starts_and_exits_cleanly() {
    let status = Command::new(env!("CARGO_BIN_EXE_tinypane-helper"))
        .status()
        .unwrap();

    assert!(status.success());
}
