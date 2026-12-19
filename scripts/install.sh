#!/bin/sh
# Download a pinned Salem release, or use an already downloaded release directory.
set -eu
version=0.1.0-alpha.3
repo=mrhaubrich/salem
case "$(uname -s):$(uname -m)" in
  Linux:x86_64) platform=linux-x86_64 ;;
  Darwin:arm64) platform=macos-arm64 ;;
  Darwin:x86_64) platform=macos-x86_64 ;;
  *) echo "No Salem package for this OS and CPU" >&2; exit 1 ;;
esac
name=salem-$platform.tar.gz
dest=${SALEM_INSTALL_DIR:-"$HOME/.local/bin"}
case "$dest" in /*) ;; *) echo "Use an absolute installation directory" >&2; exit 1 ;; esac
umask 077
work=$(mktemp -d)
stage=
cleanup() {
  if [ -n "$stage" ]; then rm -f "$stage"; fi
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
for file in SHA256SUMS "$name"; do
  if [ -n "${SALEM_RELEASE_DIR:-}" ]; then
    cp "$SALEM_RELEASE_DIR/$file" "$work/$file"
  else
    curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 \
      "https://github.com/$repo/releases/download/v$version/$file" -o "$work/$file"
  fi
done
expected=$(awk -v name="$name" '$2==name {print $1}' "$work/SHA256SUMS")
if command -v sha256sum >/dev/null 2>&1; then
  sum=$(sha256sum "$work/$name")
else
  sum=$(shasum -a 256 "$work/$name")
fi
[ "${sum%% *}" = "$expected" ] || { echo "Salem checksum mismatch" >&2; exit 1; }
if [ "${SALEM_VERIFY_ATTESTATION:-0}" = 1 ]; then
  gh attestation verify "$work/$name" --repo "$repo" --signer-workflow "$repo/.github/workflows/check.yml"
fi
tar -xOzf "$work/$name" salem/salem >"$work/salem"
chmod 755 "$work/salem"
[ "$("$work/salem" --version)" = "salem $version" ] || exit 1
mkdir -p "$dest"
[ ! -L "$dest/salem" ] && [ ! -d "$dest/salem" ] || exit 1
stage=$(mktemp "$dest/.salem.XXXXXXXX")
cp "$work/salem" "$stage"
chmod 755 "$stage"
mv -f "$stage" "$dest/salem"
stage=
printf 'Installed Salem %s in %s\n' "$version" "$dest"
case ":$PATH:" in *":$dest:"*) ;; *) printf 'Add %s to your PATH.\n' "$dest" ;; esac
