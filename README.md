# AudioDeck

One control panel for every sound card, on Linux and Windows. No more separate app for each card.

| | |
|---|---|
| ![Volume & setup as a mixing desk](docs/screenshots/volume.png) | ![Headphones of a Sound Blaster X7](docs/screenshots/headphones.png) |
| ![Speaker setup and sockets of a built-in Realtek card](docs/screenshots/speakers-realtek.png) | ![Home page of a Sound Blaster X7](docs/screenshots/x7-home.png) |

## What works with every card

- **Volume & setup:** a mixing desk with a fader for the volume and for each speaker, mute, speaker test, default device, which socket to use, quality and delay.
- **Speakers & sockets:** a picture of your room. Click speakers to go from stereo to 7.1, play a test sound on each one and set its level. Below it, every socket in its real colour, showing what is plugged in if the card has sensors. Headsets and headphones get their own picture (over-ear, headset or in-ear, or a photo of yours); click a side to test it.
- **Equalizer & effects:** 10 bands, bass and clarity for outputs; noise gate and rumble filter for microphones.
- **Hardware mixer:** every control the card's driver offers, as a mixing desk with vertical faders and readable names (Linux).
- **Apps:** volume for each program and, on Linux, which device it plays on.
- **One theme for the whole app**, whichever card you open.

## What needs a profile

Some USB devices have features that only their maker's app could change. Profiles describe those: JSON files, no code. The Sound Blaster X7 is included (SBX, equalizer, Scout Mode, CrystalVoice, speakers and more). For another device, open **Teach a device** and follow the steps, or read [docs/AUTHORING.md](docs/AUTHORING.md).

## Install

**Linux:** `flatpak install --user ./AudioDeck-0.2.1.flatpak`, then start AudioDeck from your apps. The equalizer is included; it needs PipeWire, which current distributions have.

**Windows 10 and 11:** unpack the `.zip` and start `AudioDeck.exe`. Windows may warn that it doesn't know the program, because it isn't signed. The equalizer needs the free [Equalizer APO](https://sourceforge.net/projects/equalizerapo/); AudioDeck tells you when it is missing.

The Windows version compiles but hasn't been tried on a Windows PC yet. Please report what doesn't work.

### What depends on the card

| | Linux | Windows |
|---|---|---|
| Speaker layouts | those the driver lists | those the driver accepts |
| What is plugged in | built-in cards and HDMI; most USB devices don't report it | cards whose driver reports it |
| Equalizer | built in | with Equalizer APO |
| Noise gate | yes | no |
| Features of the Sound Blaster X7 | after a one-time permission | yes |

The X7 itself has no plug sensor that a computer can read: its USB description says so for each of its connectors. AudioDeck lists its sockets without a state.

## Build

`cargo run`. Packages and the code's layout: [docs/BUILDING.md](docs/BUILDING.md).

## Licences

AudioDeck: MIT. Fonts included: [Inter](assets/fonts/Inter-LICENSE.txt) (OFL) and [Material Design Icons](assets/fonts/MDI-LICENSE.txt).
