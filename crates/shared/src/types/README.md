# shared/src/types

Types that are serialised across a process boundary.

- One file per glossary domain (`draw_list.rs`, `local_api.rs`, …), declared in `mod.rs`.
- Every type that is deserialised from another process uses `#[serde(deny_unknown_fields)]`.
- A type only one process uses belongs in that crate's own `types/`.
