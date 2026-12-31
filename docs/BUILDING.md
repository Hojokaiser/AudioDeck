# Building AudioDeck

AudioDeck is one Rust program (edition 2024, so Rust 1.85 or newer). It links no sound libraries: on Linux it loads `libasound` when it starts and talks to the sound server with `pactl`.

```sh
cargo run                  # start it
cargo test
cargo run -- --help        # command-line tools
```

`./build.sh …` is the same as `cargo …`, and with package names or nothing it is `./package.sh`, for all five packages. If `~/.cache/audiodeck-build/env.sh` exists, it uses the private toolchain in that folder, so nothing has to be installed system-wide. Delete the folder to get the space back.

## Packages

```sh
./package.sh               # everything, into dist/
./package.sh flatpak       # AudioDeck-….flatpak
./package.sh appimage      # AudioDeck-….AppImage, from the same build as the Flatpak
./package.sh setup         # the Windows installer; needs NSIS
./package.sh store         # the package for the Microsoft Store
./package.sh portable      # .paf.exe for PortableApps.com (see packaging/windows/README.md)
```

The Windows program is built on Linux with the `x86_64-pc-windows-gnullvm` target and [llvm-mingw](https://github.com/mstorsjo/llvm-mingw). On a Windows PC, `cargo build --release` with Visual Studio's build tools should work too; keep the `profiles` folder next to the program.

Linux is delivered as a Flatpak: see [packaging/flatpak](../packaging/flatpak/README.md). Windows is delivered through the Microsoft Store: see [packaging/windows](../packaging/windows/README.md).

No key is needed: `credit/credit.txt` comes sealed, leave it as it is. (The maker builds with `app-keys build`, which checks the seal first.)

## Where things are

| file | |
|---|---|
| `src/system/` | volumes, default device, modes and apps: `linux.rs` (PipeWire/PulseAudio), `windows.rs` (Core Audio) |
| `src/speakers.rs` | speaker layouts of any card, read from its modes |
| `src/jacks.rs` | sockets: names, places, colours, plugged in or not |
| `src/effects.rs` | equalizer and microphone effects: a PipeWire filter chain, or Equalizer APO on Windows |
| `src/mixer.rs` `src/alsa.rs` | the Hardware mixer page, made from the controls of the card's driver (Linux) |
| `src/credit.rs` `credit/` | who made it, sealed, and the check at the start |
| `src/hid.rs` `src/session.rs` `src/template.rs` | USB devices with their own protocol |
| `src/profile.rs` `src/packs.rs` | device profiles and downloads |
| `src/learn.rs` `src/ui/teach.rs` | teaching a new device |
| `src/layout.rs` `src/ui/edit.rs` | Edit: the user's order, names and sizes for each device |
| `src/ui/` | pages, controls and skins |

Two rules keep the app universal:

- A feature made for one card goes on the general pages, so every card that can do it gets it.
- The theme belongs to the app. A device or profile can't change it.

Useful while working on the window: `--device <key>`, `--page @speakers`, `--skin midnight`, `--size 1280x1100`, `--screenshot file.png`. `audiodeck --list` and `--scan` print the keys.
