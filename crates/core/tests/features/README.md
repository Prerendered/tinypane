# core/tests/features

Tests for `src/features/`, one folder per domain with the same name, one file per module:
`<module>_test.rs`, declared in the folder's `mod.rs`.

- A test here drives one module through its public functions.
- Not here: a test that needs several features or the running core; that is a flow
  (`tests/flows/`).
