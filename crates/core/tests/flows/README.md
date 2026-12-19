# core/tests/flows

Flow tests, one folder per glossary domain (`flows/screen/`, `flows/permissions/`, …).

- A flow starts where the user or an API client starts and asserts what ends up on the
  simulated screen or in a Local API response, through the real engine and features.
- Only true externals are faked, at their boundary: the screen (the simulated screen),
  OS services (fakes of the `platform` traits) and remote servers.
- A flow that needs the component host starts the real binary; run tests from the
  repo root (`cargo test`) so Cargo builds it first.
- Every flow uses an ephemeral port and a temp data folder, never fixed ones.
