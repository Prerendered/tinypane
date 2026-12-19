# src-tauri/src/commands

The editor's Rust side: one module per domain, named like its `editor/src/features/`
folder, so a feature's commands are found by name on both sides.

- Every command is `<verb>_<noun>_command`, returns `Result<T, CommandError>` and never
  panics. Its name is listed in `editor/src/constants/ipc.ts`.
- A command only validates its arguments and calls the Local API. The editor has no
  private channel to the core: anything it can do, a script with the token can do.
- The token is read here and never sent to the web side.
- Long work reports progress with events; a command never blocks the window.
