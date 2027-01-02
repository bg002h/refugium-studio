#!/usr/bin/env bash
# Build a single Git tree that projects can follow. No remote is configured.
set -euo pipefail
fail() { echo "Studio source: $*" >&2; exit 1; }
here="$(cd "$(dirname "$0")/.." && pwd -P)"
url="${STUDIO_WALLET_URL:-https://github.com/bg002h/refugium-wallet.git}"
src="${STUDIO_SOURCE:-${XDG_DATA_HOME:-$HOME/.local/share}/refugium-studio/source}"
old=$(cat "$here/wallet.pin")
[[ $old =~ ^[a-f0-9]{40}$ && $(wc -c < "$here/wallet.pin") == 41 ]] || fail "invalid wallet.pin"
pin=$old
move=false
dry=false
while (($#)); do
  case $1 in
    --pin) [[ $# -ge 2 && $move == false ]] || fail "give one wallet commit or newest"
           move=true; pin=$2; shift 2 ;;
    --dry-run) dry=true; shift ;;
    *) fail "usage: studio-source.sh [--pin COMMIT|newest [--dry-run]]" ;;
  esac
done
if $dry && ! $move; then fail "--dry-run needs --pin"; fi
cd "$here"
[[ ! -e crates && -d studio && ! -L studio ]] || fail "run in the Studio checkout"
[[ $src = /* && ! -L $src ]] || fail "use an absolute source directory, without a link"
src=$(realpath -m -- "$src")
[[ $src != "$here" && $here != "$src"/* ]] || fail "source and checkout must be separate"
if [[ $src = "$here"/* && $src != "$here/.source" ]]; then fail "only .source may be inside the checkout"; fi
if $dry; then
  work=$(mktemp -d)
  src=$work/trial
else
  mkdir -p "$(dirname "$src")"
  work=$(mktemp -d "$(dirname "$src")/.studio.XXXXXXXX")
fi
trap 'rm -rf -- "$work"' EXIT
exec 9<"$(dirname "$src")"
flock -n 9 || fail "another refresh is running"
repo=$src
g() { git -C "$repo" "$@"; }
clean() {
  [[ $(g symbolic-ref -q HEAD) == refs/heads/source && -f "$repo/.git/studio-source" ]] ||
    fail "this folder is not a managed Studio source"
  [[ -z $(g remote) ]] || fail "the source must have no remote"
  local changes
  changes=$(g status --porcelain=v1 --untracked-files=all --ignored=matching)
  # The holder's own pictures: Studio makes this folder, and a refresh leaves it.
  changes=$(grep -vxF -e '!! studio/library/mine/' -e '!! studio/library/mine' <<<"$changes" || true)
  [[ -z $changes ]] || fail "the source in $repo has edits:
$(head -n 10 <<<"$changes")
Keep them elsewhere before starting Studio"
}
if [[ -e $repo ]]; then
  [[ -d $repo/.git && ! -L $repo/.git ]] || fail "choose a new source folder"
  clean
  parent=$(g rev-parse HEAD)
else
  repo=$work/new
  git init -q -b source "$repo"
  touch "$repo/.git/studio-source"
  parent=
fi
fetch() {
  if ! g cat-file -e "$1^{commit}" 2>/dev/null; then
    g fetch -q --no-tags --depth=1 "$url" "$1"
  fi
}
if $move; then
  [[ $pin == newest || $pin =~ ^[a-f0-9]{40}$ ]] || fail "invalid wallet commit"
  # A separate, temporary history is needed to check ancestry and age.
  git clone -q --no-tags --single-branch -b main --filter=blob:none --no-checkout "$url" "$work/history"
  history() { git -C "$work/history" "$@"; }
  if [[ $pin == newest ]]; then pin=$(history rev-parse HEAD); fi
  history merge-base --is-ancestor "$pin" HEAD || fail "wallet commit is outside main"
  history merge-base --is-ancestor "$old" HEAD || fail "old pin is outside main"
  echo "Wallet $old -> $pin" >&2
  history diff "$old" "$pin" -- studio-base.toml >&2
  stale=false
  if $dry && (( $(date +%s) - $(history show -s --format=%ct "$old") > 2592000 )); then
    history diff --quiet "$old" HEAD -- crates/ || stale=true
  fi
fi
fetch "$pin"
[[ $(g rev-parse "$pin^{commit}") == "$pin" ]] || fail "wallet commit mismatch"
# Only tracked paths and new, non-ignored Studio files. Never take build output.
git ls-files --cached --others --exclude-standard -z -- studio/ 'scripts/studio*' > "$work/files"
g ls-tree -r -z --name-only "$pin" -- studio scripts > "$work/wallet"
python3 - "$work" <<'PY'
import os, sys
from pathlib import Path
work=Path(sys.argv[1])
def names(f):
    return {os.fsdecode(x) for x in (work/f).read_bytes().split(b'\0') if x}
wallet=names("wallet")
files={f for f in names("files") if os.path.lexists(f)}
if not {"studio/Cargo.toml","scripts/studio.sh"} <= files:
    sys.exit("Missing Studio files")
with (work/"paths").open("wb") as out:
    for f in sorted(files):
        p=Path(f)
        if p.is_symlink() or not p.is_file() or any(q.is_symlink() for q in p.parents):
            sys.exit("Expected an ordinary Studio file: "+f)
        if f in wallet or any(str(q) in wallet for q in p.parents) or any(w.startswith(f+"/") for w in wallet):
            sys.exit("Path in both Studio and the wallet: "+f)
        out.write(os.fsencode(f)+b'\0')
PY
g show "$pin:Cargo.toml" > "$work/Cargo.toml"
python3 - "$work/Cargo.toml" <<'PY'
import re, sys, tomllib
def rev(name):
    with open(name,'rb') as f:
        r=tomllib.load(f)['patch']['crates-io']['miniscript']['rev']
    if not re.fullmatch('[0-9a-f]{40}', r): sys.exit("Invalid miniscript revision")
    return r
if rev(sys.argv[1]) != rev("studio/Cargo.toml"): sys.exit("Different miniscript revisions")
PY
idx() { GIT_INDEX_FILE="$work/index" git --git-dir="$repo/.git" --work-tree="$here" "$@"; }
idx read-tree "$pin"
idx --literal-pathspecs add -f --pathspec-from-file="$work/paths" --pathspec-file-nul
if $move; then
  mkdir "$work/check"
  idx checkout-index -a --prefix="$work/check/"
  (cd "$work/check/studio" && cargo metadata --format-version 1 > /dev/null)
  lock="$work/check/studio/Cargo.lock"
  idx update-index --cacheinfo "100644,$(g hash-object -w "$lock"),studio/Cargo.lock"
  if $dry; then
    (cd "$work/check" && git init -q -b source && git add -f -- . &&
      git -c user.name='Refugium Studio' -c user.email=studio@example.invalid -c commit.gpgsign=false commit -qm "Test wallet $pin" &&
      git fetch -q --no-tags --depth=1 "$url" bc15dcf5c3390089e496de0837d06fb1d4fbb3a2 &&
      cd studio && SLINT_LIVE_PREVIEW=1 cargo build --locked --workspace &&
      cargo nextest run --locked -p studio-engine -p studio-window -E 'not binary(=drawn)')
    if $stale; then fail "wallet pin is over 30 days old and crates have changed"; fi
    exit 0
  fi
fi
tree=$(idx write-tree)
if [[ -n $parent ]] && [[ $(g rev-parse HEAD^{tree}) == "$tree" ]]; then
  echo "unchanged" >&2
else
  parents=()
  if [[ -n $parent ]]; then parents=(-p "$parent"); clean; fi
  tip=$(g -c user.name='Refugium Studio' -c user.email=studio@example.invalid \
      commit-tree "$tree" "${parents[@]}" -m "Studio with wallet $pin")
  if [[ -n $parent ]]; then
    g read-tree -u -m "$parent" "$tree"
  else
    g read-tree -u --reset "$tree"
  fi
  g update-ref HEAD "$tip" "$parent"
  echo "Studio source $tip" >&2
fi
g update-ref refs/studio-wallet/base "$pin"
if [[ $repo != "$src" ]]; then mv -T -- "$repo" "$src"; fi
if $move; then
  cp "$lock" studio/Cargo.lock
  printf '%s\n' "$pin" > wallet.pin
fi
printf '%s\n' "$src"
