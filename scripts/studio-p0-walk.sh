#!/usr/bin/env bash
# The Studio window's P0 walk: the Warned dialog, the core work order, the
# promote button and Review, worked with real clicks on a hidden display.
#
#   scripts/studio-p0-walk.sh <out dir>
#
# <out dir> must be empty or not there. It gets the hidden display's files, a
# project of its own (p0-walk) and a picture of each step (step-N.png).
# STUDIO_TARGET keeps a build folder between runs; else it is <out dir>/target.
# Each step is judged from the project's files and the window's log, never
# from a picture, and prints "ok walk: N" or "FAIL walk: N".
# Exit 0: all pass. 1: a step failed. 2: bad usage. 3: the walk cannot run.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Where to click, on the 2400x1300 display (read from `studio-xvfb.sh shot`).
SEARCH="163 114"          # "Find a screen"
FOUND="120 163"           # the first screen found
TAB_PART="389 116"
TAB_SCREEN="567 116"
TAB_REVIEW="686 116"
APP_BUTTON="2233 298"     # Send's Cancel button, in the app
APP_HEADING="1233 139"    # Send's heading, in the app
BUTTON_WORDS="690 595"    # its words box, while the words are in other places
BUTTON_CHANGE="421 658"   # "Change it here"
AFTER_WORDS="690 645"     # the same box, once the words are only here
AFTER_CHANGE="432 709"    # "Change the words"
HEADING_WORDS="690 610"   # the heading's words are the core's: a note stands above
WORK_ORDER="448 672"      # "Write a core work order", with "Details" closed
MAKE="306 545"            # "Make it anyway", on a one-finding dialog
CANCEL="408 545"
MAKE_PROMOTE="306 577"    # the same, on the taller promote dialog
MAKE_KEEP="306 553"       # and on the "Keep it" dialog
PROMOTE="458 401"         # "Put it in the app's own screens"
KEEP="385 234"
PUT_BACK="472 234"
# The words the walk types, and the files it touches.
SEND_FILE=crates/mr-gui-ui/ui/round/send.slint
FREE_FILE=crates/refugium-words/src/shell.rs
CORE_FILE=crates/refugium-view/src/p0_fixture.rs
PROMOTED="Put the screen “Walk screen” in the app's own screens"

if [ $# -ne 1 ] || [ -z "$1" ]; then
  echo "usage: scripts/studio-p0-walk.sh <out dir>" >&2
  exit 2
fi
if [ -e "$1" ] && { [ ! -d "$1" ] || [ -n "$(ls -A "$1")" ]; }; then
  echo "$1 is not an empty folder." >&2
  exit 2
fi
mkdir -p "$1" || exit 3
out="$(cd "$1" && pwd)"
export STUDIO_XVFB_DIR="$out/xvfb" STUDIO_PROJECTS="$out/projects" STUDIO_BUILDS="$out/builds"
export STUDIO_TARGET="${STUDIO_TARGET:-$out/target}"
project="$STUDIO_PROJECTS/p0-walk"
log="$STUDIO_XVFB_DIR/log"

x() { "$here/scripts/studio-xvfb.sh" "$@"; }
cli() { "$here/scripts/studio.sh" cli --project p0-walk "$@"; }
cannot() { echo "The walk cannot run: $1" >&2; exit 3; }

# Until the window's last line is not one of work still going on.
settle() {
  local i last
  for i in $(seq 1200); do
    sleep 1
    last="$(grep -v -e '^MESA' -e '^panel: ' -e '^labels: ' "$log" | tail -n 1)"
    case "$last" in *… | "Starting Studio"* | "The project"* | "") ;; *) return 0 ;; esac
  done
  return 1
}
click() { x click $1 >/dev/null; }
retype() { click "$1"; x key ctrl+a >/dev/null; x type "$2"; }
mark() { since=$(($(wc -l <"$log") + 1)); }
said() { tail -n "+$since" "$log" | grep -c -- "$1"; }
# Wait for a line since the mark; false when it does not come.
await() {
  local i
  for i in $(seq "${2:-120}"); do
    [ "$(said "$1")" -gt 0 ] && return 0
    sleep 1
  done
  return 1
}
# Wait until the part panel has been drawn anew since the mark, with its
# labels in place (they move the boxes), so that what
# is typed next goes into the box that is there now.
panel() {
  await '^panel: ' 60 || return 1
  await '^labels: ' 60 || return 1
  sleep 1
}
records() { cli overrides --json | jq length; }
sum() { sha256sum "$project/$1" | cut -d' ' -f1; }
show() { # open a screen by the name typed in "Find a screen"
  retype "$SEARCH" "$1"
  click "$FOUND"
}
review() { # open Review again and wait for all its lines
  click "$TAB_PART"
  mark
  click "$TAB_REVIEW"
  await '^review: Core work orders: '
}

failed=0
verdict() { # step, then what failed (nothing: it passed)
  x shot "$out/step-$1.png"
  if [ -z "$2" ]; then
    echo "ok walk: $1"
  else
    echo "FAIL walk: $1"
    echo "  step $1:$2" >&2
    failed=1
  fi
}

