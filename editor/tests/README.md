# editor/tests

Tests for the editor's web side, mirroring `src/` path for path
(`src/features/layout/lib/snap-to-grid.ts` → `tests/features/layout/lib/snap-to-grid.test.ts`).

- Run with `bun test`; files end in `.test.ts` or `.test.tsx`; imports use `@/`.
- `flows/<domain>/` — flow tests; `tools/` — test tooling only.
- The Rust side's tests live in `src-tauri/tests/`.
- No test file sits beside the source it tests.
