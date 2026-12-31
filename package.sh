#!/bin/bash
# Builds everything people download, into dist/:  ./package.sh [flatpak] [appimage] [store] [portable] [setup]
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
  mkdir -p "$1"; sed '/^| !\[/d; /^| | |$/d; /^|---|---|$/d' README.md > "$1/README.md"; cp LICENSE "$1/LICENSE.txt"; cp NOTICE "$1/NOTICE.txt"; cp assets/fonts/Inter-LICENSE.txt assets/fonts/MDI-LICENSE.txt "$1/"
}

flatpak() {
  local id=org.audiodeck.AudioDeck c="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build" b
  if command -v flatpak-builder >/dev/null; then b=(flatpak-builder); else b=(command flatpak run --no-documents-portal org.flatpak.Builder); fi
  "${b[@]}" --user --force-clean --ccache --disable-rofiles-fuse --state-dir="$c/flatpak-state" --repo="$c/flatpak-repo" "$c/flatpak-app" "packaging/flatpak/$id.yml"
  # the runtime is fetched from Flathub when the file is installed
  command flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$c/flatpak-repo" "dist/AudioDeck-$V.flatpak" "$id"
  cp -r "$c/flatpak-app/files" "$W/files"; rm -rf "$c/flatpak-app"
}

appimage() { # the program from the Flatpak as one file that runs without installing; it uses the computer's own PipeWire
  [ -d "$W/files" ] || flatpak
  local id=org.audiodeck.AudioDeck d="$W/AppDir" f="$W/files" out="dist/AudioDeck-$V-x86_64.AppImage"
  # the official start program, MIT licence
  local r="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build/appimage-runtime-20251108" sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
  [ -f "$r" ] || curl -fsSL -o "$r" https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
  echo "$sum  $r" | sha256sum -c --quiet || { rm -f "$r"; exit 1; }
  install -Dm755 "$f/bin/audiodeck" "$d/usr/bin/audiodeck"
  install -Dm644 "$f/lib/audiodeck/noise.so" "$d/usr/lib/audiodeck/noise.so"
  install -Dm644 "$f/share/licenses/rnnoise/COPYING" "$d/usr/share/licenses/rnnoise/COPYING"
  mkdir -p "$d/usr/share/audiodeck"; cp -r "$f/share/audiodeck/profiles" "$d/usr/share/audiodeck/"
  install -Dm644 "packaging/flatpak/$id.metainfo.xml" "$d/usr/share/metainfo/$id.appdata.xml"
  install -Dm644 packaging/flatpak/icon.svg "$d/usr/share/icons/hicolor/scalable/apps/$id.svg"
  install -Dm644 -t "$d/usr/share/licenses/audiodeck" LICENSE NOTICE assets/fonts/Inter-LICENSE.txt assets/fonts/MDI-LICENSE.txt
  install -Dm644 "packaging/flatpak/$id.desktop" "$d/$id.desktop"
  cp packaging/flatpak/icon.svg "$d/$id.svg"; ln -s "$id.svg" "$d/.DirIcon"; ln -s usr/bin/audiodeck "$d/AppRun"
  chmod -R u+rwX,go+rX "$d"
  mksquashfs "$d" "$W/image" -comp zstd -Xcompression-level 22 -b 1M -root-owned -noappend -no-xattrs -quiet -no-progress
  cat "$r" "$W/image" > "$out"; chmod 755 "$out"
}

windows_std() { # the Windows library of exactly this Rust version, from Rust's official server; only for the toolchain in ~/.cache/audiodeck-build
  local r="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build/rust" t=x86_64-pc-windows-gnullvm v n u
  [ -d "$r/lib/rustlib" ] || return 0
  v=$("$r/bin/rustc" --version | cut -d' ' -f2); n="rust-std-$v-$t"; u=https://static.rust-lang.org/dist
  [ "$(cat "$r/$t.version" 2>/dev/null)" = "$v" ] && return 0
  echo "Rust is now $v: fetching $n"
  mkdir -p "$W/std"
  curl -fsSL -o "$W/std/$n.tar.xz" "$u/$n.tar.xz"
  curl -fsSL -o "$W/std/sum" "$u/$n.tar.xz.sha256"
  (cd "$W/std" && sha256sum -c --quiet sum && tar xf "$n.tar.xz")
  rm -rf "${r:?}/lib/rustlib/$t"
  mv "$W/std/$n/rust-std-$t/lib/rustlib/$t" "$r/lib/rustlib/$t"
  echo "$v" > "$r/$t.version"
}

exe() { # AudioDeck.exe with its profiles and licences, in $1
  [ -d "$W/exe" ] && { mkdir -p "$1"; cp -r "$W/exe/." "$1/"; return; }
  windows_std
  # crt-static: the program must not need libunwind.dll, which Windows doesn't have
  RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static" ./build.sh build --release --target x86_64-pc-windows-gnullvm
  local x="$T/x86_64-pc-windows-gnullvm/release/audiodeck.exe"
  ! grep -qa 'libunwind\.dll' "$x" || { echo "error: AudioDeck.exe needs libunwind.dll" >&2; exit 1; }
  ! grep -qa "$HOME/" "$x" || { echo "error: AudioDeck.exe contains this PC's folder names" >&2; exit 1; }
  mkdir -p "$1"; cp "$x" "$1/AudioDeck.exe"; cp -r profiles "$1/"; extras "$1"
  cp -r "$1" "$W/exe"
}

store() { # the package for the Microsoft Store
  exe "$W/store"; rm "$W/store/README.md"
  python3 packaging/windows/msix.py pack "$W/store" "$V" "dist/AudioDeck-$V-store.msix"
}

portable() { # the portable app in PortableApps.com Format; needs NSIS and their Installer unpacked in ~/.cache/audiodeck-build/paf/installer
  local c="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build"
  exe "$W/portable"
  python3 packaging/windows/portable.py "$W/portable" "$V" "$c/paf/installer" "$c/nsis/usr" dist
}

setup() { # the normal installer; needs NSIS (package nsis, or unpacked in ~/.cache/audiodeck-build/nsis)
  local n="${XDG_CACHE_HOME:-$HOME/.cache}/audiodeck-build/nsis/usr" y m d h i
  if [ -x "$n/bin/makensis" ]; then export NSISDIR="$n/share/nsis" PATH="$n/bin:$PATH"; fi
  exe "$W/setup"; IFS=. read -r y m d h i <<< "$V"
  makensis -V2 -WX "-DVERSION=$V" "-DNUMBERS=$y.$((10#$m$d)).$((10#$h$i)).0" "-DFILES=$W/setup" "-DICON=$PWD/assets/icon.ico" "-DOUT=$PWD/dist/AudioDeck-$V-setup.exe" packaging/windows/setup.nsi
}

for x in "$@"; do "$x"; done
(cd dist && sha256sum -- *"$V"* > SHA256SUMS && ls -lh)
