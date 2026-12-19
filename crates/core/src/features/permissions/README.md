# features/permissions

Permissions (glossary: Permission, Grant, Permission prompt, Helper consent).

- The grant store, the prompt queue and the rules for when a prompt may be shown.
- A grant is created only by the user answering a permission prompt drawn by the core.
  No Local API call, file drop or component message can create or widen one.
- Not here: the dialog itself (`platform`), enforcing a permission at use
  (`fetch`, `data_sources`).
