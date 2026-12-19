# core/src/types

Types only the core uses, one file per glossary domain (`screen.rs`, `layout.rs`, …),
declared in `mod.rs`. Types that cross a process boundary live in
`crates/shared/src/types/`. Error enums stay with the module that returns them.
