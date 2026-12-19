# core/tests/constants

Tests for `src/constants/`: rules a table of values must keep, such as protocol values being
marked as unconfirmed. One file per constants file, `<domain>_test.rs`, declared in `mod.rs`.

- A value itself is not tested again; the code that uses it is.
