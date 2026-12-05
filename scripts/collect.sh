#!/usr/bin/env bash
# Put a build made on another machine into this version's release directory.
#
#   scripts/collect.sh 0.2.0 windows-x64 path/to/bionichat-windows-x64.zip
#
# Then run scripts/release.sh 0.2.0 on the machine that holds the signing key:
# the manifest is rebuilt from dist/<version>/ only, so both targets end up in
# one signed document with their own hashes.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
version="${1:?usage: scripts/collect.sh <version> <target> <zip>}"
version="${version#v}"
target="${2:?usage: scripts/collect.sh <version> <target> <zip>}"
archive="${3:?usage: scripts/collect.sh <version> <target> <zip>}"

[[ -f "$archive" ]] || { echo "collect: no such file: $archive" >&2; exit 1; }

# The artifact must carry the executable the updater extracts, or the release
# would publish an archive every install refuses.
expected="bionichat"
[[ "$target" == windows-* ]] && expected="bionichat.exe"
python3 - "$archive" "$expected" <<'PY'
import sys, zipfile
archive, expected = sys.argv[1], sys.argv[2]
names = zipfile.ZipFile(archive).namelist()
if expected not in names:
    sys.exit(f"collect: {archive} does not hold {expected} at its root (has {names})")
PY

out="$ROOT/dist/$version/$target"
mkdir -p "$out"
cp "$archive" "$out/bionichat-$target.zip"
echo "collect: $out/bionichat-$target.zip ($(stat -c %s "$out/bionichat-$target.zip" 2>/dev/null || stat -f %z "$out/bionichat-$target.zip") bytes)"
echo "collect: now run scripts/release.sh $version to sign the manifest"
