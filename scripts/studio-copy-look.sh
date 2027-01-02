#!/usr/bin/env bash
# Does a copy of each screen look like the screen? Studio copies every screen of
# a project that shows something, as its window does, and holds a picture of the
# copy against one of the screen. Each copy is taken back again.
#
#   scripts/studio-copy-look.sh PROJECT OUT_DIR [SCREEN-ID ..]
#
# Prints one line for each screen: how much of the picture differs, how many
# parts the copy names as not copied, how many changes a work order of the
# untouched copy lists, and what went wrong. The pictures, what the app said and
# the copies' source go to OUT_DIR. Exit 0: every copy is like its screen, 1:
# some are not. Runs on a hidden display. Allow a minute for each screen.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -d $here/crates ]]; then
  source_dir=$("$here/scripts/studio-source.sh")
  exec "$source_dir/scripts/studio-copy-look.sh" "$@"
fi
[ $# -ge 2 ] || { sed -n '2,13p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 2; }
name="$1"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
shift 2
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${STUDIO_TARGET:-${XDG_CACHE_HOME:-$HOME/.cache}/refugium-studio/target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}"
export STUDIO_PROJECTS="${STUDIO_PROJECTS:-${XDG_DATA_HOME:-$HOME/.local/share}/refugium-studio/projects}"
cd "$here/studio"
cargo build -q --locked -p studio-engine --bin mr-studio --example copy_look
dir="$("$CARGO_TARGET_DIR/debug/mr-studio" --project "$here" open "$name")"
# The app, where the window puts it.
run="$STUDIO_PROJECTS/.run-$name"
(cd "$dir/studio" && CARGO_TARGET_DIR="$run/target" SLINT_LIVE_PREVIEW=1 cargo build -q --locked -p studio-app)
cp "$run/target/debug/mr-studio-app" "$run/mr-studio-app.new"
mv "$run/mr-studio-app.new" "$run/mr-studio-app"
exec "$here/scripts/studio-xvfb.sh" run "$CARGO_TARGET_DIR/debug/examples/copy_look" "$dir" "$out" "$@"
