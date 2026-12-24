#!/usr/bin/env bash
set -euo pipefail

app=$(realpath "${1:-target/debug/veyra}")
work=$(mktemp -d)
xserver=
editor=
cleanup() {
  if [[ -n "$editor" ]]; then kill "$editor" 2>/dev/null || true; fi
  if [[ -n "$xserver" ]]; then kill "$xserver" 2>/dev/null || true; fi
  rm -rf "$work"
}
trap cleanup EXIT
Xvfb -screen 0 1280x900x24 -nolisten tcp -displayfd 3 3>"$work/display" >"$work/xserver.log" 2>&1 &
xserver=$!
for _ in {1..100}; do
  if [[ -s "$work/display" ]]; then break; fi
  sleep 0.03
done
export DISPLAY=":$(cat "$work/display")"
export GDK_BACKEND=x11
export VEYRA_HOME="$work/veyra"
mkdir -p "$VEYRA_HOME"
printf 'first\nsecond\n' >"$work/source.txt"
"$app" "$work/source.txt" >"$work/editor.log" 2>&1 &
editor=$!
window=$(timeout 8s xdotool search --sync --onlyvisible --name '^Veyra$' | head -1)
xdotool windowfocus --sync "$window"
sleep 0.4
xdotool key --clearmodifiers ctrl+shift+p
xdotool type 'vim'
xdotool key Return
xdotool type 'iNew text '
xdotool key Escape
xdotool type ':w'
xdotool key Return
for _ in {1..100}; do
  if [[ "$(head -1 "$work/source.txt")" == 'New text first' ]]; then break; fi
  sleep 0.03
done
if [[ "$(head -1 "$work/source.txt")" != 'New text first' ]]; then
  cat "$work/editor.log" "$work/source.txt"
  exit 1
fi
xdotool key --clearmodifiers ctrl+q
for _ in {1..100}; do
  if ! kill -0 "$editor" 2>/dev/null; then break; fi
  sleep 0.03
done
if kill -0 "$editor" 2>/dev/null; then
  cat "$work/editor.log"
  exit 1
fi
wait "$editor"
editor=

if [[ $# -ge 2 ]]; then
  "$app" --measure-input "$2" "$work/source.txt" >"$work/latency.log" 2>&1 &
  editor=$!
  window=$(timeout 8s xdotool search --sync --onlyvisible --name '^Veyra$' | head -1)
  xdotool windowfocus --sync "$window"
  sleep 0.4
  keys=()
  for _ in {1..48}; do keys+=(a); done
  xdotool key --delay 25 "${keys[@]}"
  wait "$editor"
  editor=
  awk '/^input_samples=40$/ {found=1} END {exit !found}' "$2"
fi
