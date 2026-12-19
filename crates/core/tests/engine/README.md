# core/tests/engine

Tests for `src/engine/`: start-up, settings, the log and how messages are handled. One file
per module, `<module>_test.rs`, declared in `mod.rs`.

- The core runs inside the test, on the simulated screen, with fakes of the OS services and
  a temp data folder; never with the user's own.
