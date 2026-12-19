# src-tauri/src/types

Types only the editor's Rust side declares, one file per glossary domain, declared in
`mod.rs`. Types sent to the web side serialise in camelCase and are mirrored once in
`editor/src/types/`. Local API payloads come from `crates/shared`, not from here.
