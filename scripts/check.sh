#!/usr/bin/env bash
# Runs every check a change must pass, in the order that fails fastest. CI runs the same script.
# usage: bash scripts/check.sh
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

step() {
  echo
  echo "== $1"
}

step "structure"
bash scripts/check-structure.sh

step "editor: lint, format, types, tests, licences, advisories"
(
  cd editor
  bun install --frozen-lockfile
  bun run check
  bun run typecheck
  bun test
  bun run licenses
  bun audit
  # The editor's Rust side embeds editor/dist at compile time.
  bun run build
)

step "rust: format"
cargo fmt --all --check

step "rust: lint"
cargo clippy --workspace --all-targets --locked -- -D warnings

step "rust: tests"
cargo test --workspace --locked

step "rust: licences, advisories, sources"
if cargo deny --version >/dev/null 2>&1; then
  cargo deny check
elif [ "${CI:-}" = "true" ]; then
  echo "check: cargo-deny is required in CI" >&2
  exit 1
else
  echo "check: cargo-deny is not installed; SKIPPED here, enforced in CI" >&2
fi

echo
echo "check: ok"
