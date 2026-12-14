#!/bin/bash
# Builds everything people download, into dist/:  ./package.sh [flatpak] [windows]
set -euo pipefail
cd "$(dirname "$0")"
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
T=${CARGO_TARGET_DIR:-$([ -f "$HOME/.cache/audiodeck-build/env.sh" ] && echo "$HOME/.cache/audiodeck-build/target" || echo "$PWD/target")}
export CARGO_TARGET_DIR="$T"
# keep this PC's folder names out of the programs
export RUSTFLAGS="--remap-path-prefix=$HOME=/build ${RUSTFLAGS:-}" CFLAGS="-ffile-prefix-map=$HOME=/build ${CFLAGS:-}"
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p dist
[ $# -gt 0 ] || set -- flatpak windows

extras() { # licences and guides for a download folder
  mkdir -p "$1"; sed '/^| !\[/d; /^| | |$/d; /^|---|---|$/d' README.md > "$1/README.md"; cp assets/fonts/Inter-LICENSE.txt assets/fonts/MDI-LICENSE.txt "$1/"
}

flatpak() {
  local id=org.audiodeck.AudioDeck c="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build" b
  if command -v flatpak-builder >/dev/null; then b=(flatpak-builder); else b=(command flatpak run org.flatpak.Builder); fi
  "${b[@]}" --user --force-clean --disable-rofiles-fuse --state-dir="$c/flatpak-state" --repo="$c/flatpak-repo" "$c/flatpak-app" "packaging/flatpak/$id.yml"
  # the runtime is fetched from Flathub when the file is installed
  command flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$c/flatpak-repo" "dist/AudioDeck-$V.flatpak" "$id"
  rm -rf "$c/flatpak-app"
}

windows() {
  # crt-static: the program must not need libunwind.dll, which Windows doesn't have
  RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static" ./build.sh build --release --target x86_64-pc-windows-gnullvm
  ! grep -qa 'libunwind\.dll' "$T/x86_64-pc-windows-gnullvm/release/audiodeck.exe" || { echo "error: AudioDeck.exe needs libunwind.dll" >&2; exit 1; }
  local d="$W/AudioDeck"
  mkdir "$d"; cp "$T/x86_64-pc-windows-gnullvm/release/audiodeck.exe" "$d/AudioDeck.exe"; cp -r profiles "$d/"; extras "$d"
  rm -f "dist/AudioDeck-$V-windows-x64.zip"
  (cd "$W" && python3 -m zipfile -c out.zip AudioDeck) && mv "$W/out.zip" "dist/AudioDeck-$V-windows-x64.zip"
}

for x in "$@"; do "$x"; done
! grep -rqa "$HOME/" "$T"/x86_64-pc-windows-gnullvm/release/audiodeck.exe 2>/dev/null || { echo "error: a program contains this PC's folder names" >&2; exit 1; }
(cd dist && sha256sum -- *"$V"* > SHA256SUMS && ls -lh)
