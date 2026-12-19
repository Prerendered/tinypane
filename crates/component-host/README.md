# crates/component-host

The component host: a child process of the core that runs each component's Luau code in
its own sandboxed VM and sends the core draw lists. It is where code from strangers runs,
so it holds nothing worth stealing and can do nothing but compute.

- It talks only to the core, over its own stdin and stdout. It opens no file, socket,
  port or window, and has no dependency that could.
- `src/features/sandbox/` — VM creation, limits, the script API. `src/features/core_link/` —
  the message loop with the core.
- Not here: rendering, permissions, fetches and sensors. The core does those and sends
  the results in.
