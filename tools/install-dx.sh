#!/bin/sh
# Installs dx (dioxus-cli 0.7.10, the Subsecond GPUI 0.3.10 speaks) with tools/dx-stub-fix.patch applied: hot patching
# on Windows needs it (docs/chase.md, "Hot patching"). Stock 0.7.10 makes each call from a patch into the exe go
# through `movabs rax, addr; jmp rax`, and RAX carries __chkstk's frame size, so any patched function with a frame
# over 4 KB (most debug render code) overflows the stack. The fix jumps with `jmp [rip+0]`, which touches no register.
#
#   sh tools/install-dx.sh        # builds with cargo -j 4 so the machine stays usable; a few minutes
#
# Remove it, and this script, once dioxus-cli ships the fix.
set -eu
KIT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${TMPDIR:-/tmp}/dx-0.7.10-fixed"
rm -rf "$WORK"
mkdir -p "$WORK"
# The crate as crates.io serves it to cargo.
curl -sSfL https://crates.io/api/v1/crates/dioxus-cli/0.7.10/download | tar xz -C "$WORK" --strip-components=1
cd "$WORK"
patch -p1 < "$KIT/tools/dx-stub-fix.patch"
cargo install --path . --locked --force -j 4
dx --version
