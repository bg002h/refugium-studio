#!/usr/bin/env bash
# Refugium Studio: change the look, words and wiring of mr-gui by clicking.
#
#   scripts/studio.sh [--project NAME] [--screen ID]   open Studio (project "trial")
#   scripts/studio.sh cli [--project NAME] COMMAND ..  the same edits from a terminal
#
# Your edits go to a project of their own.
# Your installed wallet, its settings and its profiles are never touched.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -d $here/crates ]]; then
  source_dir=$("$here/scripts/studio-source.sh")
  exec "$source_dir/scripts/studio.sh" "$@"
fi
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${STUDIO_TARGET:-${XDG_CACHE_HOME:-$HOME/.cache}/refugium-studio/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export STUDIO_PROJECTS="${STUDIO_PROJECTS:-${XDG_DATA_HOME:-$HOME/.local/share}/refugium-studio/projects}"
unset SLINT_LIVE_PREVIEW STUDIO_NOT_DRAWN STUDIO_NOW STUDIO_TERMINAL
# The commands Studio prints go through this script, from any folder.
q() { printf "'%s'" "${1//\'/\'\\\'\'}"; }
STUDIO_CLI="STUDIO_PROJECTS=$(q "$STUDIO_PROJECTS") $(q "$here/scripts/studio.sh") cli"
export STUDIO_CLI

build() {
  if ! (cd "$here/studio" && cargo build -q --locked "$@"); then
    echo "Studio could not be built; the lines above say why." >&2
    exit 1
  fi
}

if [ "${1:-}" = cli ]; then
  shift
  name=trial
  if [ "${1:-}" = --project ]; then name="$2"; shift 2; fi
  build -p studio-engine
  bin="$CARGO_TARGET_DIR/debug/mr-studio"
  # Help only reads: it makes or opens no project.
  case "${1:-}" in -h | --help | help) exec "$bin" --help ;; esac
  dir="$("$bin" --project "$here" open "$name")"
  # Some commands show the app for a moment (a copy, the pictures of an export).
  # They show it on a hidden display: a command never opens a window on yours.
  unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
  for a in "$@"; do
    case "$a" in
      copy-screen | todo | work-order | hand-over)
        exec "$here/scripts/studio-xvfb.sh" run "$bin" --project "$dir" "$@"
        ;;
    esac
  done
  exec "$bin" --project "$dir" "$@"
fi

# Dragging art from one window to the other needs window places, which only an
# X11 display (XWayland too) gives.
if [ -z "${DISPLAY:-}" ]; then
  echo "Studio needs a desktop: DISPLAY is not set. (Under Xvfb, see studio/README.md.)" >&2
  exit 1
fi
unset WAYLAND_DISPLAY WAYLAND_SOCKET
echo "Starting Studio. The first start builds it, which takes some minutes."
build -p studio-engine -p studio-window
exec "$CARGO_TARGET_DIR/debug/mr-studio-window" --repo "$here" "$@"
