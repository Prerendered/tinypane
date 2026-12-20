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
A value that is not a whole number in that range is replaced by 60 and logged.

The exe opens the real Screen unless `TINYPANE_SCREEN=simulated` is set; `bash scripts/dev.sh core`
sets it.

On the Simulated screen the Core takes `--at <seconds> <action> [value]`, as often as needed.
Each action happens that many seconds (decimals allowed) after the Core started, in order of
time, and with equal times in the order typed. Without `stop` the Core runs until it is ended.
The real Screen refuses `--at` with one line, before anything is opened.

| Action | What happens |
|---|---|
| `picture <file.png>` | waits until the Core has sent what it had to send, then saves the picture, replacing the file |
| `unplug` | the Screen loses its cable and power; the Core notices at once and searches |
| `replug <port name>` | plugged in again under that name, powered on afresh; the Core connects at once and draws everything again |
| `port-busy` | another program takes the port; the Core notices at its next connect, so add a `replug` or a `resume` |
| `port-free` | that program lets go; the Core finds out at its next search, or at once after a `replug` |
| `sleep` | the PC goes to sleep: the Core makes the Screen Dark and closes the port, then the port is gone |
| `resume` | the PC wakes: the port is back, then the Core lights the Screen and draws everything again |
| `stop` | the Core quits as from the Tray icon, exit code 0 |

The picture is what the Screen holds in its memory, so it does not show that the backlight is
off; the log line of each action says it. A relative path counts from the checkout. `.dev-data/`
is gitignored. A snapshot, which takes well under a second once built:

```
bash scripts/dev.sh core --at 0 picture .dev-data/start.png --at 0 stop
```

Port busy on a running Core (it tries at 1, 3 and 7 s; the last try finds the port free):

```
bash scripts/dev.sh core --at 1 port-busy --at 1 replug SIM2 --at 4 port-free --at 10 picture .dev-data/back.png --at 10 stop
```

After every run on the Simulated screen the last line on stderr holds the pixel byte count and the
protocol violation count. Quit from the Tray icon prints it too; Ctrl+C and the end of the Quit
time limit end the Core at once without it. An action due while the Core is quitting still runs,
so a `picture` then may show the dark Screen.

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
  line, and a line at the start says so.
- Its report is only shown in the window at the end. Nothing is written to the data folder or
  the log.
- `bash scripts/dev.sh core bring-up-test` runs it on the Simulated screen.
