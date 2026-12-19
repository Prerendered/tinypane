# core/tests/platform

Tests for `src/platform/`. One file per module, `<module>_test.rs`, declared in `mod.rs`.

- Only what is safe to do for real on any PC: files in a temp folder, a lock, the message
  loop, pure helpers.
- Not here: a real dialog, tray icon, sleep or admin right. Those are checked by hand.
