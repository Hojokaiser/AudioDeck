# AudioDeck

One control panel for every sound card, on Linux and Windows. No more separate app for each card.

**[See AudioDeck and try the equalizer](https://hojokaiser.github.io/AudioDeck/)** · [Download](https://github.com/Hojokaiser/AudioDeck/releases/latest) · [Buy me a coffee](https://paypal.me/hojokaiser)

| | |
|---|---|
| ![Mixer of a Sound Blaster X7: playback and recording for each input and app](docs/screenshots/mixer.png) | ![Equalizer for listening and recording](docs/screenshots/equalizer.png) |
| ![Speakers of a built-in Realtek card](docs/screenshots/speakers.png) | ![My devices, with network speakers](docs/screenshots/devices.png) |
| ![Settings: look of every control](docs/screenshots/settings.png) | |

## What works with every card

- **Volume & setup:** a mixing desk with a fader for the volume and for each speaker, mute, speaker test, default device, which socket to use, quality and delay.
- **Speakers & sockets:** a picture of your room. Click speakers to go from stereo to 7.1, play a test sound on each one and set its level. Below it, every socket in its real colour, showing what is plugged in if the card has sensors. Headsets and headphones get their own picture (over-ear, headset or in-ear, or a photo of yours); click a side to test it.
- **Equalizer & effects:** 10 bands, bass and clarity for outputs; noise cancellation for microphones, for what you hear and for single apps; noise gate and rumble filter for microphones.
- **Virtual 7.1:** eight speakers around you through any headphones, placed on a floor plan (Linux).
- **Speakers on your network:** Chromecast, AirPlay, Sonos and DLNA speakers, VBAN programs and other computers with AudioDeck become sound outputs for any app. Sonos is new and hasn't been tried on a real speaker yet. Chromecasts play live, about 0.15 seconds behind the computer; AudioDeck finds the right delay by itself and shows it. Those that can't play live get a buffered stream instead (Linux).
- **Quality per device:** bit depth and sample rate of each output and input.
- **Hardware mixer:** every control the card's driver offers, as a mixing desk with vertical faders and readable names (Linux).
- **Apps:** volume for each program and, on Linux, which device it plays on.
- **One theme for the whole app**, whichever card you open.

## What needs a profile

Some USB devices have features that only their maker's app could change. Profiles describe those: JSON files, no code. The first one is for the Sound Blaster X7 (SBX, equalizer, Scout Mode, CrystalVoice, speakers and more). In **Settings** you pick the style, any colour you like, soundboard sliders, knobs or plain sliders, and the size, for the whole app. Every volume control lights up with the sound going through it, so you see at once whether your microphone hears you. Click **Edit** at the top of the side panel to arrange one device: drag pages, groups, blocks and controls where you want them, resize, rename or remove them, show a single control as a soundboard slider, arc or plain slider in its own size, use a picture of your own device, and set what it is and which sockets or screens it has. Your arrangement can be saved as a layout file; what the device can do is a separate hardware file. For its hidden features, open **Teach a device** and follow the steps, or read [docs/AUTHORING.md](docs/AUTHORING.md).

### The profile library

Profiles are small `.zip` files that people make and share, so the library grows over time. If there is one for your device, AudioDeck offers it on the device's page; **My devices** lists them all. You can also get the files from the [library page](https://github.com/Hojokaiser/AudioDeck/releases/tag/library) and install them with **Install a profile file…**.

To add yours, press **Share…** on **My devices**: AudioDeck saves the file and opens the page where you hand it in.

## Install

**Linux:** `flatpak install --user ./AudioDeck-….flatpak`, then start AudioDeck from your apps. The equalizer is included; it needs PipeWire, which current distributions have.

**Linux without Flatpak:** make the `.AppImage` executable (file properties, or `chmod +x`) and open it. It needs a distribution from about 2024 or newer (glibc 2.39), and uses its PipeWire.

**Windows 10 and 11:** run `AudioDeck-…-setup.exe`. It needs no administrator, and you remove AudioDeck again in Windows' list of installed apps. To carry it on a USB stick or add it to the [PortableApps.com](https://portableapps.com) menu, use `AudioDeckPortable_…paf.exe`: it keeps its settings in its own folder and doesn't touch the PC's. Windows may warn that it doesn't know the program, because it isn't signed. The equalizer needs the free [Equalizer APO](https://sourceforge.net/projects/equalizerapo/); AudioDeck tells you when it is missing.

The Windows version has had far less testing than the Linux one. Please report what doesn't work.

### What depends on the card

| | Linux | Windows |
|---|---|---|
| Speaker layouts | those the driver lists | those the driver accepts |
| What is plugged in | built-in cards and HDMI; most USB devices don't report it | cards whose driver reports it |
| Equalizer | built in | with Equalizer APO |
| Noise cancellation, noise gate | yes | no |
| Virtual 7.1 for headphones | yes | with Equalizer APO, on headphones Windows can set to 7.1; stereo ones get the two front speakers |
| Inputs played through the speakers | from the card's own mixer | from the card's own mixer |
| Chromecast, Sonos and DLNA | each an output of its own; Chromecast live | play what the computer plays; Chromecast live, the others about 10 seconds later |
| VBAN and other AudioDecks | send and receive | send what the computer plays |
| AirPlay | yes | speakers without Apple's own encryption or pairing |
| Speaker groups | yes | yes, from stereo sound |
| Features of the Sound Blaster X7 | after a one-time permission | yes |

The X7 tells what is plugged into its front sockets (headphones and microphone). Its back sockets have no sensor, so AudioDeck lists them without a state.

## Build

`cargo run`. Packages and the code's layout: [docs/BUILDING.md](docs/BUILDING.md).

## The sealed credit

`credit/credit.txt` says who made AudioDeck, and holds its web page and the coffee link. Its first line is a seal that only the maker's private key can make; `credit/credit.key` is the public half. AudioDeck checks it when it starts, and a copy whose file was changed or left out says so instead of starting. The file comes with the source, so compiling needs no key: leave it as it is. `credit/seal.py check` tells whether it is the maker's own.

## Licences

AudioDeck: [GPL-3](LICENSE). You may use, change, compile and share it; whoever passes it on must give the source code too and keep the small credit in Settings > About (see [NOTICE](NOTICE)). Fonts included: [Inter](assets/fonts/Inter-LICENSE.txt) (OFL) and [Material Design Icons](assets/fonts/MDI-LICENSE.txt). Noise cancellation on Linux: [RNNoise](https://github.com/xiph/rnnoise) (BSD). Live Chromecast sound follows the protocol described in Google's open source [openscreen](https://chromium.googlesource.com/openscreen/) library. Virtual 7.1: [KEMAR measurements](https://sound.media.mit.edu/resources/KEMAR.html) by Bill Gardner and Keith Martin, MIT Media Lab, free to use when they are named.
