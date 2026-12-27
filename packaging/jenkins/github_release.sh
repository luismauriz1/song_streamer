#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Creates the GitHub release for a version tag and uploads the files that are missing.
# Usage: github_release.sh <owner/repo> <tag> <file>...     (token in GITHUB_TOKEN)
# Can be run again: an existing release only gets the files it does not have yet.
set -eu
repo=$1 tag=$2
shift 2
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
umask 077
# The token goes into a file, not onto the command line (visible to other processes).
printf 'Authorization: Bearer %s\n' "$GITHUB_TOKEN" > "$tmp/auth"
api="https://api.github.com/repos/$repo/releases"
call() { curl -sS -H @"$tmp/auth" -H 'Accept: application/vnd.github+json' "$@"; }
field() { perl -MJSON::PP -0777 -ne "print decode_json(\$_)->{$1} // ''" "$2"; }

code=$(call -o "$tmp/release" -w '%{http_code}' "$api/tags/$tag")
if [ "$code" = 404 ]; then
    git tag -l --format='%(contents)' "$tag" > "$tmp/notes"
    cat >> "$tmp/notes" <<NOTES

**Welche Datei?**
- Windows: \`…-windows-x86_64.zip\` entpacken und \`SongStreamer.exe\` starten
- Mac mit Apple-Chip: \`…-macos-arm64.zip\` entpacken und in „Programme“ ziehen
- Linux: \`…-linux-x86_64.tar.gz\`

Für Videos wird zusätzlich FFmpeg gebraucht, siehe [Anleitung](https://github.com/$repo/blob/$tag/docs/ANLEITUNG.md).
NOTES
    perl -MJSON::PP -MEncode -0777 -e '
        my ($tag, $file) = @ARGV;
        open my $f, "<", $file or die; my $body = decode("UTF-8", <$f>);
        (my $v = $tag) =~ s/^v//;
        print encode_json({ tag_name => $tag, name => "SongStreamer $v", body => $body });
    ' "$tag" "$tmp/notes" > "$tmp/request"
    code=$(call -o "$tmp/release" -w '%{http_code}' -X POST -d @"$tmp/request" "$api")
fi
case "$code" in
    200|201) ;;
    *) echo "GitHub antwortet mit $code: $(field message "$tmp/release")"; exit 1 ;;
esac
id=$(field id "$tmp/release")
echo "Release: $(field html_url "$tmp/release")"
for f in "$@"; do
    [ -f "$f" ] || continue
    name=$(basename "$f")
    if perl -MJSON::PP -0777 -e '
        my $n = shift; open my $f, "<", shift or die;
        exit((grep { $_->{name} eq $n } @{ decode_json(<$f>)->{assets} }) ? 0 : 1);
    ' "$name" "$tmp/release"; then
        echo "schon da: $name"
        continue
    fi
    code=$(call -o "$tmp/asset" -w '%{http_code}' -X POST \
        -H 'Content-Type: application/octet-stream' --data-binary @"$f" \
        "https://uploads.github.com/repos/$repo/releases/$id/assets?name=$name")
    [ "$code" = 201 ] || { echo "Hochladen von $name fehlgeschlagen ($code)"; exit 1; }
    echo "hochgeladen: $name"
done
