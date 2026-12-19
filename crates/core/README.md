# crates/core

The core: the one always-running process. It finds the screen, owns the USB port, turns
draw lists into frames, sends only the pixels that changed, supervises the component
host, shows permission prompts and serves the Local API. It never runs as admin.

- `src/main.rs` starts it; `src/engine/` is the single task that owns all mutable state
  and is the only place that wires features together.
- `src/features/<domain>/` — one folder per domain; `src/platform/` — every OS-specific
  call, behind interfaces; `src/types/`, `src/constants/` — one file per glossary domain.
- Imports go one way: `main` → `engine` → `features` → `platform`, `types`, `constants`.
- It must stay small: no browser engine, no GPU, no always-on timers faster than a
  visible component needs. Every addition is measured with `scripts/measure-budget.ps1`.

## Running it from a terminal

The release exe has no console, so a shell does not wait for it. Use
`tinypane-core ... | Out-Host` in PowerShell (it also sets `$LASTEXITCODE`) or
`start /wait tinypane-core ...` in cmd; Git Bash waits by itself. The log is `logs/core.log`
in the data folder.
