# core/tests/tools

Test tooling only: helpers and fakes that tests share. The core never imports from here.

- One file per tool, named for what it provides; declared in `mod.rs`.
- Fakes of `platform` traits and of remote servers live here. The simulated screen does
  not: it ships in `src/features/screen/` because developers use it too.
