# crates/helper

The helper: an optional, separately installed process that reads the CPU temperature
through the PawnIO driver and hands the core one number. It is the only TinyPane
process that ever runs with elevated rights, and it is installed only after the user
accepts the helper consent.

- It answers one fixed-size request with one fixed-size reply. It takes no paths, no
  commands and no configuration from its caller.
- Not here: anything the core can do unprivileged. If a reading does not need admin
  rights, it is a sensor in `crates/core`.
- Empty until the CPU temperature feature is built.
