#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Creates the GitHub release for a version tag and uploads the files.
# Usage: github_release.sh <owner/repo> <tag> <file>...     (needs gh, token in GH_TOKEN)
# Can be run again: an existing release only gets the files it does not have yet.
set -eu
repo=$1 tag=$2
shift 2
if ! gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
    notes=$(mktemp)
    trap 'rm -f "$notes"' EXIT
    git tag -l --format='%(contents)' "$tag" > "$notes"
    cat >> "$notes" <<NOTES

**Welche Datei?**
- Windows: \`…-windows-x86_64.zip\` entpacken und \`SongStreamer.exe\` starten
- Mac mit Apple-Chip: \`…-macos-arm64.zip\` entpacken und in „Programme“ ziehen
- Linux: \`…-linux-x86_64.tar.gz\`

Für Videos wird zusätzlich FFmpeg gebraucht, siehe [Anleitung](https://github.com/$repo/blob/$tag/docs/ANLEITUNG.md).
NOTES
    # With files given, gh publishes the release only after all of them are uploaded.
    gh release create "$tag" "$@" --repo "$repo" --verify-tag \
        --title "SongStreamer ${tag#v}" --notes-file "$notes"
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
