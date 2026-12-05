#!/usr/bin/env bash
# Build one release target, then write and sign `latest.json`.
#
#   scripts/release.sh                      the version in Cargo.toml
#   scripts/release.sh --dry-run            build and print, write nothing
#
# What it will not do:
#   * sign with a key whose public half is not the one compiled into the app
#     (a mismatch is unfixable by update: every install would reject every
#     future manifest);
#   * build a manifest from more than one version directory, so a target from
#     the previous release can never be published under the new version's name;
#   * upload. Publishing needs an authenticated `gh`, and it is a deliberate
#     step — the commands are printed at the end.
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
KEY="${BIONICHAT_RELEASE_KEY:-$HOME/.config/bionichat/release-key.pem}"
REPO="youssefvdel/bionichat"
CHANNEL="stable"

version="${1:-}"
dry_run=false
[[ "${1:-}" == "--dry-run" ]] && { version=""; dry_run=true; }

die() { printf 'release: %s\n' "$*" >&2; exit 1; }

workspace_version=$(awk '/^\[workspace.package\]/{f=1;next} /^\[/{f=0} f && /^version = /{gsub(/[\" ]/,"",$0); sub(/^version=/,""); print; exit}' "$ROOT/Cargo.toml")
version="${version:-$workspace_version}"
[[ -n "$version" ]] || die "no version: pass one, or set [workspace.package] version in Cargo.toml"
[[ "$version" != v* ]] || die "'$version' carries a tag's v prefix; pass the bare version"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "'$version' is not a bare version (0.1.1)"

# One source: the workspace version. A release that disagrees with it would
# publish a build that lies about itself.
[[ "$version" == "$workspace_version" ]] || die "Cargo.toml says $workspace_version, not $version — bump [workspace.package] instead"
[[ -f "$KEY" ]] || die "no signing key at $KEY (openssl genpkey -algorithm ED25519 -out $KEY)"
# The release notes are the changelog section. A release without one either
# prints the previous version's notes or nothing.
grep -q "^## \[$version\]" "$ROOT/CHANGELOG.md" \
  || die "CHANGELOG.md has no '## [$version]' section — write it, then release"

# The public half of the signing key must be the constant the app verifies
# with. Derived the same way `update/mod.rs` documents: the last 32 bytes of the
# DER SubjectPublicKeyInfo.
key_pub=$(openssl pkey -in "$KEY" -pubout -outform DER | tail -c 32 | xxd -p -c 64)
compiled=$(sed -n 's/^pub const PUBLIC_KEY_HEX: &str = "\([0-9a-f]*\)";/\1/p' \
  "$ROOT/crates/bionichat-core/src/update/mod.rs")
[[ -n "$compiled" ]] || die "cannot read PUBLIC_KEY_HEX from update/mod.rs"
[[ "$key_pub" == "$compiled" ]] || die "the signing key is not the one the app trusts
  key:      $key_pub
  compiled: $compiled

Signing with this key would produce releases no install accepts."

target="${BIONICHAT_TARGET:-}"
if [[ -z "$target" ]]; then
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) target="linux-x64" ;;
    Linux-aarch64) target="linux-aarch64" ;;
    Darwin-arm64) target="macos-aarch64" ;;
    Darwin-x86_64) target="macos-x64" ;;
    MINGW*-x86_64*|MSYS*-x86_64*|CYGWIN*-x86_64*) target="windows-x64" ;;
    *) die "unknown platform; set BIONICHAT_TARGET" ;;
  esac
fi

exe="$ROOT/target/release/bionichat"
[[ "$target" == windows-* ]] && exe="$exe.exe"
artifact_name="bionichat-$target.zip"

echo "release: $version · $target"
echo "release: building"
cargo build --release -p bionichat --manifest-path "$ROOT/Cargo.toml"

out="$ROOT/dist/$version/$target"
artifact="$out/$artifact_name"

if $dry_run; then
  echo "release: dry run — would write $artifact and dist/$version/latest.json"
  echo "release: the binary is $(stat -c %s "$exe" 2>/dev/null || stat -f %z "$exe") bytes"
  exit 0
fi

