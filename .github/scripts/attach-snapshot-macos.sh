#!/usr/bin/env bash
# Finish a snapshot without replacing any of its existing downloads.
set -euo pipefail

case "$CHANNEL:$TAG" in
  alpha:alpha-*|beta:2.0-tester-*) ;;
  *) echo "Expected an Alpha or Beta snapshot." >&2; exit 1 ;;
esac
[[ "$TAG" =~ ^(alpha-[0-9]{14}|2\.0-tester-[0-9]{8})$ ]]
test "$(git rev-parse HEAD)" = "$COMMIT_SHA"

repo="repos/$GITHUB_REPOSITORY"
dir=mac-assets
stem="FreightFate-$TAG-macos-arm64"
archive="$stem.zip"
files=("$dir"/*)
test "${#files[@]}" = 1
test -s "$dir/$archive"
unzip -tq "$dir/$archive"
unzip -p "$dir/$archive" 'FreightFate.app/Contents/Resources/build_info.json' |
  jq -e --arg sha "$COMMIT_SHA" --arg tag "$TAG" --arg channel "$CHANNEL" \
    '.commit == $sha and .tag == $tag and .channel == $channel' >/dev/null

# A second push can replace the day's Beta with the same tag. Pin every
# upload to the original numeric release ID, and match its commit as well.
notes="$RUNNER_TEMP/mac-notes.md"
if [ "$DRY_RUN" = true ]; then
  : > "$notes"
else
  test "$DRY_RUN" = false
  [[ "$RELEASE_ID" =~ ^[0-9]+$ ]]
  release=$(gh api "$repo/releases/$RELEASE_ID")
  jq -e --arg tag "$TAG" --arg sha "$COMMIT_SHA" \
    '.tag_name == $tag and .target_commitish == $sha and .prerelease and (.draft | not)' \
    <<<"$release" >/dev/null
  test "$(gh api "$repo/git/ref/tags/$TAG" --jq .object.sha)" = "$COMMIT_SHA"
  jq -r '.body // ""' <<<"$release" > "$notes"
fi

export FREIGHT_FATE_TOOLS_ROOT="$PWD"
tools="$RUNNER_TEMP/ff-tools/ff-tools"
chmod +x "$tools"
"$tools" update-manifests --dir "$dir" --tag "$TAG" --notes "$notes"
(cd "$dir" && sha256sum "$archive" > checksums-macos-arm64.txt && sha256sum -c checksums-macos-arm64.txt)
assets=("$archive" "$stem.index.json" checksums-macos-arm64.txt "update-$CHANNEL-macos-arm64.json")
if [ "$CHANNEL" = beta ]; then assets+=(update-dev-macos-arm64.json); fi
for name in "${assets[@]}"; do test -s "$dir/$name"; done
if [ "$DRY_RUN" = true ]; then exit 0; fi

# Expose the signed updater manifests last. On retry, keep identical
# assets and refuse any conflicting ones.
for name in "${assets[@]}"; do
  sum=$(sha256sum "$dir/$name" | cut -d' ' -f1)
  current=$(jq -r --arg name "$name" '.assets[] | select(.name == $name) | .digest' <<<"$release")
  if [ -n "$current" ]; then
    test "$current" = "sha256:$sum"
    continue
  fi
  curl --fail-with-body --silent --show-error \
    -H "Authorization: Bearer $GH_TOKEN" -H 'Content-Type: application/octet-stream' \
    --data-binary "@$dir/$name" \
    "https://uploads.github.com/$repo/releases/$RELEASE_ID/assets?name=$name" |
    jq -e --arg sum "sha256:$sum" '.state == "uploaded" and .digest == $sum' >/dev/null
done
