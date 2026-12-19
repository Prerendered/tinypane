# editor

The editor: the desktop app where a user arranges components on pages and sees a live
preview. It is a Tauri app (Rust + a React web side) and runs only while its window is open.

- `src/` — the web side (React, TypeScript, Tailwind). `src-tauri/` — the Rust side.
  `tests/` — tests for the web side; the Rust side's tests are in `src-tauri/tests/`.
- The editor has no private channel to the core. Its Rust side calls the same Local API
  developers use, with the same token; its web side calls only its Rust side.
- Commands: `bun run check` (lint + format), `bun run typecheck`, `bun test`,
  `bun run build`; run the app with `bash scripts/dev.sh editor` from the repo root.
