# src/lib

Cross-cutting code used by three or more features, plus two fixed files.

- `result.ts` — the Result type every fallible function returns.
- `ipc.ts` — the only file that calls Tauri's `invoke()`. Features call its typed
  functions; one function per Rust command.
- Not here: anything one feature owns (it stays in that feature's `lib/`), and any
  direct call to the Local API. The web side never talks to the core; the Rust side does.
