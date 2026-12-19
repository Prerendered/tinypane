# TinyPane

An open, lightweight platform for small USB status screens: a background core that draws
to the screen, a desktop editor where you add components, and a local API and component
format for developers.

**Status: early scaffold. Nothing here drives a screen yet.**

Supported screen (planned): the Turmo 3.5" USB screen (320×480, USB id `1A86:5722`).
Windows 11 first.

## What it is built to be

- **Negligible.** With the editor closed, the always-running processes together stay
  under 0.5 % CPU and 50 MB of memory, and use no GPU.
- **Stable.** No component, API client, unplug or sleep can take the core down.
- **Secure.** Nothing runs as admin. Components are sandboxed and get only the
  permissions you approved. The API listens on this PC only and needs a token.
- **Open.** MIT licensed. The editor uses the same API developers get.

## Setup

Requirements: [rustup](https://rustup.rs) (the Rust version is pinned in
`rust-toolchain.toml` and installs itself), [Bun](https://bun.sh), Git Bash on Windows,
and the Visual Studio C++ build tools.

```bash
bash scripts/bootstrap-worktree.sh . 0   # dependencies, dev ports, the editor's web build
bash scripts/check.sh                    # every check CI runs
bash scripts/dev.sh core                 # run the core against the simulated screen
bash scripts/dev.sh editor               # run the editor
```

`cargo build` and `cargo test` at the root cover the always-running processes;
add `--workspace` to include the editor.

## Project structure

```
crates/
├── shared/           types and constants that cross a process boundary
├── core/             the always-running process: screen, drawing, Local API, permissions
├── component-host/   the child process that runs component code in sandboxed Luau VMs
└── helper/           the optional privileged CPU temperature helper
editor/
├── src/              the editor's web side (React, TypeScript)
├── src-tauri/        the editor's Rust side (Tauri commands that call the Local API)
└── tests/            tests for the web side
components/           the component packages that ship with TinyPane
docs/                 documentation, including the screen protocol
scripts/              repo tooling: bootstrap, checks, budget measurement
.mcp.json             MCP servers used to verify the running editor
```

Rules that hold everywhere:

- **One-way imports.** In a crate: `main` → `engine` → `features/<domain>` → `platform`,
  `lib`, `types`, `constants`. In the editor's web side: `app.tsx` → `features/<domain>` →
  `components/ui`, `hooks`, `lib`, `types`, `constants`. A feature never imports another
  feature's internals.
- **Types and constants have one home.** `src/types/<domain>` and `src/constants/<domain>`
  of the crate or app that owns them; anything crossing a process boundary lives in
  `crates/shared`. None are declared inline in feature code.
- **Tests live in a separate tree** that mirrors `src/`: `crates/<name>/tests/`,
  `editor/src-tauri/tests/`, `editor/tests/`. Each has `flows/` for flow tests and
  `tools/` for test tooling. No test sits beside or inside the source it tests.
- **OS-specific code** stays in a crate's `src/platform/` folder, behind interfaces.
- **Only `crates/core/src/features/screen/` touches the USB port**, and only
  `crates/component-host` runs component code.
- Every folder with a role has a short README saying what belongs in it.

## Licence

MIT — see [LICENSE](LICENSE). Dependencies are checked against an allow-list
(`deny.toml`, `editor/scripts/check-licenses.ts`).

The screen driver is written from protocol facts; no code is taken from GPL projects.
See [docs/screen-protocol.md](docs/screen-protocol.md).
