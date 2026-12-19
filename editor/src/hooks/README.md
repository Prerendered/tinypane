# src/hooks

Cross-cutting hooks only, one per file, named `use-<thing>.ts`. Each returns an object
with an explicit type.

- A hook that serves one feature lives in that feature's `hooks/`.
- Hooks get data through `@/lib/ipc`, never through `invoke()` or `fetch()`.
