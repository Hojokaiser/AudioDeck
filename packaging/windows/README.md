# AudioDeck for the Microsoft Store

```sh
./package.sh store         # dist/AudioDeck-…-store.msix
```

This needs no Windows PC. The package isn't signed, because the Store signs it; Windows won't install it directly.

`identity.json` holds the three values from Partner Center (**Product identity** page of the reserved app name). While they are empty the package is only a draft. The Store needs a first number above 0, so AudioDeck 0.2.1 is 1.2.1.0 there.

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
> Some USB devices have features that only their maker's app could change. AudioDeck reads those from profiles. The Sound Blaster X7 is included.
>
> AudioDeck is free and open source. It isn't made or endorsed by the makers of your sound devices.

**Why runFullTrust:** AudioDeck is a desktop program. It uses Core Audio to set devices' volume, format and default device, and talks to USB sound devices through the Windows HID interface. Apps without full trust can't do either.

**Notes for certification:** The main features need no other software. Two optional features do: "Equalizer & effects" writes settings for Equalizer APO if the user has installed it, and "Teach a device" records with USBPcap (a USB capture driver) if the user has installed it and agrees to the administrator prompt. AudioDeck neither contains nor installs them.

**Privacy policy:** <https://github.com/Hojokaiser/AudioDeck/blob/main/PRIVACY.md>

**Screenshots:** PNG, at least 1366 × 768. Take them on Windows.
