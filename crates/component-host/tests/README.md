# component-host/tests

Tests for `crates/component-host`, mirroring `src/` path for path
(`src/features/sandbox/limits.rs` → `tests/features/sandbox/limits_test.rs`).

- `main.rs` is the single test binary; a new file needs a `mod` line in its folder's `mod.rs`.
- Hostile-script cases (endless loop, memory hog, sandbox escape attempts) belong here,
  run against the library, not a spawned process.
