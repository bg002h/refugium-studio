#!/usr/bin/env bash
# Run Refugium Studio on a hidden display and work it with real mouse and keys.
#
#   scripts/studio-xvfb.sh start [studio.sh options]   start, wait until ready
#   scripts/studio-xvfb.sh shot FILE.png [WxH+X+Y]     a picture of the display
#   scripts/studio-xvfb.sh click X Y [alt]             one click
#   scripts/studio-xvfb.sh drag X1 Y1 X2 Y2            press, move, let go
#   scripts/studio-xvfb.sh key ctrl+z [KEY ..]         keys, to the window last clicked
#   scripts/studio-xvfb.sh type 'some words'           words, to the window last clicked
#   scripts/studio-xvfb.sh scroll X Y N                wheel down N steps (up if negative)
#   scripts/studio-xvfb.sh wait                        wait until Studio is done; prints its line
#   scripts/studio-xvfb.sh log                         everything Studio has said
#   scripts/studio-xvfb.sh stop
#   scripts/studio-xvfb.sh run PROGRAM [ARGS]          one program on a hidden display of its own
#
# The display is 2400x1300: Studio at the left (1060x980), the app right of it
# (1240x640, its corner at 1068,0).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -d $here/crates ]]; then
  source_dir=$("$here/scripts/studio-source.sh")
  exec "$source_dir/scripts/studio-xvfb.sh" "$@"
fi
run="${STUDIO_XVFB_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/refugium-studio/xvfb}"
mkdir -p "$run"
cmd="${1:-help}"
shift || true

tool() { # the nix shell's copy of a program, looked up once
  if [ ! -s "$run/tools" ]; then
    nix develop "git+file://$here#xvfb" -c bash -c 'command -v Xvfb xdotool' 2>/dev/null >"$run/tools"
  fi
  grep "/$1\$" "$run/tools"
}
alive() { [ -s "$run/$1.pid" ] && kill -0 "$(cat "$run/$1.pid")" 2>/dev/null; }
need() { alive studio || { echo "Studio is not running here: use start." >&2; exit 1; }; }
xdo() { DISPLAY=":$(cat "$run/display")" "$(tool xdotool)" "$@"; }
# There is no window manager, so a click does not move the keyboard by itself.
focus() { local w; w="$(xdo getmouselocation --shell | sed -n 's/^WINDOW=//p')"; [ -z "$w" ] || xdo windowfocus "$w" 2>/dev/null || true; }
# What Studio last said: the panel's lines and the graphics library's are not that.
last_line() { awk 'NF && !/^(panel: |labels:|review:|MESA|libEGL|Error watching for xdg desktop settings:)/ {last=$0} END {print last}' "$run/log"; }
wait_done() { # its line ends with … while it is busy
  local i last
  for i in $(seq "${1:-600}"); do
    last="$(last_line)"
    case "$last" in
      "" | *… | "Starting Studio"* | "The project"* | "Made the project"*) ;;
      *) if [[ $cmd != start || $last == Ready.* || $last == "! "* ]]; then
           sleep 0.7
           [[ $(last_line) != "$last" ]] || { echo "$last"; return 0; }
         fi ;;
    esac
    need
    sleep 0.5
  done
  echo "still busy: $last"
  return 1
}

# A hidden display whose number goes to file $1 and whose process is $xpid.
hidden() {
  local x n
  x="$(tool Xvfb)" || return 1
  # A number of our own: -displayfd alone can take :0 from the desktop.
  n=470
  while [ -e "/tmp/.X11-unix/X$n" ] || [ -e "/tmp/.X11-unix/X${n}_" ] || [ -e "/tmp/.X$n-lock" ] ||
    grep -q "/tmp/.X11-unix/X$n\$" /proc/net/unix; do n=$((n + 1)); done
  : >"$1"
  setsid "$x" ":$n" -displayfd 3 -screen 0 2400x1300x24 -nolisten tcp 3>"$1" >"$run/xvfb.log" 2>&1 &
  xpid=$!
  for _ in $(seq 50); do [ -s "$1" ] && break; sleep 0.1; done
  [ "$(cat "$1")" = "$n" ]
}

case "$cmd" in
  run)
    # With no hidden display there is none: the desktop is never used instead.
    mine="$(mktemp "$run/display-XXXXXX")"
    xpid=
    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
    if hidden "$mine"; then DISPLAY=":$(cat "$mine")"; export DISPLAY; fi
    rc=0
    "$@" || rc=$?
    [ -z "$xpid" ] || kill "$xpid" 2>/dev/null || true
    rm -f "$mine"
    exit "$rc"
    ;;
  start)
    if alive studio; then echo "It is already running."; exit 0; fi
    if ! alive xvfb; then
      xpid=
      hidden "$run/display" || {
        if command -v nix >/dev/null; then echo "The hidden display did not start: see $run/xvfb.log" >&2
        else echo "Nix is needed for the hidden display" >&2; fi
        exit 1
      }
      echo "$xpid" >"$run/xvfb.pid"
    fi
    : >"$run/log"
    # The window on a hidden display is an agent's.
    STUDIO_HIDDEN=1 DISPLAY=":$(cat "$run/display")" WAYLAND_DISPLAY='' setsid "$here/scripts/studio.sh" "$@" >"$run/log" 2>&1 &
    echo $! >"$run/studio.pid"
    sleep 2
    wait_done 3600
    ;;
  shot) need; DISPLAY=":$(cat "$run/display")" import -window root ${2:+-crop "$2" +repage} "$1" ;;
  click)
    need
    xdo mousemove "$1" "$2" sleep 0.15
    focus
    if [ "${3:-}" = alt ]; then xdo keydown alt click 1 keyup alt; else xdo click 1; fi
    sleep 0.7
    wait_done
    ;;
  drag)
    need
    xdo mousemove "$1" "$2" sleep 0.15
    focus
    xdo mousedown 1 sleep 0.1
    for i in 1 2 3 4 5 6 7 8 9 10; do
      xdo mousemove $(($1 + ($3 - $1) * i / 10)) $(($2 + ($4 - $2) * i / 10)) sleep 0.07
    done
    xdo sleep 0.4 mouseup 1
    sleep 0.7
    wait_done
    ;;
  key) need; focus; xdo key --delay 60 "$@"; sleep 0.7; wait_done ;;
  type) need; focus; xdo type --delay 25 "$1" ;;
  scroll)
    need
    b=5 n="$3"
    if [ "$n" -lt 0 ]; then b=4 n=$((-n)); fi
    xdo mousemove "$1" "$2" sleep 0.1 click --repeat "$n" --delay 30 "$b" sleep 0.4
    ;;
  wait) need; wait_done 3600 ;;
  log) cat "$run/log" ;;
  stop)
    for p in studio xvfb; do
      # The display can miss one signal while it resets, so make sure.
      for _ in 1 2 3 4 5; do
        alive "$p" || break
        kill "$(cat "$run/$p.pid")" 2>/dev/null || true
        sleep 1
      done
      if alive "$p"; then echo "Still running: $p, process $(cat "$run/$p.pid")" >&2; exit 1; fi
      rm -f "$run/$p.pid"
    done
    ;;
  *) sed -n '2,17p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' ;;
esac
