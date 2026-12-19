#!/usr/bin/env bash
# Runs a process of this checkout as its own dev instance, on the ports and data folder its slot was given.
# usage: bash scripts/dev.sh core [args...] | editor | env
set -euo pipefail

fail() {
  echo "dev: $1" >&2
  exit 1
}

checkout="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[ -f "$checkout/.dev.env" ] || fail ".dev.env is missing; run: bash scripts/bootstrap-worktree.sh . 0"

set -a
# shellcheck disable=SC1091
. "$checkout/.dev.env"
set +a
# The data folder is written relative so .dev.env holds no machine path; processes need it absolute.
TINYPANE_DATA_DIR="$checkout/$TINYPANE_DATA_DIR"
export TINYPANE_DATA_DIR

command="${1:-}"
[ "$#" -gt 0 ] && shift

case "$command" in
  core)
    cd "$checkout"
    exec cargo run -p tinypane-core -- "$@"
    ;;
  editor)
    cd "$checkout/editor"
    # WebView2 reads this variable; it opens the DevTools port that verification attaches to.
    export WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$TINYPANE_WEBVIEW_DEBUG_PORT"
    exec bun run tauri dev --config "{\"build\":{\"devUrl\":\"http://localhost:$TINYPANE_EDITOR_DEV_PORT\"}}" "$@"
    ;;
  env)
    env | grep -E '^(TINYPANE_|WEBVIEW2_)' | sort
    ;;
  *)
    fail "usage: dev.sh core [args...] | editor | env"
    ;;
esac
