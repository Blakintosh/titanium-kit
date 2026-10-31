#!/bin/sh
# Point every app at one kit commit, together (Lidar's D-004: the apps share one GPUI build, so they move in step).
#
#   sh tools/bump-apps.sh              # this checkout's HEAD
#   sh tools/bump-apps.sh dd8e2a4      # a given commit
#   APPS="apex lidar" sh tools/bump-apps.sh
#
# For each app: rewrites the `rev = "..."` of its titanium-kit dependencies in Cargo.toml, then `cargo update`s those
# packages so Cargo.lock names the same commit. Nothing is committed: each app commits its own two files (the script
# prints the command). The commit must exist in this checkout; it need not be pushed (cargo fetches it from here).
set -u
KIT="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(dirname "$KIT")"
APPS="${APPS:-apex blackbird lidar}"
REV="$(git -C "$KIT" rev-parse --verify "${1:-HEAD}^{commit}")" || { echo "bump: no such commit: ${1:-HEAD}"; exit 2; }
[ -z "$(git -C "$KIT" status --porcelain --untracked-files=no)" ] || echo "bump: warning: the kit has uncommitted changes; the apps get $REV without them"

# Fetch the kit from this checkout rather than GitHub (it is ahead of origin).
KITURL="file:///$(cygpath -m "$KIT" 2>/dev/null || echo "$KIT")"
export CARGO_NET_GIT_FETCH_WITH_CLI=true GIT_CONFIG_COUNT=1 \
  GIT_CONFIG_KEY_0="url.$KITURL.insteadOf" GIT_CONFIG_VALUE_0=https://github.com/Blakintosh/titanium-kit

failed=0
for app in $APPS; do
  case "$app" in
    apex) dir="$ROOT/apex-public/rust" ;;
    blackbird) dir="$ROOT/blackbird-public/rust" ;;
    lidar) dir="$ROOT/lidar-private" ;;
    *) echo "skip  $app: unknown app"; continue ;;
  esac
  [ -f "$dir/Cargo.toml" ] || { echo "skip  $app: $dir/Cargo.toml not found"; continue; }
  sed -i -E "s#(github\.com/Blakintosh/titanium-kit\", rev = \")[0-9a-f]+\"#\1$REV\"#" "$dir/Cargo.toml"
  pkgs=$(grep -oE '^[a-z_-]+ = \{ git = "https://github\.com/Blakintosh/titanium-kit"' "$dir/Cargo.toml" | cut -d' ' -f1 | sed 's/^/-p /' | tr '\n' ' ')
  if (cd "$dir" && cargo update -q $pkgs); then
    echo "ok    $app -> ${REV%"${REV#???????}"}: git -C $dir commit -m \"chore: titanium-kit ${REV%"${REV#???????}"}\" Cargo.toml Cargo.lock"
  else
    echo "FAIL  $app: cargo update failed in $dir"; failed=$((failed + 1))
  fi
done
echo "bump: run sh tools/check.sh before committing the apps"
exit "$failed"
