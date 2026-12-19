# scripts

Repo tooling the team and CI run. Never application code, never imported by it.

- `bootstrap-worktree.sh <path> <slot>` — makes a checkout ready: dev ports and data
  folder for its slot, dependencies, the editor's web build. Slot 0 is the main checkout.
- `dev.sh core|editor|env` — runs a process of this checkout as its own dev instance.
- `check.sh` — every check a change must pass; CI runs the same script.
- `check-structure.sh` — the structural rules no compiler checks (test tree, platform
  boundary, who may touch the serial port, the editor's single IPC file).
- `measure-budget.ps1` — measures the always-running processes against the CPU, memory
  and GPU budget.
- Shell scripts are bash (Git Bash on Windows) and exit non-zero with a one-line reason.
