#!/bin/sh
# Download a pinned Salem release, or use an already downloaded release directory.
set -eu
version=1.2.0
repo=mrhaubrich/salem
rollback=0
uninstall=0
confirm_stopped=0
fail() { echo "$*" >&2; exit 1; }
for arg do
  case "$arg" in
    --rollback) rollback=1 ;;
    --uninstall) uninstall=1 ;;
    --confirm-stopped) confirm_stopped=1 ;;
    *) fail "Usage: $0 [--confirm-stopped] [--rollback | --uninstall]" ;;
  esac
done
dest=${SALEM_INSTALL_DIR:-"$HOME/.local/bin"}
case "$dest" in /*) ;; *) fail 'Use an absolute installation directory' ;; esac
umask 077
work=
stage=
locked=0
removal_marker=
cleanup() {
  if [ -n "$stage" ]; then rm -rf "$stage"; fi
  if [ -n "$work" ]; then rm -rf "$work"; fi
  if [ -n "$removal_marker" ]; then rm -f "$removal_marker"; fi
  if [ "$locked" = 1 ]; then rm -f "$lock/pid"; rmdir "$lock"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sum=$(sha256sum <"$1") || return 1
  else
    sum=$(shasum -a 256 <"$1") || return 1
  fi
  printf '%s\n' "${sum%% *}"
}

check_file() {
  [ ! -L "$1" ] && { [ ! -e "$1" ] || [ -f "$1" ]; } || fail "Unexpected Salem installation file: $1"
}

read_receipt() {
  check_file "$1"
  [ -f "$1" ] && read -r incoming prior <"$1" || fail "Missing or invalid Salem upgrade receipt: $1"
  for digest in "$incoming" "$prior"; do
    case "$digest" in *[!0-9a-f]*|'') fail "Invalid Salem upgrade receipt: $1" ;; esac
    [ "${#digest}" = 64 ] || fail "Invalid Salem upgrade receipt: $1"
  done
}

require_stopped() {
  [ "$confirm_stopped" = 1 ] || fail 'Stop all Salem CLI and MCP writers, then rerun with --confirm-stopped.'
}

# Pending state survives replacement and is retired only after the backup and
# receipt are published. Comparing the installed hash detects which side won.
finish_upgrade() {
  [ ! -L "$pending" ] || fail "Unexpected linked Salem upgrade directory: $pending"
  [ ! -e "$pending" ] && return 0
  [ -d "$pending" ] || fail "Unexpected Salem upgrade directory: $pending"
  read_receipt "$pending/sha256"
  if [ "$installed_hash" = "$incoming" ]; then
    check_file "$pending/previous"
    [ -f "$pending/previous" ] && [ "$(hash_file "$pending/previous")" = "$prior" ] ||
      fail 'Salem upgrade backup checksum mismatch'
    cp -p "$pending/previous" "$stage/previous"
    cp "$pending/sha256" "$stage/sha256"
    mv -f "$stage/previous" "$backup"
    mv -f "$stage/sha256" "$receipt"
  else
    [ "$installed_hash" = "$prior" ] || fail 'Salem interrupted upgrade checksum mismatch'
  fi
  mv "$pending" "$stage/finished"
  rm -rf "$stage/finished"
}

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
  elif result=$("$bin" "$skill_command" "$skills" 2>&1); then
    case "$result" in
      *'"action":"unchanged"'*) action=unchanged ;;
      *'"action":"updated"'*) action=updated ;;
      *'"action":"restored"'*) action=restored ;;
      *) action=installed ;;
    esac
    printf '%s skill %s: %s/salem/SKILL.md\n' "$agent" "$action" "$skills"
  else
    echo "$agent skill skipped (check existing files or permissions): $skills"
  fi
  if [ "$rollback" = 1 ]; then return 0; fi
  if [ "$agent" = opencode ] && [ -e "$profile/opencode.jsonc" ]; then
    echo "$agent MCP skipped (JSONC profile): $profile/opencode.jsonc"
  elif result=$("$bin" client "$agent" install "$config" 2>&1); then
    echo "$agent MCP installed: $config"
  elif printf '%s\n' "$result" | grep -Eq 'Error: (Salem already configured|existing or incompatible mcp_servers entry)$'; then
    echo "$agent MCP preserved (existing or incompatible entry): $config"
  else
    echo "$agent MCP skipped (check configuration, backup or permissions): $config"
  fi
}
setup_agents() {
  # Only consider existing user profiles. Never search a checkout for configuration.
  if [ "${SALEM_NO_AGENTS:-0}" = 1 ]; then
    echo 'Agent setup skipped.'
    return 0
  fi
  detected=0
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
}

if [ "$uninstall" = 1 ]; then
  [ "$rollback" = 0 ] || fail 'Choose rollback or uninstall'
  require_stopped
  [ -d "$dest" ] || fail 'Salem installation directory does not exist'
  dest=$(cd -P "$dest" && pwd -P)
  bin="$dest/salem"
  pending="$dest/.salem-upgrade"
  lock="$dest/.salem-install.lock"
  check_file "$bin"
  [ -x "$bin" ] || fail 'Salem executable not found'
  case "$("$bin" --version)" in 'salem '*) ;; *) fail 'Unexpected executable' ;; esac
  [ ! -e "$pending" ] && [ ! -L "$pending" ] || fail 'Resolve the pending upgrade first'
  mkdir "$lock" 2>/dev/null || fail 'Salem installation lock unavailable'
  locked=1
  printf '%s\n' "$$" >"$lock/pid"
  marker="$dest/.salem-removing"
  (set -C; : >"$marker") 2>/dev/null || fail 'An uninstall is already pending'
  removal_marker=$marker
  "$bin" daemon uninstall
  "$bin" check-daemon-services "$bin"
  rm -f "$bin"
  echo 'Removed Salem executable. Project data, backups and agent configurations were preserved.'
  exit 0
fi

if [ "$rollback" = 1 ]; then
  [ -d "$dest" ] || fail "Salem installation directory does not exist: $dest"
else
  case "$(uname -s):$(uname -m)" in
    Linux:x86_64) platform=linux-x86_64 ;;
    Darwin:arm64) platform=macos-arm64 ;;
    Darwin:x86_64) platform=macos-x86_64 ;;
    *) fail 'No Salem package for this OS and CPU' ;;
  esac
  name=salem-$platform.tar.gz
  work=$(mktemp -d)
  for file in SHA256SUMS "$name"; do
    if [ -n "${SALEM_RELEASE_DIR:-}" ]; then
      cp "$SALEM_RELEASE_DIR/$file" "$work/$file"
    else
      curl -fsSL --proto '=https' --proto-redir '=https' --retry 3 \
        "https://github.com/$repo/releases/download/v$version/$file" -o "$work/$file"
    fi
  done
  expected=$(awk -v name="$name" '$2==name {print $1}' "$work/SHA256SUMS")
  [ "$(hash_file "$work/$name")" = "$expected" ] || fail 'Salem checksum mismatch'
  if [ "${SALEM_VERIFY_ATTESTATION:-0}" = 1 ]; then
    gh attestation verify "$work/$name" --repo "$repo" --signer-workflow "$repo/.github/workflows/check.yml"
  fi
  tar -xOzf "$work/$name" salem/salem >"$work/salem"
  chmod 755 "$work/salem"
  [ "$("$work/salem" --version)" = "salem $version" ] || fail 'Unexpected Salem version'
  mkdir -p "$dest"
fi

dest=$(cd -P "$dest" && pwd -P)
bin="$dest/salem"
backup="$dest/salem.previous"
receipt="$dest/.salem-previous.sha256"
pending="$dest/.salem-upgrade"
lock="$dest/.salem-install.lock"

if ! mkdir "$lock" 2>/dev/null; then
  fail "Salem installation lock unavailable at $lock. Check its pid file and remove a stale lock only after verifying the installer has stopped."
fi
locked=1
printf '%s\n' "$$" >"$lock/pid"
for file in "$bin" "$backup" "$receipt"; do check_file "$file"; done
stage=$(mktemp -d "$dest/.salem-stage.XXXXXXXX")
installed_hash=
if [ -f "$bin" ]; then installed_hash=$(hash_file "$bin"); fi
finish_upgrade

# An optional handoff binds this installation to a drained workspace.
handoff=0
if [ -n "${SALEM_UPDATE_WORKSPACE:-}${SALEM_UPDATE_RECEIPT:-}" ]; then
  [ -n "${SALEM_UPDATE_WORKSPACE:-}" ] && [ -n "${SALEM_UPDATE_RECEIPT:-}" ] ||
    fail 'Both update workspace and receipt are required'
  require_stopped
  [ -f "$bin" ] || fail 'An existing Salem installation is required for a handoff'
  cp -p "$bin" "$stage/handoff"
  handoff=1
fi
finish_handoff() {
  if [ "$handoff" = 1 ]; then
    "$stage/handoff" update-handoff finish "$SALEM_UPDATE_WORKSPACE" "$SALEM_UPDATE_RECEIPT" "$1" "$2" "$bin" "$3"
  fi
}

if [ "$rollback" = 1 ]; then
  [ -f "$backup" ] || fail 'No previous Salem installation to restore'
  read_receipt "$receipt"
  [ "$(hash_file "$backup")" = "$prior" ] || fail 'Salem previous binary checksum mismatch'
  if [ "$handoff" = 1 ]; then
    target=$("$backup" --version)
    case "$target" in 'salem '*) target=${target#salem } ;; *) fail 'Invalid backup version' ;; esac
    "$stage/handoff" update-handoff check "$SALEM_UPDATE_WORKSPACE" "$SALEM_UPDATE_RECEIPT" rollback "$target"
  fi
  if [ "$installed_hash" = "$prior" ]; then
    if [ "$handoff" = 1 ]; then finish_handoff rollback "$target" "$backup"; fi
    printf 'Previous Salem binary already restored at %s\n' "$bin"
    exit 0
  fi
  [ "$installed_hash" = "$incoming" ] || fail 'Salem installed binary checksum mismatch'
  require_stopped
  "$bin" check-daemon-services "$bin"
  "$bin" check-writers "$dest"
  cp -p "$backup" "$stage/salem"
  skill_command=rollback-skill
  setup_agents
  mv -f "$stage/salem" "$bin"
  if [ "$handoff" = 1 ]; then finish_handoff rollback "$target" "$backup"; fi
  printf 'Restored previous Salem binary at %s\n' "$bin"
  exit 0
fi

if [ "$handoff" = 1 ]; then
  archive=$(cd -P "$work" && pwd -P)/$name
  "$stage/handoff" update-handoff check "$SALEM_UPDATE_WORKSPACE" "$SALEM_UPDATE_RECEIPT" activate "$version" "$archive"
fi
release_hash=$(hash_file "$work/salem")
if [ -n "$installed_hash" ] && [ "$installed_hash" != "$release_hash" ]; then
  require_stopped
  "$work/salem" check-daemon-services "$bin"
fi
"$work/salem" check-writers "$dest"
if [ "$installed_hash" != "$release_hash" ]; then
  cp -p "$work/salem" "$stage/salem"
  if [ -n "$installed_hash" ]; then
    mkdir "$stage/upgrade"
    cp -p "$bin" "$stage/upgrade/previous"
    printf '%s %s\n' "$release_hash" "$installed_hash" >"$stage/upgrade/sha256"
    mv "$stage/upgrade" "$pending"
  fi
  mv -f "$stage/salem" "$bin"
  installed_hash=$release_hash
  finish_upgrade
fi
if [ "$handoff" = 1 ]; then
  release_file=$(cd -P "$work" && pwd -P)/salem
  finish_handoff activate "$version" "$release_file"
fi
printf 'Installed Salem %s in %s\n' "$version" "$dest"
case ":$PATH:" in *":$dest:"*) ;; *) printf 'Add %s to your PATH.\n' "$dest" ;; esac
skill_command=upgrade-skill
setup_agents
