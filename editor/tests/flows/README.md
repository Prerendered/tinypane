# editor/tests/flows

Flow tests for the editor, one folder per glossary domain. A flow starts where the user
starts and asserts what they would see, through the real hooks and feature logic; only
the Rust side (`@/lib/ipc`) is faked, at that boundary.
