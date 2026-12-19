# core/src/platform

The only folder in the core that may contain OS-specific code. Features depend on the
traits declared here; one sub-folder per OS (`windows/`) implements them.

- A trait per need: permission prompt, sensors, power events, start with Windows,
  component host confinement, data folder, process rights, helper link. The message loop,
  the instance lock and the Plug watch are concrete: tests can run the real ones safely
  (registering the Plug watch opens no port).
- `windows/` is reached only through `platform`'s re-exports; nothing outside this folder
  writes `windows::`.
- `#[cfg(windows)]`, Win32 calls and `unsafe` appear nowhere else in the core;
  `scripts/check-structure.sh` fails the build when they do.
- Each `unsafe` block carries a `// SAFETY:` line stating the invariant it upholds.
- Tests use fakes of these traits, so no test needs a real dialog, sensor or driver.
