#!/usr/bin/env bash
# No wallet, network, display or installed Git identity needed.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp/home" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset XDG_DATA_HOME XDG_CACHE_HOME GIT_AUTHOR_EMAIL GIT_AUTHOR_NAME GIT_COMMITTER_EMAIL GIT_COMMITTER_NAME
export STUDIO_WALLET_URL="$tmp/wallet" STUDIO_SOURCE="$tmp/my source"
mkdir "$HOME"
fail() { echo "failed: $*" >&2; exit 1; }
commit() { git add -A && git -c user.name=test -c user.email=test@example.invalid commit -qm test; }
source_git() { git -C "$STUDIO_SOURCE" "$@"; }
check_no() {
  if "$@" >"$tmp/out" 2>"$tmp/err"; then fail "$* succeeded"; else [[ $? = 1 ]] || fail "wrong exit"; fi
  grep -Fq "$want" "$tmp/err" || { cat "$tmp/err"; fail "wanted $want"; }
  [[ $(source_git rev-parse HEAD) == "$head" ]] || fail "source moved"
}
git init -qb main "$tmp/wallet"
cd "$tmp/wallet"
mkdir crates scripts
echo first > crates/example
echo original > scripts/studio-zone-check.sh
echo '[patch.crates-io]' > Cargo.toml
echo 'miniscript = { rev = "1111111111111111111111111111111111111111" }' >>Cargo.toml
echo one > studio-base.toml
commit
base=$(git rev-parse HEAD)
git init -qb main "$tmp/Studio checkout"
cd "$tmp/Studio checkout"
mkdir studio scripts
cp "$here"/scripts/studio{,-source,-xvfb,-copy-look,-check}.sh scripts/
cp "$tmp/wallet/Cargo.toml" studio/
touch studio/Cargo.lock
echo "$base" > wallet.pin
commit
the_checkout_hands_over_to_the_laid_over_source() {
  mkdir -p "$tmp/test path/scripts"
  for s in studio studio-xvfb studio-copy-look; do
    printf '#!/bin/bash\nprintf "%%s\\0" "$0" "$@" > "$HOME/seen"\n' > "$tmp/test path/scripts/$s.sh"
    chmod +x "$tmp/test path/scripts/$s.sh"
  done
  printf '#!/bin/bash\necho "%s/test path"\n' "$tmp" > scripts/studio-source.sh
  for s in studio studio-xvfb studio-copy-look; do
    printf '%s\0' "$tmp/test path/scripts/$s.sh" 'space here' '' '*' -a > "$HOME/expected"
    scripts/"$s.sh" 'space here' '' '*' -a || fail "$s did not hand over"
    cmp "$HOME/expected" "$HOME/seen"
  done
  printf '#!/bin/bash\nprintf "%%s\\0" "$0" "$@" > "$HOME/seen"\n' > "$tmp/test path/scripts/studio-check.sh"
  chmod +x "$tmp/test path/scripts/studio-check.sh"
  touch "a program"
  printf '%s\0' "$tmp/test path/scripts/studio-check.sh" "$PWD/a program" > "$HOME/expected"
  scripts/studio-check.sh "a program" || fail "studio-check did not hand over"
  cmp "$HOME/expected" "$HOME/seen"
  rm "a program"
  git restore -- scripts/studio-source.sh
  echo "handover: PASS"
}
the_checkout_hands_over_to_the_laid_over_source
run=scripts/studio-source.sh
[[ $("$run") == "$STUDIO_SOURCE" ]]
[[ ! $(source_git remote) && $(cat "$STUDIO_SOURCE/crates/example") == first ]]
[[ $(cat "$STUDIO_SOURCE/scripts/studio-zone-check.sh") == original ]]
first=$(source_git rev-parse HEAD)
time=$(stat -c '%y' "$STUDIO_SOURCE/crates/example")
STUDIO_WALLET_URL=/does-not-exist "$run" 2>"$tmp/start"
grep -Fxq unchanged "$tmp/start"
[[ $(source_git rev-parse HEAD) == "$first" ]]
echo "made, offline repeat and no remote: PASS"
echo edited > studio/new
"$run"
head=$(source_git rev-parse HEAD)
[[ $first == "$(source_git rev-parse HEAD^)" && $(cat "$STUDIO_SOURCE/studio/new") == edited ]]
[[ $time == "$(stat -c '%y' "$STUDIO_SOURCE/crates/example")" ]]
rm studio/new
echo dirty >> "$STUDIO_SOURCE/crates/example"
want="the source in $STUDIO_SOURCE has edits:" check_no "$run"
grep -qx dirty "$STUDIO_SOURCE/crates/example"
source_git restore crates/example
touch "$STUDIO_SOURCE/untouched"
want="the source in $STUDIO_SOURCE has edits:" check_no "$run"
rm "$STUDIO_SOURCE/untouched"
# Studio makes this folder itself, and the holder's pictures in it stay.
echo /studio/library/mine >> "$STUDIO_SOURCE/.git/info/exclude"
mkdir -p "$STUDIO_SOURCE/studio/library/mine"
touch "$STUDIO_SOURCE/studio/library/mine/own.png"
"$run" || fail "the folder of own pictures stops the next start"
[[ -f "$STUDIO_SOURCE/studio/library/mine/own.png" ]]
head=$(source_git rev-parse HEAD)
# The refusal names the folder and at most ten of the lines of git status.
touch "$STUDIO_SOURCE"/stray-{01..11}
{
  echo "Studio source: the source in $STUDIO_SOURCE has edits:"
  printf '?? stray-%s\n' {01..10}
  echo "Keep them elsewhere before starting Studio"
} >"$tmp/refusal"
want="has edits" check_no "$run"
cmp "$tmp/refusal" "$tmp/err" || { cat "$tmp/err"; fail "the refusal does not list the edits"; }
rm "$STUDIO_SOURCE"/stray-{01..11}
echo override > scripts/studio-zone-check.sh
want="Path in both" check_no "$run"
rm scripts/studio-zone-check.sh
sed -i 's/111/222/' studio/Cargo.toml
want="Different miniscript" check_no "$run"
git restore studio/Cargo.toml
echo "edited checkout, preserved times, dirty source, overlap and revision: PASS"
(cd "$tmp/wallet"; echo second > crates/example; echo two > studio-base.toml; commit)
new=$(git -C "$tmp/wallet" rev-parse HEAD)
mkdir "$tmp/bin"
printf '#!/bin/bash\n[[ $1 == metadata ]] || exit 7\necho refreshed > Cargo.lock\n' >"$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo"
PATH="$tmp/bin:$PATH" "$run" --pin newest 2>"$tmp/diff"
grep -q '^+two$' "$tmp/diff"
[[ $(cat wallet.pin) == "$new" && $(cat "$STUDIO_SOURCE/crates/example") == second ]]
[[ ! -e "$STUDIO_SOURCE/studio/new" && ! $(source_git remote) ]]
grep -qx refreshed studio/Cargo.lock
cmp studio/Cargo.lock "$STUDIO_SOURCE/studio/Cargo.lock"
[[ $(source_git rev-parse HEAD^) == "$head" ]]
echo "new pin, manifest, lock copy (stand-in cargo) and parent: PASS"
unset STUDIO_SOURCE
[[ $("$run") == "$HOME/.local/share/refugium-studio/source" ]]
[[ $(XDG_DATA_HOME="$tmp/data" "$run") == "$tmp/data/refugium-studio/source" ]]
echo "default source and XDG: PASS"
# Without Nix there is no hidden display, and no log of one to point to.
mkdir -p "$tmp/laid over/crates" "$tmp/laid over/scripts" "$tmp/no nix"
cp "$here/scripts/studio-xvfb.sh" "$tmp/laid over/scripts/"
for p in bash dirname mkdir grep; do ln -s "$(command -v "$p")" "$tmp/no nix/$p"; done
if PATH="$tmp/no nix" XDG_CACHE_HOME="$tmp/cache" "$tmp/laid over/scripts/studio-xvfb.sh" start >"$tmp/out" 2>"$tmp/err"; then
  fail "a hidden display without Nix"
fi
[[ $(cat "$tmp/err") == "Nix is needed for the hidden display" ]] || { cat "$tmp/err"; fail "wanted the word that Nix is needed"; }
echo "no Nix: PASS"
