#!/usr/bin/env bash
# Draw the README's contributors and charts as of today
# (readme-community.py) and put them on the branch the READMEs show them from,
# `readme-charts`, in place of the ones there.
#
#   scripts/readme-charts.sh /path/to/ComicNeue-Bold.otf [remote]
#
# The branch is one commit with nothing before it, made anew each time: a copy
# of the pictures for every day would grow every clone for ever. The past days
# are in download-history.json, which goes from each commit into the next.
# GitHub cannot give those back, so nothing but the branch not being there
# begins them afresh: not a remote that did not answer, not a file that could
# not be read.
set -euo pipefail

font=${1:?usage: readme-charts.sh /path/to/ComicNeue-Bold.otf [remote]}
remote=${2:-origin}
branch=refs/heads/readme-charts

cd "$(dirname "$0")/.."
made=$(mktemp -d)
trap 'rm -rf "$made"' EXIT
mkdir "$made/pictures"

# `--exit-code`: 2 where the remote answered and has no such branch.
found=0
listed=$(git ls-remote --exit-code "$remote" "$branch") || found=$?
case $found in
0)
  git fetch --quiet --no-tags "$remote" "$branch"
  git show FETCH_HEAD:download-history.json >"$made/pictures/download-history.json"
  ;;
2) ;;
*) exit "$found" ;;
esac
before=${listed%%[[:space:]]*}

python3 scripts/readme-community.py "$font" "$made/pictures"

# A commit of that folder alone, made beside the checkout and not in it.
GIT_DIR=$(git rev-parse --absolute-git-dir)
export GIT_DIR GIT_WORK_TREE="$made/pictures" GIT_INDEX_FILE="$made/index"
cd "$made/pictures"
git add --all .
commit=$(git commit-tree "$(git write-tree)" -m "The README's contributors and charts, $(date -u +%F)")
# Only over the pictures read above: never over another run's.
git push --quiet --force-with-lease="$branch:$before" "$remote" "$commit:$branch"
echo "$branch is now $commit"
