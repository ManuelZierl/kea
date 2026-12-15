#!/usr/bin/env bash
# Run inside an isolated Xvfb display with the same environment as smoke-linux.sh.
set -euo pipefail
tmp=$(mktemp -d)
pid=''
cleanup() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
export HOME="$tmp" SHELL=/bin/bash XDG_RUNTIME_DIR="$tmp" XDG_STATE_HOME="$tmp/state" XDG_DATA_HOME="$tmp/data"
export KEA_SETTINGS="$tmp/settings" KEA_KEYBINDINGS="$tmp/keys" KEA_MEMORY_DIR="$tmp/memory"
touch "$KEA_KEYBINDINGS"
snapshot="$XDG_STATE_HOME/kea/sessions/draft-recovery/unsent.kea"
start() {
  printf 'check_for_updates = false\ndraft_recovery = %s\n' "$1" > "$KEA_SETTINGS"
  ./target/debug/kea --direct -- python3 scripts/terminal-fixture.py "$tmp/input" &
  pid=$!
  window=$(timeout 12s xdotool search --sync --onlyvisible --pid "$pid" --name '^Kea$' | tail -1)
  xdotool windowfocus --sync "$window"
  sleep 1
  key ctrl+l
}
crash() {
  [[ ! -s "$tmp/input" ]]
  kill -KILL "$pid"
  wait "$pid" 2>/dev/null || [[ $? == 137 ]]
  pid=''
}
key() {
  for chord in "$@"; do
    xdotool key --clearmodifiers --delay 50 "$chord"
    sleep .2
  done
}
paste() {
  printf '%s' "$1" | xclip -selection clipboard
  key ctrl+v
}
expect() {
  printf 'sentinel' | xclip -selection clipboard
  key ctrl+a ctrl+c
  [[ "$(timeout 3s xclip -selection clipboard -o)" == "$1" ]]
}
first=$'draft α\nline two'
second='unsent 🦜'
start false
paste "$first"
sleep .5
crash
[[ ! -e "$snapshot" ]]
start true
paste "$first"
key ctrl+shift+t
sleep .7
paste "$second"
for _ in {1..50}; do
  if [[ -s "$snapshot" ]] && grep -aqF "$second" "$snapshot"; then break; fi
  sleep .1
done
grep -aqF "$second" "$snapshot"
crash
start true
expect "$first"
key alt+Page_Down
expect "$second"
[[ ! -s "$tmp/input" ]]
echo 'Crash recovery restored both ordered Unicode drafts without sending input.'
crash

# Fail closed on damaged state, but leave the composer usable and preserve
# the original file for manual recovery.
printf 'truncated' > "$snapshot"
start true
paste "$second"
expect "$second"
crash
[[ $(cat "$snapshot") == truncated ]]

# A regular file where the worker needs a directory fails even as root.
mv "${snapshot%/*}" "$tmp/previous"
printf 'blocked' > "${snapshot%/*}"
start true
paste "$first"
expect "$first"
crash
[[ $(cat "${snapshot%/*}") == blocked ]]
echo 'Damaged and unavailable recovery storage preserved editing without sending input.'
