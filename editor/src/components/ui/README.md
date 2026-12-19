# src/components/ui

Shared visual primitives only (button, dialog, field, …): no data, no domain knowledge.

- One component per file, kebab-case file, named export, props type above the component.
- Styled with Tailwind classes and the tokens in `src/app.css`; no inline styles.
- A component that knows about pages, components or permissions belongs in a feature.
