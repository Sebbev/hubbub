#!/usr/bin/env bash
# Puts the version of the newest release in the file given, normally src/lib/site.ts.
# Needs TAG, such as v1.2.3, and FILES, the names of the files in that release, one on each line.
set -euo pipefail

file=$1

fail() {
	echo "::error::$1"
	exit 1
}

version=${TAG#v}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "The newest release is called \"$TAG\", which is not like v1.2.3"

# The website links to these names in the newest release.
missing=()
for name in HubbubSetup.exe Hubbub.dmg hubbub.rpm hubbub.deb hubbub.flatpak; do
	grep -qxF "$name" <<<"$FILES" || missing+=("$name")
done
((${#missing[@]} == 0)) || fail "Release $TAG lacks ${missing[*]}, so that download fails on the website. Add it, then run this again"

line="^export const version = '[^']*';"
count=$(grep -cE "$line" "$file" || true)
[[ $count == 1 ]] || fail "$file should have one line with \"export const version = '...';\" but has $count"

sed -i -E "s/$line/export const version = '$version';/" "$file"
echo "The website says $version"
