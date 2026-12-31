#!/bin/sh
# Download a pinned Salem release, or use an already downloaded release directory.
set -eu
version=0.14.0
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

# Only consider existing user profiles. Never search a checkout for configuration.
if [ "${SALEM_NO_AGENTS:-0}" = 1 ]; then
  echo 'Agent setup skipped.'
  exit 0
fi
detected=0
setup_agent() {
  agent=$1 profile=$2 config=$3 skills=$4
  [ -d "$profile" ] || return 0
  detected=1
  case "$profile" in /*) ;; *) echo "$agent skipped (relative profile)"; return 0 ;; esac
  if [ "$(cd -P "$profile" && pwd -P)" != "$profile" ]; then
    echo "$agent skipped (noncanonical profile): $profile"
    return 0
  fi
  if [ -L "${skills%/*}" ]; then
    echo "$agent skill skipped (linked directory): $skills"
  elif result=$("$dest/salem" install-skill "$skills" 2>&1); then
    case "$result" in
      *'"action":"unchanged"'*) action=unchanged ;;
      *) action=installed ;;
    esac
    printf '%s skill %s: %s/salem/SKILL.md\n' "$agent" "$action" "$skills"
  else
    echo "$agent skill skipped (check existing files or permissions): $skills"
  fi
  if [ "$agent" = opencode ] && [ -e "$profile/opencode.jsonc" ]; then
    echo "$agent MCP skipped (JSONC profile): $profile/opencode.jsonc"
  elif result=$("$dest/salem" client "$agent" install "$config" 2>&1); then
    echo "$agent MCP installed: $config"
  elif printf '%s\n' "$result" | grep -Eq 'Error: (Salem already configured|existing or incompatible mcp_servers entry)$'; then
    echo "$agent MCP preserved (existing or incompatible entry): $config"
  else
    echo "$agent MCP skipped (check configuration, backup or permissions): $config"
  fi
}
codex=${CODEX_HOME:-"$HOME/.codex"}
xdg=${XDG_CONFIG_HOME:-"$HOME/.config"}
code="$xdg/Code/User"
if [ "$(uname -s)" = Darwin ]; then code="$HOME/Library/Application Support/Code/User"; fi
setup_agent codex "$codex" "$codex/config.toml" "$HOME/.agents/skills"
setup_agent claude "$HOME/.claude" "$HOME/.claude.json" "$HOME/.claude/skills"
setup_agent copilot "$HOME/.copilot" "$HOME/.copilot/mcp-config.json" "$HOME/.copilot/skills"
setup_agent vscode "$code" "$code/mcp.json" "$HOME/.agents/skills"
setup_agent opencode "$xdg/opencode" "$xdg/opencode/opencode.json" "$xdg/opencode/skills"
if [ "$detected" = 0 ]; then echo 'No supported agent profiles detected.'; fi
