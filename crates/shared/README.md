# crates/shared

Types and constants that cross a process boundary: Local API payloads, the component host
link, the helper link. Every process depends on this crate, so both ends of a link compile
against one declaration.

- `src/types/<domain>.rs`, `src/constants/<domain>.rs` — one file per glossary domain.
- Not here: anything only one process uses (that crate's own `types/` and `constants/`),
  and any behaviour beyond encoding and decoding these shapes.
- No dependency on tokio, axum, mlua or any OS API: the component host links this crate.
