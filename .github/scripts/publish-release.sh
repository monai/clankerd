#!/usr/bin/env bash
# Publishes the release assets a successful main CI run built as a GitHub release.
# Safe to repeat: a complete release is left alone, a partial one is completed.
#   publish-release.sh tag TAG         find main's CI run for the commit TAG points at
#   publish-release.sh commit SHA RUN  publish every v* tag at SHA from the successful run RUN
# Needs gh, jq, GH_TOKEN and GITHUB_REPOSITORY.
set -euo pipefail
repo=${GITHUB_REPOSITORY:?}

# The commit a tag points at (peels annotated tags).
commit_of() { gh api "repos/$repo/commits/refs/tags/$1" --jq .sha; }

publish() { # tag run
  local tag=$1 run=$2 version=${1#v} dist file have missing=0 exists=0
  local files=("clankerd-$version-aarch64-apple-darwin.tar.gz" "Roger-Roger-$version.zip" SHA256SUMS)
  if have=$(gh release view "$tag" --repo "$repo" --json assets --jq '.assets[].name' 2>/dev/null); then exists=1; fi
  for file in "${files[@]}"; do grep -qxF "$file" <<<"$have" || missing=1; done
  if [ "$missing" = 0 ]; then echo "Release $tag is already published."; return; fi

  dist=$(mktemp -d)
  echo "Publishing $tag from run $run"
  gh run download "$run" --repo "$repo" --name release --dir "$dist"
  for file in "${files[@]}"; do
    [ -f "$dist/$file" ] || { echo "::error::$file missing: tag $tag does not match the version built on main"; ls "$dist"; return 1; }
  done
  [ "$(ls "$dist" | wc -l)" = 3 ] || { echo "::error::unexpected assets"; ls "$dist"; return 1; }
  (cd "$dist" && sha256sum -c SHA256SUMS)

  local notes='Roger Roger.app is ad hoc signed. On first launch, use System Settings > Privacy & Security > Open Anyway, or run `xattr -dr com.apple.quarantine "/Applications/Roger Roger.app"`.'
  # A concurrent run may create the release first; then upload into it.
  if [ "$exists" = 1 ] || ! gh release create "$tag" "$dist"/* --repo "$repo" --generate-notes --notes "$notes"; then
    gh release upload "$tag" "$dist"/* --repo "$repo" --clobber
  fi
}

case ${1:-} in
  tag)
    tag=${2:?}
    sha=$(commit_of "$tag")
    runs=$(gh run list --repo "$repo" --workflow ci.yml --branch main --event push --commit "$sha" --limit 50 --json databaseId,status,conclusion)
    run=$(jq -r '[.[] | select(.conclusion == "success")][0].databaseId // empty' <<<"$runs")
    if [ -n "$run" ]; then
      publish "$tag" "$run"
    elif [ "$(jq '[.[] | select(.status != "completed")] | length' <<<"$runs")" != 0 ]; then
      echo "::notice::Main CI for $sha is still running. $tag will be published when it passes."
    else
      echo "::error::Main CI has not passed for $sha (failed, or never ran). $tag is not released; tag a main commit whose CI passed."
      exit 1
    fi
    ;;
  commit)
    sha=${2:?} run=${3:?}
    found=0
    for ref in $(gh api "repos/$repo/git/matching-refs/tags/v" --paginate --jq '.[].ref'); do
      tag=${ref#refs/tags/}
      [ "$(commit_of "$tag")" = "$sha" ] || continue
      found=1
      publish "$tag" "$run"
    done
    [ "$found" = 1 ] || echo "No v* tag points at $sha yet; the tag run will publish."
    ;;
  *) echo "usage: $0 tag TAG | commit SHA RUN" >&2; exit 2 ;;
esac
