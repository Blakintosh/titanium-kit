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
  # Lidar also takes Apex crates (ap-*) by commit, and those bring Apex's own kit pin: both must name the same kit, or
  # the lock holds two titaniums. So Lidar moves its ap-* pin to Apex's HEAD, which must already carry this bump (unless
  # the pin is on a side branch HEAD doesn't contain; see below).
  if grep -q 'git = "file:///K:/Github/apex-public"' "$dir/Cargo.toml"; then
    apex="$ROOT/apex-public"
    if ! git -C "$apex" show HEAD:rust/Cargo.lock 2>/dev/null | grep -q "titanium-kit?rev=$REV"; then
      echo "skip  $app: its ap-* crates come from Apex's HEAD, which isn't on $REV yet. Commit Apex's bump, then: APPS=$app sh tools/bump-apps.sh $REV"
      failed=$((failed + 1)); continue
    fi
    head=$(git -C "$apex" rev-parse --short HEAD)
    # Lidar may pin its ap-* crates to an Apex side branch (its loop works on `lidar/<task>` branches with API Apex's
    # HEAD doesn't have yet). Moving that pin to HEAD would drop the API and break Lidar's build, so only a pin HEAD
    # already contains is moved. A side-branch pin that already contains HEAD (HEAD merged into it) stays where it is;
    # any other side-branch pin is left for that merge.
    pinned=$(grep -oE 'apex-public", rev = "[0-9a-f]+"' "$dir/Cargo.toml" | head -1 | grep -oE '[0-9a-f]{7,}')
    if [ -n "$pinned" ] && ! git -C "$apex" merge-base --is-ancestor "$pinned" HEAD 2>/dev/null       && git -C "$apex" merge-base --is-ancestor HEAD "$pinned" 2>/dev/null; then
      head="$pinned"
    elif [ -n "$pinned" ] && ! git -C "$apex" merge-base --is-ancestor "$pinned" HEAD 2>/dev/null; then
      branch=$(git -C "$apex" branch --contains "$pinned" --format='%(refname:short)' 2>/dev/null | head -1)
      echo "skip  $app: its ap-* crates are pinned to Apex $pinned (${branch:-a side branch}), which Apex's HEAD doesn't contain."
      echo "        Merge Apex HEAD ($head) into that branch on a new branch (git -C $apex worktree add -b <name> ../apex-merge $pinned;"
      echo "        git merge $head), point the ap-* revs in $dir/Cargo.toml at the merge, then: APPS=$app sh tools/bump-apps.sh $REV"
      failed=$((failed + 1)); continue
    fi
    sed -i -E "s#(apex-public\", rev = \")[0-9a-f]+\"#\1$head\"#" "$dir/Cargo.toml"
  fi
  sed -i -E "s#(github\.com/Blakintosh/titanium-kit\", rev = \")[0-9a-f]+\"#\1$REV\"#" "$dir/Cargo.toml"
  pkgs=$(grep -oE '^[a-z_-]+ = \{ git = "(https://github\.com/Blakintosh/titanium-kit|file:///K:/Github/apex-public)"' "$dir/Cargo.toml" | cut -d' ' -f1 | sed 's/^/-p /' | tr '\n' ' ')
  if (cd "$dir" && cargo update -q $pkgs) && [ "$(grep -c '^name = "titanium"$' "$dir/Cargo.lock")" -le 1 ]; then
    echo "ok    $app -> ${REV%"${REV#???????}"}: git -C $dir commit -m \"chore: titanium-kit ${REV%"${REV#???????}"}\" Cargo.toml Cargo.lock"
  else
    echo "FAIL  $app: cargo update failed, or $dir/Cargo.lock now holds two titaniums"; failed=$((failed + 1))
  fi
done
echo "bump: run sh tools/check.sh before committing the apps"
exit "$failed"
