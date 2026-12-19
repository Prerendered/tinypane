#!/usr/bin/env bash
# Makes a fresh checkout or worktree ready to build, test and run its own dev instance.
# usage: bash scripts/bootstrap-worktree.sh <worktree-path> <slot>
#   slot 0 is the main checkout; each worktree takes its own slot from 1 up.
set -euo pipefail

fail() {
  echo "bootstrap-worktree: $1" >&2
  exit 1
}

[ "$#" -eq 2 ] || fail "usage: bootstrap-worktree.sh <worktree-path> <slot>"
worktree_argument="$1"
slot="$2"

case "$slot" in
  '' | *[!0-9]*) fail "slot must be a whole number from 0 to 99, got '$slot'" ;;
esac
[ "$slot" -le 99 ] || fail "slot must be a whole number from 0 to 99, got '$slot'"

[ -d "$worktree_argument" ] || fail "worktree path '$worktree_argument' does not exist"
worktree="$(cd "$worktree_argument" && pwd)"
main_checkout="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

[ -f "$worktree/Cargo.toml" ] || fail "'$worktree' is not a TinyPane checkout (no Cargo.toml)"
command -v cargo >/dev/null 2>&1 || fail "cargo is not on PATH (install rustup; the toolchain is pinned in rust-toolchain.toml)"
command -v bun >/dev/null 2>&1 || fail "bun is not on PATH"

# Untracked files a worktree needs from the main checkout. None today: TinyPane has no
# secrets in the repo folder, and the token is generated per data folder at first run.
untracked_files=()
for file in ${untracked_files[@]+"${untracked_files[@]}"}; do
  [ -f "$main_checkout/$file" ] || fail "'$file' is missing from the main checkout"
  git -C "$worktree" check-ignore -q "$file" || fail "'$file' is not gitignored; the worktree could not be removed"
  mkdir -p "$(dirname "$worktree/$file")"
  cp "$main_checkout/$file" "$worktree/$file"
done

# Each checkout gets its own ports and data folder, so dev instances never collide with
# each other or with a TinyPane the user has installed (which uses 47800).
api_port=$((47810 + slot))
editor_dev_port=$((1420 + slot * 10))
webview_debug_port=$((9222 + slot))

git -C "$worktree" check-ignore -q .dev.env || fail ".dev.env is not gitignored"
git -C "$worktree" check-ignore -q .dev-data/ || fail ".dev-data is not gitignored"
mkdir -p "$worktree/.dev-data"
cat >"$worktree/.dev.env" <<ENV
# Written by scripts/bootstrap-worktree.sh for slot $slot; loaded by scripts/dev.sh.
TINYPANE_SCREEN=simulated
TINYPANE_API_PORT=$api_port
TINYPANE_DATA_DIR=.dev-data
TINYPANE_EDITOR_DEV_PORT=$editor_dev_port
TINYPANE_WEBVIEW_DEBUG_PORT=$webview_debug_port
ENV

(cd "$worktree" && cargo fetch --locked) || fail "cargo fetch --locked failed"
(cd "$worktree/editor" && bun install --frozen-lockfile) || fail "bun install --frozen-lockfile failed"
# The editor's Rust side embeds editor/dist at compile time, so it must exist before cargo builds the workspace.
(cd "$worktree/editor" && bun run build) || fail "editor web build failed"

echo "bootstrap-worktree: $worktree ready on slot $slot (api $api_port, editor dev $editor_dev_port, webview debug $webview_debug_port)"
