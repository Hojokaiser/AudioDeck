#!/bin/sh
# cargo wrapper for this PC's private toolchain, see docs/BUILDING.md
[ -f "$HOME/.cache/audiodeck-build/env.sh" ] && . "$HOME/.cache/audiodeck-build/env.sh" && export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/audiodeck-build/target}"
exec cargo "$@"
