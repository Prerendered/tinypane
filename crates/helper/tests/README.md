# helper/tests

Tests for `crates/helper`, mirroring `src/` path for path, files named `<module>_test.rs`.

- `main.rs` is the single test binary; a new file needs a `mod` line in its folder's `mod.rs`.
- Tests never need admin rights or the PawnIO driver: the driver sits behind an interface
  and tests use a fake of it.
