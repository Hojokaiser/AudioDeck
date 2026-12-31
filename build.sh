#!/bin/sh
# ./build.sh [flatpak appimage store portable setup]: the packages, all of them if none is named. Anything else goes to cargo.
case "${1:-setup}" in
  flatpak|appimage|store|portable|setup) [ $# -gt 0 ] || set -- flatpak appimage store portable setup; exec "$(dirname "$0")/package.sh" "$@" ;;
esac
# cargo wrapper for this PC's private toolchain, see docs/BUILDING.md
[ -f "$HOME/.cache/audiodeck-build/env.sh" ] && . "$HOME/.cache/audiodeck-build/env.sh" && export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/audiodeck-build/target}"
exec cargo "$@"
