# AudioDeck for the Microsoft Store

```sh
./package.sh store         # dist/AudioDeck-…-store.msix
```

This needs no Windows PC. The package isn't signed, because the Store signs it; Windows won't install it directly.

`identity.json` holds the three values from Partner Center (**Product identity** page of the reserved app name). While they are empty the package is only a draft. The Store allows four numbers and the last must be 0, so AudioDeck 2026.12.14.22.17 is 2026.1214.2217.0 there.

| file | |
|---|---|
| `AppxManifest.xml` | what Windows needs to know about the app |
| `assets/` | its icons |
| `msix.py` | makes and checks the package |

## Text for the Store

**Description** (the Store wants other programs the app needs named first)

> The equalizer needs Equalizer APO, and teaching AudioDeck a new device needs USBPcap. Both are free, made by others and not included. Everything else works without them.
>
> AudioDeck is one control panel for every sound card. Set the volume of each device, speaker and app, choose your speaker setup from stereo to 7.1, play a test sound on each speaker, and see which sockets your card has.
>
> Some USB devices have features that only their maker's app could change. AudioDeck reads those from profiles that people share in a free library. The first one is for the Sound Blaster X7.
>
> AudioDeck is free and open source. It isn't made or endorsed by the makers of your sound devices.

**Why runFullTrust:** AudioDeck is a desktop program. It uses Core Audio to set devices' volume, format and default device, and talks to USB sound devices through the Windows HID interface. Apps without full trust can't do either.

**Notes for certification:** Device profiles are downloaded data (JSON, pictures, text), never code; AudioDeck rejects any other file. Each is checked before it is listed, and its SHA-256 sum is verified. The main features need no other software. Two optional features do: "Equalizer & effects" writes settings for Equalizer APO if the user has installed it, and "Teach a device" records with USBPcap (a USB capture driver) if the user has installed it and agrees to the administrator prompt. AudioDeck neither contains nor installs them.

**Privacy policy:** <https://github.com/Hojokaiser/AudioDeck/blob/main/PRIVACY.md>

**Screenshots:** PNG, at least 1366 × 768. Take them on Windows.

# AudioDeck for PortableApps.com

```sh
./package.sh portable      # dist/AudioDeckPortable_…_English.paf.exe
```

This follows [PortableApps.com Format 3.9](https://portableapps.com/development/portableapps.com_format). `portable.py` does on Linux what their Installer wizard does, with their installer script unchanged. It needs NSIS, and the [PortableApps.com Installer](https://portableapps.com/apps/development/portableapps.com_installer) unpacked (with 7-Zip) in `~/.cache/audiodeck-build/paf/installer`. When they release a new one, unpack that instead: the format asks for the newest.

`portable/` holds the app's details, icons, help page and the small launcher. AudioDeck sees `App/AppInfo/appinfo.ini` beside its folder and then keeps everything in `Data`.
