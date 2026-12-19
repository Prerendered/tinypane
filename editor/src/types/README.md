# src/types

Every type of the web side except a component's own props, one file per glossary domain
(`layout.ts`, `component.ts`, …), kebab-case.

- A type that mirrors a Rust type keeps the same field names (the Rust side serialises
  in camelCase) and is declared once, here.
- Import with `@/types/<domain>`. Never declare a domain type inside a feature.
