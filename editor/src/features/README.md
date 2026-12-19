# src/features

One folder per domain of the editor (`gallery/`, `layout/`, `preview/`, `permissions/`, …),
named after the glossary. A folder holds `components/`, `hooks/` and `lib/` as it needs
them, and its own README.

- Imports go one way: `app.tsx` → `features/` → `components/ui`, `hooks`, `lib`,
  `types`, `constants`. A feature never imports another feature's internals.
- Code used by three or more features moves to `src/lib/` or `src/components/ui/`.
- Each domain has a matching module in `src-tauri/src/commands/`.
