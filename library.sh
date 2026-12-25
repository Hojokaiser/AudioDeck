#!/bin/bash
# The shared profile library:  ./library.sh add <file.zip> | build | publish
set -euo pipefail
cd "$(dirname "$0")"
REPO=Hojokaiser/AudioDeck OUT=dist/library
deck() { ./build.sh run --release -q -- "$@"; }

add() {
  local w; w=$(mktemp -d)
  XDG_DATA_HOME="$w" deck --install "$1"
  # what is new or different, before it goes in
  diff -rq "$w/AudioDeck/profiles/devices" library/devices | grep -v '^Only in library' || true
  cp -r "$w/AudioDeck/profiles/devices/." library/devices/
  rm -rf "$w"
  deck --validate library/devices
}
build() {
  rm -rf "$OUT"
  deck --validate library/devices
  deck --make-index library "$OUT" "AudioDeck library"
  deck --make-components "$OUT"
}
publish() {
  build
  local gh; gh=$(command -v gh || echo "$HOME"/.cache/audiodeck-gh/*/bin/gh)
  "$gh" release view library --repo "$REPO" >/dev/null 2>&1 || "$gh" release create library --repo "$REPO" --latest=false --title "Device profile library" --notes-file library/README.md
  "$gh" release upload library --repo "$REPO" --clobber "$OUT"/*.zip
  "$gh" release upload library --repo "$REPO" --clobber "$OUT/index.json" # last: it names the others
}
case "${1:-}" in add) add "$2" ;; build) build ;; publish) publish ;; *) sed -n 2p "$0"; exit 1 ;; esac