mkdir -p "$out"
python3 - "$exe" "$ROOT/packaging/README.txt" "$artifact" <<'PY'
import sys, zipfile
exe, readme, artifact = sys.argv[1:4]
# One file that runs, one file that says how. `bionichat.exe` must sit at the
# archive root: that is the entry the updater extracts.
name = exe.rsplit('/', 1)[-1]
with zipfile.ZipFile(artifact, 'w', zipfile.ZIP_DEFLATED) as z:
    z.write(exe, name)
    z.write(readme, 'README.txt')
print(f"wrote {artifact}")
PY

# The manifest is built from this version's directory alone: every target must
# have its own artifact here, so a stale entry from the previous release can
# never be published under the new version's name.
python3 - "$ROOT/dist/$version" "$version" "$CHANNEL" "$REPO" <<'PY_MANIFEST'
import hashlib, json, pathlib, sys, datetime

root, version, channel, repo = sys.argv[1:5]
root = pathlib.Path(root)
targets = {}
for directory in sorted(p for p in root.iterdir() if p.is_dir()):
    artifact = directory / f"bionichat-{directory.name}.zip"
    if not artifact.is_file():
        # A target directory without its artifact means a collect step was
        # missed. Publishing without it is the silent mismatch this layout
        # exists to make impossible.
        sys.exit(f"release: {directory} has no {artifact.name} — collect that target first")
    data = artifact.read_bytes()
    targets[directory.name] = {
        "url": f"https://github.com/{repo}/releases/download/v{version}/bionichat-{directory.name}.zip",
        "size": len(data),
        "sha256": hashlib.sha256(data).hexdigest(),
    }
if not targets:
    sys.exit(f"release: no artifact under {root} — build or collect one first")
missing = [t for t in targets if (root / t / f"bionichat-{t}.zip").stat().st_size == 0]
if missing:
    sys.exit(f"release: empty artifact for {', '.join(missing)}")

manifest = {
    "version": version,
    "channel": channel,
    "published_at": datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'),
    "notes_url": f"https://github.com/{repo}/releases/tag/v{version}",
    "targets": targets,
}
(root / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n")
print(f"wrote {root / 'latest.json'} with {', '.join(targets)}")
PY_MANIFEST

openssl pkeyutl -sign -inkey "$KEY" -rawin -in "$ROOT/dist/$version/latest.json" -out /tmp/bionichat-release.sig
base64 -w0 /tmp/bionichat-release.sig > "$ROOT/dist/$version/latest.json.sig"
rm -f /tmp/bionichat-release.sig

# The one check that catches "the manifest does not belong to the tag".
cargo run --quiet --manifest-path "$ROOT/Cargo.toml" -p bionichat-core --example verify-manifest -- \
  "$ROOT/dist/$version/latest.json" "$ROOT/dist/$version/latest.json.sig" "$version" \
  || die "the manifest does not verify against the compiled key"

cat <<EOF

release: signed $version ($target)

The feed is a file on the \`update\` branch, not a release asset: GitHub's
/releases/latest follows the newest tag, so one tag created without the manifest
would break every install at once.

Publish, in this order:

  # 1. the manifest, on the update branch — every install reads this one
  git fetch origin update || true
  mkdir -p .release && cp dist/$version/latest.json dist/$version/latest.json.sig .release/
  git worktree add -B update /tmp/bionichat-update origin/update 2>/dev/null || git worktree add -B update /tmp/bionichat-update
  cp dist/$version/latest.json dist/$version/latest.json.sig /tmp/bionichat-update/
  git -C /tmp/bionichat-update add -A && git -C /tmp/bionichat-update commit -m "release $version"
  git -C /tmp/bionichat-update push origin update

  # 2. the builds — every target in this release, uploaded in one pass.
  #    || true because re-running a release that already exists must still
  #    upload the missing asset.
  gh release create v$version --title "v$version" --notes-file CHANGELOG.md || true
  for asset in dist/$version/*/*.zip; do gh release upload v$version "\$asset" --clobber; done

  # 3. prove the published URL is the manifest, not a 404
  curl -fsSL https://raw.githubusercontent.com/$REPO/update/latest.json | grep -q '"version": "$version"'

Other targets (a Windows build made on the PC, for example) go in first:

  scripts/collect.sh $version windows-x64 path/to/bionichat-windows-x64.zip

then run this script again — it rebuilds the manifest from dist/$version only.
EOF
