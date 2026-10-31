#!/bin/sh
# The gate for landing a change on the kit's main: the kit compiles with its tests, every lint rule still trips its
# fixture, and each app that builds against this checkout still compiles. A green run is enough to merge; no owner wait.
#
#   sh tools/check.sh                 # kit, lint selftest, then Apex, Blackbird and Lidar
#   APPS="apex lidar" sh tools/check.sh
#   LOGS=some/dir sh tools/check.sh   # where each step's full output goes (default: target/check-logs)
#
# The apps build against this checkout through the `paths` override in K:\Github\.cargo\config.toml, so they check the
# working tree here, not their pinned `rev`. A missing app folder is skipped and reported, never counted as a pass.
# Exit code: the number of failed steps (0 = green).
set -u
KIT="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(dirname "$KIT")"
LOGS="${LOGS:-$KIT/target/check-logs}"
APPS="${APPS:-apex blackbird lidar}"
mkdir -p "$LOGS"
failed=0

step() {
  name="$1"; shift
  start=$(date +%s)
  if ( "$@" ) >"$LOGS/$name.log" 2>&1; then
    echo "ok    $name ($(( $(date +%s) - start )) s)"
  else
    echo "FAIL  $name ($(( $(date +%s) - start )) s): $LOGS/$name.log"
    grep -m5 -E '^(error|warning: unused)' "$LOGS/$name.log" | sed 's/^/        /'
    failed=$((failed + 1))
  fi
}

step kit sh -c "cd '$KIT' && cargo check -q --workspace --tests"
step lint sh -c "cd '$KIT/crates/titanium-lint' && cargo run -q -- selftest"

for app in $APPS; do
  case "$app" in
    apex) dir="$ROOT/apex-public/rust"; cmd="cargo check -q --workspace" ;;
    blackbird) dir="$ROOT/blackbird-public/rust"; cmd="cargo check -q --workspace" ;;
    # Lidar builds through its own wrapper (a build folder per checkout, at most 3 builds at once).
    lidar) dir="$ROOT/lidar-private"; cmd="sh tools/loop/locked.sh cargo check -q -p lidar" ;;
    *) echo "skip  $app: unknown app"; continue ;;
  esac
  if [ ! -d "$dir" ]; then echo "skip  $app: $dir not found"; continue; fi
  step "$app" sh -c "cd '$dir' && $cmd"
done

[ "$failed" -eq 0 ] && echo "check: green" || echo "check: $failed step(s) failed"
exit "$failed"
