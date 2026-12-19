# core/src/features

One folder per domain of the core. Each has a README saying what belongs in it.

- A feature never imports another feature's internals. Work that spans features goes
  through `src/engine/`.
- OS-specific code goes in `src/platform/`, types in `src/types/`, constants in
  `src/constants/` — never inline in a feature.
- Files are `snake_case.rs`, named for the one job they do.
