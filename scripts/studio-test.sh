#!/usr/bin/env bash
# A disposable source for tests, separate from the one that owns projects.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd -P)"
export STUDIO_SOURCE="$here/.source"
"$here/scripts/studio-source.sh" >/dev/null
cd "$STUDIO_SOURCE"
old=bc15dcf5c3390089e496de0837d06fb1d4fbb3a2
if ! git cat-file -e "$old^{commit}" 2>/dev/null; then
  git fetch -q --no-tags --depth=1 "${STUDIO_WALLET_URL:-https://github.com/bg002h/refugium-wallet.git}" "$old"
fi
git update-ref refs/studio-wallet/old "$old"
export CARGO_TARGET_DIR="${STUDIO_TEST_TARGET:-$here/.test-target}"
export STUDIO_PROJECTS="$here/.test-projects" STUDIO_BUILDS="$here/.test-builds"
cd studio
exec cargo nextest run --locked -p studio-engine -p studio-window "$@"
