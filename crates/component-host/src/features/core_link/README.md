# features/core_link

The component host's end of the component host link (glossary: Component host link).

- Reads messages from stdin, writes messages to stdout, one length-prefixed frame each.
- stdout carries frames only. Diagnostics go to stderr, which the core logs.
- Not here: the message types (`crates/shared/src/types/`) and anything about Luau.