# The project, its new screen and a file of the core, all before the start.
cli new-screen "Walk screen" >"$out/cli.log" 2>&1 || cannot "see $out/cli.log"
printf 'pub const P0_FIXTURE: &str = "Send";\n' >"$project/$CORE_FILE"
started="$(x start --project p0-walk 2>&1)" || cannot "$started"
case "$started" in *"It is already running."*) cannot "it is already running." ;; esac
trap 'x stop' EXIT
for _ in $(seq 1800); do
  grep -q '^Ready\.' "$log" && break
  sleep 1
done
grep -q '^Ready\.' "$log" || cannot "Studio did not get ready: see $log"
settle

# 1. A Warned edit asks, and is not made without a reason.
bad=
show send
settle
mark
click "$APP_BUTTON"
panel || bad="$bad no panel;"
settle
was="$(sum $SEND_FILE)"
mark
retype "$BUTTON_WORDS" Stop
click "$BUTTON_CHANGE"
await '^dialog: open ' 60 || bad="$bad no dialog;"
click "$MAKE"
sleep 3
[ "$(said '^dialog: made')" = 0 ] || bad="$bad made with no reason;"
[ "$(said '^! Not made:')" = 0 ] || bad="$bad refused behind the dialog;"
[ "$(cli overrides --json | jq -c .)" = "[]" ] || bad="$bad a record;"
[ "$(sum $SEND_FILE)" = "$was" ] || bad="$bad the file changed;"
verdict 1 "$bad"

# 2. With a reason typed (the keys are already in its field) it is made.
bad=
x type "walk reason"
mark
click "$MAKE"
await '^dialog: made' || bad="$bad not made;"
panel || bad="$bad no panel;"
settle
[ "$(records)" = 1 ] || bad="$bad not one record;"
[ "$(cli overrides --json | jq -r '.[0].via')" = window ] || bad="$bad not via the window;"
[ "$(sum $SEND_FILE)" != "$was" ] || bad="$bad the file did not change;"
verdict 2 "$bad"

# 3. Cancel writes nothing, and the next dialog has no reason of the last one.
bad=
was="$(sum $SEND_FILE)"
mark
retype "$AFTER_WORDS" Halt
click "$AFTER_CHANGE"
await '^dialog: open ' 60 || bad="$bad no dialog;"
click "$MAKE"
sleep 3
[ "$(said '^dialog: made')" = 0 ] || bad="$bad a reason was kept;"
x type "walk reason"
click "$CANCEL"
await '^dialog: cancelled' 30 || bad="$bad not cancelled;"
settle
[ "$(records)" = 1 ] || bad="$bad a new record;"
[ "$(sum $SEND_FILE)" = "$was" ] || bad="$bad the file changed;"
verdict 3 "$bad"

# 4. A change that reaches the core is not made; it writes a work order.
bad=
mark
click "$APP_HEADING"
panel || bad="$bad no panel;"
settle
mark
retype "$HEADING_WORDS" Dispatch
click "$WORK_ORDER"
await '^! Not made:' || bad="$bad no Not made line;"
settle
ls "$project"/studio-exports/core/*-001/core-order.md >/dev/null 2>&1 || bad="$bad no work order;"
verdict 4 "$bad"
rm -f "$project/$CORE_FILE"

# 5. A screen of yours, put in the app's own screens with one reason.
bad=
mark
show walk
await '^Showing Walk screen\.' 60 || bad="$bad it is not shown;"
settle
mark
show send
await '^Showing Send\.' 60 || bad="$bad Send is not shown again;"
settle
mark
show walk
await '^Showing Walk screen\.' 60 || bad="$bad it is not shown again;"
settle
click "$TAB_SCREEN"
mark
click "$PROMOTE"
await '^dialog: open ' 60 || bad="$bad no dialog;"
x type "walk promote"
click "$MAKE_PROMOTE"
await '^dialog: made' || bad="$bad not made;"
settle
[ "$(records)" = 8 ] || bad="$bad $(records) records, not 8;"
n="$(cli overrides --json | jq --arg e "$PROMOTED" '[.[] | select(.edit == $e)] | length')"
[ "$n" = 7 ] || bad="$bad $n records of the promotion, not 7;"
verdict 5 "$bad"

# 6. Review: what was overridden, and a change made by hand kept or put back.
bad=
cp "$project/$FREE_FILE" "$out/free.before"
echo '// by hand' >>"$project/$FREE_FILE"
review || bad="$bad no Review;"
shown="$(tail -n "+$since" "$log" | sed -n 's/^review: Reasons: //p')"
# The card says the count; the list of the command ends with the same line.
[ "$shown" = "$(cli reasons | tail -n 1)" ] || bad="$bad its count of reasons is not the command's;"
[ "$(said "^review: Needs a decision: .*$FREE_FILE")" = 1 ] || bad="$bad not one line for the file;"
mark
click "$KEEP"
await '^dialog: open ' 60 || bad="$bad no dialog;"
x type "walk keep"
click "$MAKE_KEEP"
await '^dialog: made' || bad="$bad not kept;"
# The app is built again after keeping, and a click meanwhile does nothing.
await '^Kept the changes to ' || bad="$bad not kept to the end;"
settle
[ "$(records)" = 9 ] || bad="$bad $(records) records, not 9;"
echo '// by hand again' >>"$project/$FREE_FILE"
review || bad="$bad no Review;"
mark
click "$PUT_BACK"
await '^Put .* back as it was\.' || bad="$bad not put back;"
settle
cmp -s "$out/free.before" "$project/$FREE_FILE" || bad="$bad not its old bytes;"
verdict 6 "$bad"

exit $failed
