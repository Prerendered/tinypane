# core/src/platform/windows

The Windows side of every interface in `platform/`; the only place `windows::` calls appear.

- Files with `unsafe` start with `#![allow(unsafe_code)]`, and each block has a `// SAFETY:` line.
- No `windows` crate type appears in a public signature; errors become `std::io::Error`.
- Reached only through the re-exports in `platform/mod.rs`.
