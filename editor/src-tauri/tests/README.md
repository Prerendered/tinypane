# src-tauri/tests

Tests for the editor's Rust side, mirroring `src/` path for path
(`src/commands/layout.rs` → `tests/commands/layout_test.rs`).

- `main.rs` is the single test binary; a new file needs a `mod` line in its folder's `mod.rs`.
- Commands are tested as plain functions against a Local API served by the real core
  code on an ephemeral port, never against a mock of the API.
- Needs `editor/dist` to exist: run `bun run build` in `editor/` first.
