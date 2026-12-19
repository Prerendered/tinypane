# shared/src/constants

Constants more than one process needs: wire limits, protocol versions, names.

- One file per glossary domain (`app.rs`, `local_api.rs`, …), declared in `mod.rs`.
- Each constant carries a doc comment saying why it has that value.
- A constant only one process reads belongs in that crate's own `constants/`.
