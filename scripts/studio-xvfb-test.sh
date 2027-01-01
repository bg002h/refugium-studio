#!/usr/bin/env bash
# Feed the wait helper the lines that reach the log between two status updates.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
export STUDIO_XVFB_DIR
STUDIO_XVFB_DIR="$(mktemp -d)"
trap 'rm -r -- "$STUDIO_XVFB_DIR"' EXIT
echo "$$" >"$STUDIO_XVFB_DIR/studio.pid"
log=$STUDIO_XVFB_DIR/log
check_wait() {
    local expect=$1
    shift
    printf '%s\n' "$@" >"$log"
    (sleep 1; echo "$expect" >>"$log") &
    local writer=$! said
    said="$(timeout 5 "$here"/studio-xvfb.sh wait)" || return 1
    wait "$writer"
    if [[ $said != "$expect" ]]; then
        echo "Before $expect the helper returned '$said'." >&2
        return 1
    fi
}
failed=0
check_wait 'Ready. Click a part.' 'Made the project.' 'Error watching for xdg desktop settings: no bus' || failed=1
check_wait 'Undone.' 'Working…' 'labels: done' 'review: done' || failed=1
check_wait 'Ready.' 'panel: new' 'libEGL warning' || failed=1
exit "$failed"
