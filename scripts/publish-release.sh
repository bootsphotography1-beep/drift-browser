#!/bin/sh
# Upload a signed release as a draft on GitHub. Runs in Git Bash as well.
#
#   sh scripts/publish-release.sh <notes.md>
#
# The notes become the text of the release, which is what "What's new" opens. Nobody is
# offered a draft. Publishing it is a step of its own, which this script only names.
set -eu
notes="${1:-}"
[ -s "$notes" ] || { echo "Usage: $0 <notes.md>" >&2; exit 2; }
notes="$(cd "$(dirname "$notes")" && pwd)/$(basename "$notes")"
cd "$(dirname "$0")/.."
version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
tag="v$version"
# Only what an installed floe would accept gets out.
list=$(cargo run --quiet --locked --example release -- verify dist)
local_tag=$(git rev-parse --verify "refs/tags/$tag")
remote_tag=$(git ls-remote --exit-code --refs origin "refs/tags/$tag")
[ "${remote_tag%%[[:space:]]*}" = "$local_tag" ] || { echo "Remote tag differs from the reviewed local tag." >&2; exit 1; }
IFS='
'
set -f
# shellcheck disable=SC2086 # one file in each line
gh release create "$tag" --verify-tag --draft --title "floe $version" --notes-file "$notes" $list
echo "The draft is up. Read it, then publish it to everyone with:"
echo "  gh release edit $tag --draft=false --latest"
