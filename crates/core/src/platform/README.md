# core/src/platform

The only folder in the core that may contain OS-specific code. Features depend on the
traits declared here; one sub-folder per OS (`windows/`) implements them.

- A trait per need: permission prompt, sensors, power events, start with Windows,
  component host confinement, data folder, process rights, helper link, Tray icon. The
  message loop, the instance lock and the Plug watch are concrete: tests can run the real ones
  safely (registering the Plug watch opens no port). Power events are the PC sleeping and
  waking; locking Windows is not listened to.
- `windows/` is reached only through `platform`'s re-exports; nothing outside this folder
  writes `windows::`.
- `#[cfg(windows)]`, Win32 calls and `unsafe` appear nowhere else in the core;
  `scripts/check-structure.sh` fails the build when they do.
- Each `unsafe` block carries a `// SAFETY:` line stating the invariant it upholds.
- Tests use fakes of these traits, so no test needs a real dialog, sensor or driver.
- The Tray icon's two pictures are drawn in code from the table in `constants/tray.rs`
  (`tray_icon_image.rs`), so there is no image file to edit.
- The process exit is the last resort of a Quit: it ends the process at once, whatever its
  threads are doing.
- The Tray icon's window is also how Windows tells the Core about sign-out, shutdown and
  installers. `WM_CLOSE` is ignored.
