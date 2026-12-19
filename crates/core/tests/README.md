# core/tests

Tests for `crates/core`, mirroring `src/` path for path
(`src/features/screen/tile_differ.rs` → `tests/features/screen/tile_differ_test.rs`).

- `main.rs` is the single test binary. A new file needs a `mod` line in its folder's
  `mod.rs`; `scripts/check-structure.sh` fails when one is missing.
- `flows/<domain>/` — flow tests; `tools/` — test tooling only.
- No test opens a real serial port, shows a real dialog or needs admin rights.
- No inline `#[cfg(test)]` modules in `src/`.
