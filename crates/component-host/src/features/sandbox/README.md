# features/sandbox

Everything about running a component's code (glossary: Component, Draw list, Fault).

- Creates one Luau VM per component, sandboxed, with a memory limit and an interrupt
  that enforces the time limit; exposes the script API components draw with.
- Loads Luau source only, never bytecode: bytecode is not verified and can break out.
- Not here: reading package files, permissions, fetches. The core decides and sends data in.
