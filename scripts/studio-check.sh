#!/usr/bin/env bash
# Prove that Studio is not in the wallet: no product crate, lock file or
# product source names it, and no built mr-gui carries any of it.
#   scripts/studio-check.sh [MR-GUI-BINARY ..]
# What it does not cover: a Studio build (scripts/studio.sh, "Build") is a
# product build of edited source; its title says so on purpose.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ ! -d $here/crates ]]; then
  programs=()
  for f in "$@"; do programs+=("$(realpath -e -- "$f")"); done
  source_dir=$("$here/scripts/studio-source.sh")
  exec "$source_dir/scripts/studio-check.sh" "${programs[@]}"
fi
cd "$here"
export PATH="$HOME/.cargo/bin:$PATH"
bad=0
fail() { echo "FAIL: $*"; bad=1; }

# 1. Cargo's own answer, for every feature set and target.
meta="$(cargo metadata --locked --format-version 1 --all-features)"
if grep -qE '"name":"studio-(engine|app|window)"' <<<"$meta"; then fail "the product's workspace has a Studio crate"; fi
echo "ok: $(grep -oE '"name":"[^"]+","version"' <<<"$meta" | sort -u | wc -l) packages in the product's graph, none of them Studio's"

# 2. The product's source and manifests do not mention it.
if git grep -nIiE 'studio[-_](engine|app|window|hidden|art|back)|mr-studio' -- crates Cargo.toml Cargo.lock third_party ':!studio' ; then
  fail "the product's source names Studio"
else
  echo "ok: no product source, manifest or lock names Studio"
fi

# 3. Studio has a workspace of its own, and the product's lists no part of it.
grep -q '^\[workspace\]' studio/Cargo.toml || fail "studio/ is not a workspace of its own"

# 4. Built programs.
for f in "$@"; do
  if LC_ALL=C grep -aqE 'mr-studio|studio_engine|studio-hidden|studio/engine|studio/app' "$f"; then
    fail "$f carries Studio code"
  else
    echo "ok: $f carries no Studio code"
  fi
done
exit "$bad"
