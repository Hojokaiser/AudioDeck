#!/bin/bash
# Builds everything people download, into dist/:  ./package.sh [flatpak] [store] [zip]
set -euo pipefail
cd "$(dirname "$0")"
# the version is the time of the build: year.month.day.hour.minute
V=$(date +%Y.%m.%d.%H.%M)
echo "$V" > VERSION
sed -i "0,/<release version=\"[^\"]*\" date=\"[^\"]*\"/s//<release version=\"$V\" date=\"$(date +%F)\"/" packaging/flatpak/org.audiodeck.AudioDeck.metainfo.xml
T=${CARGO_TARGET_DIR:-$([ -f "$HOME/.cache/audiodeck-build/env.sh" ] && echo "$HOME/.cache/audiodeck-build/target" || echo "$PWD/target")}
export CARGO_TARGET_DIR="$T"
# keep this PC's folder names out of the programs
export RUSTFLAGS="--remap-path-prefix=$HOME=/build ${RUSTFLAGS:-}" CFLAGS="-ffile-prefix-map=$HOME=/build ${CFLAGS:-}"
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
mkdir -p dist
[ $# -gt 0 ] || set -- flatpak store

extras() { # licences and guides for a download folder
  mkdir -p "$1"; sed '/^| !\[/d; /^| | |$/d; /^|---|---|$/d' README.md > "$1/README.md"; cp assets/fonts/Inter-LICENSE.txt assets/fonts/MDI-LICENSE.txt "$1/"
}

flatpak() {
  local id=org.audiodeck.AudioDeck c="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build" b
  if command -v flatpak-builder >/dev/null; then b=(flatpak-builder); else b=(command flatpak run --no-documents-portal org.flatpak.Builder); fi
  "${b[@]}" --user --force-clean --disable-rofiles-fuse --state-dir="$c/flatpak-state" --repo="$c/flatpak-repo" "$c/flatpak-app" "packaging/flatpak/$id.yml"
  # the runtime is fetched from Flathub when the file is installed
  command flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$c/flatpak-repo" "dist/AudioDeck-$V.flatpak" "$id"
  rm -rf "$c/flatpak-app"
}

exe() { # AudioDeck.exe with its profiles and licences, in $1
  # crt-static: the program must not need libunwind.dll, which Windows doesn't have
  RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static" ./build.sh build --release --target x86_64-pc-windows-gnullvm
  local x="$T/x86_64-pc-windows-gnullvm/release/audiodeck.exe"
  ! grep -qa 'libunwind\.dll' "$x" || { echo "error: AudioDeck.exe needs libunwind.dll" >&2; exit 1; }
  ! grep -qa "$HOME/" "$x" || { echo "error: AudioDeck.exe contains this PC's folder names" >&2; exit 1; }
  mkdir -p "$1"; cp "$x" "$1/AudioDeck.exe"; cp -r profiles "$1/"; extras "$1"
}

store() { # the package for the Microsoft Store
  exe "$W/store"; rm "$W/store/README.md"
  python3 packaging/windows/msix.py pack "$W/store" "$V" "dist/AudioDeck-$V-store.msix"
}

zip() { # the plain program, to try without the Store
  exe "$W/zip/AudioDeck"
  rm -f "dist/AudioDeck-$V-windows-x64.zip"
  (cd "$W/zip" && python3 -m zipfile -c out.zip AudioDeck) && mv "$W/zip/out.zip" "dist/AudioDeck-$V-windows-x64.zip"
}

for x in "$@"; do "$x"; done
(cd dist && sha256sum -- *"$V"* > SHA256SUMS && ls -lh)
