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

`settings.json` in the data folder is read at start. `recoveryRedrawMinutes` is the time between
two redraws of the whole picture: 1 to 1440, 0 turns it off, 60 when missing.

The exe opens the real Screen unless `TINYPANE_SCREEN=simulated` is set; `bash scripts/dev.sh core`
sets it.

Quit from the Tray icon ends it with the Screen dark. Ending the process any other way leaves the
last picture on the Screen.

The Bring-up test checks a real Screen with one command, in the repo folder, in PowerShell or a
VS Code terminal (not "Run as administrator"):

```
cargo build -p tinypane-core
.\target\debug\tinypane-core.exe bring-up-test
```

- It needs the debug build: the release exe shares the keyboard with the shell, loses the
  answers, and refuses with one line.
- At a keyboard, keys pressed before a question are thrown away; piped input is taken line by
  line.
- Its report is only shown in the window at the end. Nothing is written to the data folder or
  the log.
- `bash scripts/dev.sh core bring-up-test` runs it on the Simulated screen.
