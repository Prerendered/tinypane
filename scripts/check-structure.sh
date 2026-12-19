#!/usr/bin/env bash
# Fails when code breaks a structural rule no compiler or linter checks.
# usage: bash scripts/check-structure.sh
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
violations=0

report() {
  echo "check-structure: $1" >&2
  violations=$((violations + 1))
}

# Lists tracked and new files matching the given pathspecs, so the check also sees uncommitted work.
list_files() {
  git ls-files --cached --others --exclude-standard -- "$@"
}

# 1. Every mirrored Rust test file is declared, or Cargo silently never runs it.
while IFS= read -r test_file; do
  folder="$(dirname "$test_file")"
  module="$(basename "$test_file" .rs)"
  if [ -f "$folder/mod.rs" ]; then parent="$folder/mod.rs"; else parent="$folder/main.rs"; fi
  grep -Eq "^(pub )?mod $module;" "$parent" 2>/dev/null || report "$test_file is not declared in $parent"
done < <(list_files 'crates/*/tests/**/*_test.rs' 'crates/*/tests/*_test.rs' 'editor/src-tauri/tests/**/*_test.rs' 'editor/src-tauri/tests/*_test.rs')

# 2. Tests live in the tests tree, never inline.
while IFS= read -r source_file; do
  grep -q 'cfg(test)' "$source_file" && report "$source_file has an inline test module; move it to the crate's tests/"
done < <(list_files 'crates/*/src/**/*.rs' 'crates/*/src/*.rs' 'editor/src-tauri/src/**/*.rs' 'editor/src-tauri/src/*.rs')
while IFS= read -r test_file; do
  report "$test_file sits beside its source; move it to editor/tests/"
done < <(list_files 'editor/src/**/*.test.ts' 'editor/src/**/*.test.tsx')

# 3. OS-specific code and unsafe stay behind the platform interfaces.
while IFS= read -r source_file; do
  case "$source_file" in
    crates/core/src/platform/* | crates/helper/src/platform/* | crates/component-host/src/platform/*) continue ;;
  esac
  grep -Eq 'cfg\((windows|unix|target_os|target_family)|allow\(unsafe_code\)|(^|[^a-z_])(windows|windows_sys|winreg|winapi)::' "$source_file" &&
    report "$source_file has OS-specific code or unsafe outside a platform/ folder"
done < <(list_files 'crates/*/src/**/*.rs' 'crates/*/src/*.rs')

# 4. Only the screen feature may touch the serial port.
while IFS= read -r source_file; do
  case "$source_file" in
    crates/core/src/features/screen/*) continue ;;
  esac
  grep -q 'serialport' "$source_file" && report "$source_file uses the serial port outside crates/core/src/features/screen/"
done < <(list_files 'crates/*/src/**/*.rs' 'crates/*/src/*.rs' 'editor/src-tauri/src/**/*.rs' 'editor/src-tauri/src/*.rs')

# 5. Component code runs only in the component host.
for manifest in crates/shared/Cargo.toml crates/core/Cargo.toml crates/helper/Cargo.toml editor/src-tauri/Cargo.toml; do
  grep -q '^mlua' "$manifest" && report "$manifest depends on mlua; only crates/component-host may run component code"
done

# 6. The editor's web side reaches its Rust side through one file, and never the network.
while IFS= read -r source_file; do
  case "$source_file" in
    editor/src/lib/ipc.ts) continue ;;
  esac
  grep -Eq "(^|[^a-zA-Z])invoke\(|from '@tauri-apps/api/core'" "$source_file" && report "$source_file calls invoke(); only editor/src/lib/ipc.ts may"
  grep -Eq '(^|[^a-zA-Z.])fetch\(|XMLHttpRequest|WebSocket\(|EventSource\(' "$source_file" && report "$source_file opens a network connection; the editor's web side talks only to its Rust side"
done < <(list_files 'editor/src/**/*.ts' 'editor/src/**/*.tsx')

# 7. The core's features never import each other's internals; the engine wires them.
while IFS= read -r source_file; do
  feature="$(echo "$source_file" | cut -d/ -f5)"
  foreign="$(grep -Eo 'crate::features::[a-z_]+' "$source_file" | sort -u | grep -v "^crate::features::$feature\$" | tr '\n' ' ' || true)"
  [ -z "$foreign" ] || report "$source_file imports ${foreign% }; features talk through crates/core/src/engine/"
done < <(list_files 'crates/core/src/features/**/*.rs')

if [ "$violations" -gt 0 ]; then
  echo "check-structure: $violations violation(s)" >&2
  exit 1
fi
echo "check-structure: ok"
