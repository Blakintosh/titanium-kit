#!/bin/sh
# The gate for landing a change on the kit's main: the kit passes clippy with its tests, every lint rule still trips its
# fixture, the docs match the code, and each app that builds against this checkout still compiles. A green run is
# enough to merge; no owner wait.
#
#   sh tools/check.sh                 # kit, lint selftest, docs, then Apex, Blackbird and Lidar
#   APPS="apex lidar" sh tools/check.sh
#   LOGS=some/dir sh tools/check.sh   # where each step's full output goes (default: target/check-logs)
#
# It checks the checkout it lives in, main or a worktree. K:\Github\.cargo\config.toml points `paths` at the main
# checkout, and a `--config paths=` on the command line can't replace that list (arrays join), so a worktree would
# build two copies of the kit ("failed to select a version for `winx`") or, for the apps, silently compile main's tree.
# So every cargo step below runs from a folder with no config above it, names its workspace with --manifest-path, and
# passes `paths` (this checkout's crates) and `build-dir` itself. The apps' own .cargo/config.toml is not read from
# there, which is why Lidar's SQLite flag is exported below.
#
# A missing app folder is skipped and reported, never counted as a pass. Exit code: the number of failed steps.
set -u
KIT="$(cd "$(dirname "$0")/.." && pwd)"
ROOT="$(dirname "$KIT")"
LOGS="${LOGS:-$KIT/target/check-logs}"
APPS="${APPS:-apex blackbird lidar}"
mkdir -p "$LOGS"
failed=0

KITW="$(cygpath -m "$KIT" 2>/dev/null || echo "$KIT")"
NEUTRAL="${TMPDIR:-/tmp}"
CHANNEL="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$KIT/rust-toolchain.toml")"
BUILD_DIR="$(sed -n 's/^build-dir *= *"\(.*\)"/\1/p' "$ROOT/.cargo/config.toml" 2>/dev/null)"
export CHECK_PATHS="paths=[\"$KITW/crates/titanium\",\"$KITW/crates/chase\",\"$KITW/crates/winx\",\"$KITW/crates/viewport\"]"
export CHECK_BUILD_DIR="build.build-dir=\"${BUILD_DIR:-$KITW/target}\""
export LIBSQLITE3_FLAGS="-DSQLITE_MAX_COLUMN=32767"

# cargo, from a config-free folder, against one workspace: kit_cargo <manifest> <cargo args…> [--with-paths]
kit_cargo() {
  manifest="$1"; shift
  cd "$NEUTRAL" || return 1
  if [ "${1:-}" = "--no-paths" ]; then
    shift
    cargo "+$CHANNEL" "$@" --manifest-path "$manifest" --config "$CHECK_BUILD_DIR"
  else
    cargo "+$CHANNEL" "$@" --manifest-path "$manifest" --config "$CHECK_BUILD_DIR" --config "$CHECK_PATHS"
  fi
}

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

# The kit is the workspace being built, so it gets no `paths` of its own. Clippy, not just check: the kit's lint tiers
# (clippy.toml per crate, unwrap/expect denied) only bite under clippy.
step kit kit_cargo "$KIT/Cargo.toml" --no-paths clippy -q --workspace --tests
step lint sh -c "cd '$KIT/crates/titanium-lint' && cargo run -q -- selftest"
# The guide's scale rows match tokens.rs, and DESIGN.md's generated block is current.
step docs sh -c "cd '$KIT/crates/titanium-lint' && cargo run -q -- --root '$KIT' doc-check"

for app in $APPS; do
  case "$app" in
    apex) dir="$ROOT/apex-public/rust" ;;
    blackbird) dir="$ROOT/blackbird-public/rust" ;;
    lidar) dir="$ROOT/lidar-private" ;;
    *) echo "skip  $app: unknown app"; continue ;;
  esac
  if [ ! -d "$dir" ]; then echo "skip  $app: $dir not found"; continue; fi
  case "$app" in
    # Lidar builds through its own wrapper (a build folder per checkout, at most 5 builds at once); the wrapper sets
    # the build folder itself.
    lidar)
      step lidar sh -c "cd '$dir' && sh tools/loop/locked.sh sh -c \"cd '$NEUTRAL' && cargo +$CHANNEL check -q -p lidar --manifest-path '$dir/Cargo.toml' --config \\\"\\\$CHECK_PATHS\\\"\""
      ;;
    *) step "$app" kit_cargo "$dir/Cargo.toml" check -q --workspace ;;
  esac
done

# Each app's generated clippy.toml files are current with the kit's tier sources and the app's titanium-lint.toml. An app
# without a titanium-lint.toml (Lidar, so far) is reported, not counted as a pass.
for app in $APPS; do
  case "$app" in
    apex) dir="$ROOT/apex-public/rust" ;;
    blackbird) dir="$ROOT/blackbird-public/rust" ;;
    lidar) dir="$ROOT/lidar-private" ;;
    *) continue ;;
  esac
  [ -d "$dir" ] || continue
  if [ -f "$dir/titanium-lint.toml" ]; then
    step "clippy-files-$app" sh -c "cd '$KIT/crates/titanium-lint' && cargo run -q -- --root '$dir' gen-clippy --check"
  else
    echo "skip  clippy-files-$app: no titanium-lint.toml, so its clippy.toml files are hand-written"
  fi
done

# Escape hatches per app, so a gap an app works around shows up as a number that should go down. `disallowed` counts
# the lines naming clippy::disallowed_* in Rust sources (an allow of a banned API; clippy.toml files are not Rust);
# `allow(TI-)` counts the syn-rule suppressions. Vendored code and build output don't count.
count() { grep -rE --include='*.rs' --exclude-dir=target --exclude-dir=vendor --exclude-dir=.git "$1" "$2" 2>/dev/null | wc -l | tr -d ' '; }
echo "escape hatches (disallowed allows / allow(TI-)):"
for app in $APPS; do
  case "$app" in
    apex) dir="$ROOT/apex-public/rust" ;;
    blackbird) dir="$ROOT/blackbird-public/rust" ;;
    lidar) dir="$ROOT/lidar-private" ;;
    *) continue ;;
  esac
  [ -d "$dir" ] || continue
  echo "  $app: $(count 'clippy::disallowed' "$dir") / $(count 'allow\(TI-' "$dir")"
done

[ "$failed" -eq 0 ] && echo "check: green" || echo "check: $failed step(s) failed"
exit "$failed"
