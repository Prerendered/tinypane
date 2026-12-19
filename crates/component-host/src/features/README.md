# component-host/src/features

One folder per domain of the component host.

- `sandbox/` runs component code; `core_link/` exchanges messages with the core.
- A folder never imports another folder's internals: `core_link` hands messages to
  `sandbox` through the types in `crates/shared`.
- Types go in `src/types/`, limits in `src/constants/`, never inline here.
