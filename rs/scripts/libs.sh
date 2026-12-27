#!/bin/sh
# Puts the library repositories listed in libs.toml under .deps/.
#
#   scripts/libs.sh link [DIR]   symlink .deps/<repo> -> DIR/<repo> (default: the directory that
#                                contains the zonus checkout). Development: edits are seen at once.
#   scripts/libs.sh pin [DIR]    .deps/<repo> a git worktree of DIR/<repo> (the local clone, default
#                                as for link) at its pinned tag: what is tested is what is pinned.
#                                Only a tag the clone lacks is downloaded, from the url in libs.toml.
#                                A worktree already at its tag is left alone, so nothing rebuilds
#                                until libs.toml moves a pin; another repo's commits never reach
#                                this build.
#   scripts/libs.sh fetch        clone each repo at its pinned tag (a clean or CI build), and refuse
#                                a tag that no longer names the pinned commit (rev).
#   scripts/libs.sh status       show what .deps/ points at.
set -eu
cd "$(dirname "$0")/.."
repos=$(sed -n 's/^\[\(.*\)\]$/\1/p' libs.toml)
field() { awk -v r="[$1]" -v k="$2" '$0==r{f=1;next} /^\[/{f=0} f && $1==k {gsub(/"/,"",$3); print $3}' libs.toml; }
mkdir -p .deps
case "${1:-}" in
  link)
    # rs/ -> zonus checkout -> its parent. A worktree under .claude/worktrees/ passes DIR explicitly.
    dir="${2:-$(cd ../.. && pwd)}"
    for r in $repos; do
      test -d "$dir/$r" || { echo "missing $dir/$r" >&2; exit 1; }
      rm -rf ".deps/$r"; ln -s "$dir/$r" ".deps/$r"; echo "$r -> $dir/$r"
    done ;;
  pin)
    dir="${2:-$(cd ../.. && pwd)}"
    for r in $repos; do
      tag=$(field "$r" tag)
      git -C "$dir/$r" rev-parse -q --verify "$tag^{commit}" >/dev/null \
        || git -C "$dir/$r" fetch -q "$(field "$r" url)" "refs/tags/$tag:refs/tags/$tag" \
        || { echo "$r: no tag $tag in $dir/$r or at its url in libs.toml" >&2; exit 1; }
      want=$(git -C "$dir/$r" rev-parse "$tag^{commit}")
      # Kept only when it is a worktree (its .git a file) holding the commit: a shallow clone left
      # by `fetch` has a .git directory and lacks a moved pin's commit.
      if [ -f ".deps/$r/.git" ] && [ ! -L ".deps/$r" ] && git -C ".deps/$r" cat-file -e "$want^{commit}" 2>/dev/null; then
        # The same tree: checked out again it would touch every file, and cargo rebuild it all.
        [ "$(git -C ".deps/$r" rev-parse HEAD)" = "$want" ] || git -C ".deps/$r" checkout -q --detach "$want"
      else
        rm -rf ".deps/$r"
        git -C "$dir/$r" worktree prune
        git -C "$dir/$r" worktree add -q --detach "$(pwd)/.deps/$r" "$want"
      fi
      echo "$r @ $tag"
    done ;;
  fetch)
    for r in $repos; do
      tag=$(field "$r" tag)
      want=$(field "$r" rev)
      test -n "$want" || { echo "$r: no rev in libs.toml" >&2; exit 1; }
      rm -rf ".deps/$r"
      git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$(field "$r" url)" ".deps/$r"
      got=$(git -C ".deps/$r" rev-parse HEAD)
      if [ "$got" != "$want" ]; then
        # Not left behind: a later build would take it for the pinned library.
        rm -rf ".deps/$r"
        echo "$r: tag $tag is commit $got, libs.toml pins $want" >&2
        exit 1
      fi
      echo "$r @ $tag"
    done ;;
  status)
    for r in $repos; do
      if [ -L ".deps/$r" ]; then echo "$r -> $(readlink ".deps/$r") (linked)";
      elif [ -e ".deps/$r/.git" ] && [ -f ".deps/$r/.git" ]; then echo "$r @ $(git -C ".deps/$r" describe --tags 2>/dev/null || echo '?') (pinned worktree)";
      elif [ -d ".deps/$r" ]; then echo "$r @ $(git -C ".deps/$r" describe --tags 2>/dev/null || echo '?') (fetched)";
      else echo "$r: missing"; fi
    done ;;
  *) sed -n '2,14p' scripts/libs.sh; exit 2 ;;
esac
