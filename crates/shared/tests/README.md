# shared/tests

Tests for `crates/shared`, mirroring `src/` path for path: `src/types/draw_list.rs` is
tested by `tests/types/draw_list_test.rs`.

- `main.rs` is the single test binary. A new file needs a `mod` line in its folder's
  `mod.rs`; `scripts/check-structure.sh` fails when one is missing.
- No inline `#[cfg(test)]` modules in `src/`.
