#!/usr/bin/env bash
# Usage: ios-needs-build.sh FROM TO
#
# Decides whether a push to dev needs a new TestFlight build. Exits 0 when
# it does and 1 when it does not, and prints the reason either way.
#
# The rule leans toward building. A push builds when any changed file could
# change the app on a phone: the iOS code, the shared game code in ff-core
# and freight-fate, world data, sounds, translations, the Cargo manifests and
# lock, the toolchain, vendored crates, and the parts of ff-tools that package
# the iOS app. A file this script does not know about also builds.
#
# A push skips the build when every changed file is one of these:
#
# * Markdown at the repository root (CHANGELOG, README, ROADMAP, agent notes)
#   and everything under docs/. CHANGELOG.md and the user manual are bundled
#   into the app, but a text-only change rides along with the next build
#   rather than costing a Mac run of its own.
# * Tests and benches (crates/*/tests, crates/*/benches, tests/).
# * The Android app (crates/freight-fate-android, src/android.rs).
# * The agent server, which iOS builds leave out (no default features).
# * ff-tools outside the iOS packaging path.
# * Other CI, editor and hook files (.github except this workflow and its
#   scripts, .claude, .githooks, tools/, the desktop build scripts).
#
# A commit whose message says "[build ios]" forces a build whatever it
# changed. FROM missing or all zeros (a new branch) is judged by TO alone.
set -euo pipefail
from="${1:-}" to="$2"

if [ -n "$from" ] && [ "$from" != "0000000000000000000000000000000000000000" ] \
    && git cat-file -e "$from^{commit}" 2>/dev/null; then
  range="$from..$to"
  files="$(git diff --name-only "$from" "$to")"
else
  range="$to^!"
  files="$(git show --name-only --format= "$to")"
fi

if git log --format=%B "$range" | grep -qiF -- "[build ios]"; then
  echo "A commit in this push says [build ios]."
  exit 0
fi

# Prints nothing for a file that never needs a phone build on its own.
needs_build() {
  case "$1" in
    # Packaging code the iOS build runs. Checked before the ff-tools rule.
    crates/ff-tools/Cargo.toml | crates/ff-tools/src/main.rs | crates/ff-tools/src/cli.rs \
      | crates/ff-tools/src/util.rs | crates/ff-tools/src/release.rs \
      | crates/ff-tools/src/release/ios.rs | crates/ff-tools/src/release/ios/* \
      | crates/ff-tools/src/release/packs.rs | crates/ff-tools/src/release/plist.rs \
      | crates/ff-tools/src/release/seal.rs)
      echo "$1" ;;
    crates/ff-tools/*) ;;
    # This workflow and the scripts it runs.
    .github/workflows/ios-testflight.yml | .github/scripts/ios-needs-build.sh \
      | .github/scripts/what-to-test.cjs)
      echo "$1" ;;
    .github/* | .claude/* | .githooks/* | tools/* | docs/*) ;;
    crates/*/tests/* | crates/*/benches/* | tests/*) ;;
    crates/freight-fate-android/* | crates/freight-fate/src/android.rs) ;;
    crates/freight-fate/src/agent_server.rs | crates/freight-fate/src/agent_server/*) ;;
    */*) echo "$1" ;;
    *.md | .gitignore | .gitattributes | .mcp.json | LICENSE \
      | build-release.ps1 | build-release.sh) ;;
    *) echo "$1" ;;
  esac
}

hits=""
while IFS= read -r f; do
  [ -n "$f" ] || continue
  hit="$(needs_build "$f")"
  [ -z "$hit" ] || hits+="$hit"$'\n'
done <<< "$files"

if [ -n "$hits" ]; then
  count="$(printf '%s' "$hits" | grep -c .)"
  echo "$count changed file(s) can change the iOS app, for example:"
  printf '%s' "$hits" | head -n 5 | sed 's/^/  /'
  exit 0
fi
echo "No changed file affects the iOS app."
exit 1
