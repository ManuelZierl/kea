#!/usr/bin/env bash
# Exercise the real workspace and child processes, not just a tab collection.
set -Eeuo pipefail
export PYTHONDONTWRITEBYTECODE=1
source scripts/smoke-input.sh
mkdir -p smoke-artifacts
exec > >(tee smoke-artifacts/tabs-acceptance.log) 2>&1
export XDG_RUNTIME_DIR="$(mktemp -d)"
chmod 700 "$XDG_RUNTIME_DIR"
export KEA_SETTINGS="$XDG_RUNTIME_DIR/settings.conf"
export KEA_KEYBINDINGS="$XDG_RUNTIME_DIR/keybindings.conf"
export KEA_MEMORY_DIR="$XDG_RUNTIME_DIR/memories"
export SHELL=/bin/bash
export HISTFILE="$XDG_RUNTIME_DIR/bash-history"
printf 'check_for_updates = false\ntheme = dark\n' > "$KEA_SETTINGS"
: > "$KEA_KEYBINDINGS"
window=''; pid=''
cleanup() {
  local status=$?
  if [[ $status -ne 0 ]]; then
    # Startup can fail before there is a window to capture. Keep evidence from
    # the display and the owned process instead of an empty artifact/log.
    timeout 5s import -window "${window:-root}" smoke-artifacts/tabs-failure.png || true
    tail -n 80 smoke-artifacts/tabs.log >&2 || true
    if [[ -n "$pid" ]]; then ps -p "$pid" -o pid=,stat=,etime=,comm= >&2 || true; fi
  fi
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
  rm -rf "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT
trap 'echo "Tab smoke failed at line $LINENO: $BASH_COMMAND" >&2' ERR
./target/debug/kea --direct -- python3 scripts/terminal-fixture.py smoke-artifacts/tab-a.bin >smoke-artifacts/tabs.log 2>&1 & pid=$!
# The first software-rendered window can take more than ten seconds on a cold
# CI runner. Wait for an actual visible window, never a fixed startup sleep.
for _ in $(seq 1 300); do
  if ! kill -0 "$pid" 2>/dev/null; then
    echo 'Kea exited before its first window became visible.' >&2
    exit 1
  fi
  window=$(xdotool search --onlyvisible --name '^Kea$' 2>/dev/null | tail -1 || true)
  [[ -z "$window" ]] || break
  sleep .1
done
[[ -n "$window" ]] || { echo 'No visible Kea window within the bounded startup wait.' >&2; exit 1; }
xdotool windowfocus --sync "$window"
sleep 1
key() {
  local chord
  for chord in "$@"; do
    xdotool key --clearmodifiers --delay 50 "$chord"
    sleep .2
  done
}
assert_draft() {
  local actual=''
  key ctrl+a ctrl+c
  for _ in $(seq 1 30); do
    actual=$(timeout .5s xclip -selection clipboard -t UTF8_STRING -o 2>/dev/null || true)
    [[ "$actual" != "$1" ]] || return 0
    sleep .1
  done
  printf 'Expected draft <%s>, got <%s>\n' "$1" "$actual" >&2
  return 1
}
confirm_close() {
  key ctrl+shift+w
  sleep .3
  # Confirm button in the standard 480px dialog at the 1050x780 fixture size.
  smoke_click 710 275
  sleep .4
}
key ctrl+l
xdotool type --clearmodifiers 'draft-A'
key ctrl+shift+t
sleep .5
# Get the new local shell's identity through its own terminal. Never inspect or
# kill unrelated processes; later verify closing this tab reaps this exact child.
key ctrl+l
xdotool type --clearmodifiers "echo \$\$ > '$XDG_RUNTIME_DIR/tab-b.pid'"
key Return
for _ in $(seq 1 50); do
  [[ ! -s "$XDG_RUNTIME_DIR/tab-b.pid" ]] || break
  sleep .1
done
shell_pid=$(cat "$XDG_RUNTIME_DIR/tab-b.pid")
[[ "$shell_pid" =~ ^[0-9]+$ ]]
kill -0 "$shell_pid"
key ctrl+l
xdotool type --clearmodifiers 'draft-B'
assert_draft draft-B
# Move this exact live shell out and back. A stale source subscription would
# make the next Ctrl+Tab after the move act on the old window (or do nothing).
original=$window
smoke_click 265 17
for _ in {1..60}; do
  detached=$(xdotool search --onlyvisible --pid "$pid" --name '^Kea$' | grep -vx "$original" | tail -1 || true)
  [[ -z "$detached" ]] || break
  sleep .1
done
[[ -n "$detached" ]]
window=$detached
xdotool windowfocus --sync "$window"
sleep .6
printf sentinel | xclip -selection clipboard
assert_draft draft-B
kill -0 "$shell_pid"
smoke_click 380 17
for _ in {1..60}; do
  if ! xdotool search --onlyvisible --pid "$pid" --name '^Kea$' | grep -qx "$detached"; then break; fi
  sleep .1
done
[[ "$(xdotool search --onlyvisible --pid "$pid" --name '^Kea$')" == "$original" ]]
window=$original
xdotool windowfocus --sync "$window"
sleep .4
printf sentinel | xclip -selection clipboard
assert_draft draft-B
kill -0 "$shell_pid"
echo 'Live shell and draft survived window transfer and return.'
if [[ ${KEA_TEST_WINDOW_DRAG:-0} == 1 ]]; then
  # Requires a 2300x900 X11 display with space for two non-overlapping windows.
  xdotool windowmove "$window" 0 0
  sleep .3
  drag_tab() {
    xdotool mousemove --window "$window" "$1" 51
    sleep .2
    xdotool mousedown 1
    sleep .2
    xdotool mousemove_relative -- 12 0
    sleep .2
    xdotool mousemove "$2" "$3"
    sleep .3
    if [[ ${4:-} == cancel ]]; then
      xdotool windowfocus --sync "$window"
      # --clearmodifiers also releases the held mouse button before Escape.
      xdotool key Escape
      sleep .2
    fi
    xdotool mouseup 1
    sleep .7
  }
  drag_tab 161 1350 250 cancel
  [[ "$(xdotool search --onlyvisible --pid "$pid" --name '^Kea$')" == "$original" ]]
  drag_tab 161 20 51
  smoke_click 44 51
  assert_draft draft-B
  drag_tab 44 240 51
  smoke_click 46 51
  assert_draft draft-A
  smoke_click 161 51
  assert_draft draft-B
  drag_tab 161 1350 250
  detached=$(xdotool search --onlyvisible --pid "$pid" --name '^Kea$' | grep -vx "$original" | tail -1)
  [[ -n "$detached" ]]
  window=$detached
  xdotool windowmove "$window" 1150 0
  xdotool windowfocus --sync "$window"
  sleep .4
  printf sentinel | xclip -selection clipboard
  assert_draft draft-B
  drag_tab 47 220 51
  [[ "$(xdotool search --onlyvisible --pid "$pid" --name '^Kea$')" == "$original" ]]
  window=$original
  xdotool windowfocus --sync "$window"
  sleep .4
  printf sentinel | xclip -selection clipboard
  assert_draft draft-B
  kill -0 "$shell_pid"
  echo 'Drag cancellation, detachment and cross-window drop passed.'
fi
key ctrl+Tab
assert_draft draft-A
# Only A's child receives this character; the other shell stays independent.
key ctrl+l
xdotool type --clearmodifiers 'a'
key ctrl+l ctrl+Tab
assert_draft draft-B
key ctrl+shift+Prior
assert_draft draft-B
key ctrl+Tab
assert_draft draft-A
key ctrl+Tab
assert_draft draft-B
# Closing a live session must prompt; cancellation preserves the context.
key ctrl+shift+w
sleep .5
import -window "$window" smoke-artifacts/tabs-close-confirm.png
key Escape
sleep .3
assert_draft draft-B
# Reorder back and confirm mouse activation retains the original draft.
key ctrl+shift+Next
smoke_click 75 51
sleep .3
assert_draft draft-A
python3 - <<'PY'
from pathlib import Path
actual = Path('smoke-artifacts/tab-a.bin').read_bytes()
assert actual == b'a', actual
PY
import -window "$window" smoke-artifacts/terminal-tabs.png
# Confirmed close must dispose the child, not just hide a retained session view.
key ctrl+Tab
key ctrl+a
xdotool type --clearmodifiers 'echo workspace-recall-B'
key ctrl+Return
sleep .5
# Only the shell tab was submitted. Search after closing it from the other
# tab, with history persistence disabled, then verify the raw PTY was untouched.
smoke_click 160 51
smoke_click 100 116
confirm_close
assert_draft draft-A
for _ in $(seq 1 50); do
  kill -0 "$shell_pid" 2>/dev/null || break
  sleep .1
done
if kill -0 "$shell_pid" 2>/dev/null; then
  echo 'Closed terminal child is still alive' >&2
  exit 1
fi
key ctrl+a BackSpace ctrl+r
sleep .5
key Return
assert_draft 'echo workspace-recall-B'
[[ "$(cat smoke-artifacts/tab-a.bin)" == a ]]
echo 'Session-only recall from the closed shell tab did not write to the other PTY.'
# Closing the last terminal leaves usable chrome, including its shortcut focus.
confirm_close
key ctrl+shift+t
sleep .5
xdotool type --clearmodifiers 'draft-C'
assert_draft draft-C
import -window "$window" smoke-artifacts/tabs-reopened.png
echo 'Independent drafts, child input, cycling/reordering, mouse activation, close cancellation/confirmation, child cleanup and empty-workspace reopening passed.'
