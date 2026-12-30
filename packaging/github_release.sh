#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Creates tag and GitHub release for a new version and uploads the files.
# Usage: github_release.sh <owner/repo> <tag> <commit> <file>...   (needs gh, token in GH_TOKEN)
# The notes are the description of the merged pull request. A version that was already released
# from another commit is left alone; for the same commit only missing files are added.
set -eu
repo=$1 tag=$2 commit=$3
shift 3
tags=$(gh api "repos/$repo/git/matching-refs/tags/$tag" --jq '.[].ref')
if printf '%s\n' "$tags" | grep -qxF "refs/tags/$tag"; then
    # Resolves annotated tags to their commit, too.
    if [ "$(gh api "repos/$repo/commits/$tag" --jq .sha)" != "$commit" ]; then
        echo "::notice::$tag gibt es schon, kein neues Release (Version in Cargo.toml erhöhen)."
        exit 0
    fi
    present=$(gh release view "$tag" --repo "$repo" --json assets --jq '.assets[].name')
    for f in "$@"; do
        if printf '%s\n' "$present" | grep -qxF "$(basename "$f")"; then
            echo "schon da: $(basename "$f")"
        else
            gh release upload "$tag" "$f" --repo "$repo"
        fi
    done
    exit 0
fi
notes=$(mktemp)
trap 'rm -f "$notes"' EXIT
gh api "repos/$repo/commits/$commit/pulls" \
    --jq 'map(select(.merged_at != null))[0].body // ""' | tr -d '\r' | sed '/^🤖 /d' > "$notes"
cat >> "$notes" <<NOTES

**Welche Datei?**
- Windows: \`…-windows-x86_64.zip\` entpacken und \`SongStreamer.exe\` starten
- Mac mit Apple-Chip: \`…-macos-arm64.zip\` entpacken und in „Programme“ ziehen
- Linux: \`…-linux-x86_64.tar.gz\`

Für Videos wird zusätzlich FFmpeg gebraucht, siehe [Anleitung](https://github.com/$repo/blob/$tag/docs/ANLEITUNG.md).
NOTES
# With files given, gh publishes the release only after all of them are uploaded.
gh release create "$tag" "$@" --repo "$repo" --target "$commit" \
    --title "SongStreamer ${tag#v}" --notes-file "$notes"
