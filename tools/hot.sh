#!/bin/sh
# GPUI's hot patching (Subsecond, gpui-pre 0.3.10) on the gallery: `dx serve --hot-patch` builds titanium-story once,
# starts it on a story, and recompiles and patches the running process when a source file changes.
#
#   sh tools/hot.sh button/kinds [--theme slate]
#
# Needs dioxus-cli 0.7.10, the version of the Subsecond GPUI ships (cargo install dioxus-cli --version 0.7.10 --locked).
# What patches on Windows today: code in the binary crate (titanium-story) applies in about 2 s. A change in a library
# crate (titanium) compiles but the patched process overflows its stack and exits (gpui-pre 0.3.10 + subsecond 0.7.10);
# see docs/chase.md, "Hot patching". Apps get the same: their own crate's UI code patches, the kit's doesn't.
set -u
KIT="$(cd "$(dirname "$0")/.." && pwd)"
STORY="${1:-button/kinds}"; shift 2>/dev/null || true
CHANNEL="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$KIT/rust-toolchain.toml")"
command -v dx >/dev/null 2>&1 || { echo "hot: dx not found; cargo install dioxus-cli --version 0.7.10 --locked"; exit 2; }
# K:\Github\.cargo\config.toml points `paths` at the main checkout, which clashes with a worktree's own crates ("failed to
# select a version for `winx`"). check.sh runs cargo from elsewhere with --manifest-path; dx has no such option and
# resolves a junction to its real path. So dx runs on a mirror of this checkout outside K:\Github, and a loop copies
# each source file changed here into the mirror every second: edit here as usual, dx patches from the mirror.
MIRROR="${TMPDIR:-/tmp}/titanium-hot-$(basename "$KIT")"
mkdir -p "$MIRROR"
(cd "$KIT" && git ls-files -z --cached --others --exclude-standard | tar --null -T - -cf -) | (cd "$MIRROR" && tar xf -)
STAMP="$MIRROR/.hot-stamp"; touch "$STAMP"
(
  while kill -0 $$ 2>/dev/null; do
    sleep 1
    find "$KIT/crates" "$KIT/Cargo.toml" -newer "$STAMP" -type f \( -name '*.rs' -o -name '*.toml' -o -name '*.json' \) 2>/dev/null |
      while read -r f; do rel="${f#"$KIT"/}"; mkdir -p "$MIRROR/$(dirname "$rel")"; cp "$f" "$MIRROR/$rel"; done
    touch "$STAMP"
  done
) &
cd "$MIRROR" || exit 1
# A 32 MB main-thread stack: a debug GPUI frame is deep, and the patched render path adds to it.
env RUSTUP_TOOLCHAIN="$CHANNEL" dx serve --hot-patch -p titanium-story --features hot-reload --platform windows \
  "--rustc-args=-Clink-arg=/STACK:33554432" "--args=--story $STORY $*"
