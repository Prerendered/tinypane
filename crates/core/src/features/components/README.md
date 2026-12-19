# features/components

Component packages and their lifecycle (glossary: Component package, Manifest, Component, Component host, Component host link, Fault, Quarantine).

- Reads and validates packages and manifests; starts, watches and restarts the
  component host; counts faults and crashes; quarantines a component that keeps failing.
- Everything arriving from the component host is untrusted input and is validated here.
- Not here: running component code (`crates/component-host`), approving permissions
  (`permissions`), drawing (`compositor`).
