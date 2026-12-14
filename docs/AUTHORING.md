# Writing an AudioDeck profile

A profile is a folder of JSON files. You don't need to write any code, and you don't need to rebuild AudioDeck.

```
devices/<Vendor>/<Model>/
  device.json        what the hardware is, how to talk to it, which values it has   (required)
  app.json           sidebar: page order, headers, output switch                     (optional)
  panels/*.json      one file per page                                               (optional)
  presets/eq.json    equalizer presets                                               (optional)
  images/            device.png and any pictures the pages use                       (optional)
```

If a profile has no panels, AudioDeck generates an "All values" page from `device.json`. So you can start with a single file.

Every file can name its schema with `"$schema"`. Editors such as VS Code then autocomplete and check what you type. Comments (`//`) and trailing commas are allowed.

Before you start: volume, speaker setup, sockets, the equalizer and the driver's own controls work for every card without a profile. You only need one for features inside the device.

## Fastest start: Teach a device

1. Open **Teach a device** and pick your device.
2. Follow the steps: name it, record what the maker's app sends while you change one setting (USBPcap on Windows), and AudioDeck works out the packet.
3. Try the setting, then share the profile or keep editing its files:
   - Linux: `~/.local/share/AudioDeck/profiles`, or `~/.var/app/<app-id>/data/AudioDeck/profiles` in the Flatpak.
   - Windows: `%LOCALAPPDATA%\AudioDeck\profiles`.
4. AudioDeck reloads the moment you save a file.

To work from a git checkout instead, point AudioDeck at it:

```sh
AUDIODECK_PROFILES=~/src/audiodeck-profiles audiodeck
```

## device.json

```jsonc
{
  "$schema": "../../../schema/device.schema.json",
  "vendor": "Creative Labs",
  "model": "Sound Blaster X7",
  "version": "1.0.0",
  "authors": ["your name"],
  "image": "images/device.png",

  // Which hardware this profile is for. The best-scoring profile wins.
  "match": [ { "bus": "usb-hid", "vid": "041E", "pid": "323A", "interface": 4 } ],

  // How to reach the device: per OS ("windows", "linux"), or "any".
  "transports": { "any": { "type": "hid", "reportSize": 64 } },

  // Packets, as byte templates (see below).
  "commands": {
    "set": { "send": ["20 00 16 0A D5 02 08 {id*2:u8} 20 {family:u8} {value:f32be}"] },
    "get": { "send": ["26 01 {family:u8} {id:u8}"], "reply": "26 01 00 {family:u8} {id:u8} {value:f32be}" }
  },

  // Named values. The pages bind to these names.
  "values": {
    "Surround":      { "type": "bool",   "set": "set", "get": "get", "args": { "family": 150, "id": 0 } },
    "SurroundLevel": { "type": "number", "set": "set", "get": "get", "args": { "family": 150, "id": 1 } },
    "Output":        { "type": "enum",   "set": "output", "options": { "Headphones": 1, "Speakers": 2147483648 }, "remember": true }
  },

  // Shown on the "Device access" page. The permission rule is made from the match ids;
  // "udevRule" is ignored, so a downloaded profile can't run anything as administrator.
  "setup": { "linux": "AudioDeck needs your permission to change this device's settings." }
}
```

### Match rules

| bus | fields | example |
|---|---|---|
| `usb-hid` | `vid`, `pid` (hex), `interface` (optional) | `{ "bus": "usb-hid", "vid": "041E", "pid": "323A", "interface": 4 }` |
| `hda` | `vendor`, `codec` (`*` wildcards allowed) | `{ "bus": "hda", "vendor": "Realtek", "codec": "ALC1220" }` |

An exact field match scores 4, a wildcard match scores 1, and a matching interface scores 4. A specific chip folder therefore beats a template.

Run `audiodeck --scan` to see what AudioDeck detects and which profile each device uses.

### Transports

| type | where | values use |
|---|---|---|
| `hid` | Windows + Linux (hidraw) | `set`/`get` command names and `args` |
| `alsa` | Linux | `control` (mixer control name) and optional `index` |
| `none` | anywhere | nothing; `note` explains why the controls are disabled |

For ALSA:
- Integer controls appear as 0–100 %. Boolean controls are on/off. Enumerated controls use the item names.
- Controls the codec doesn't have are greyed out automatically.
- `audiodeck --list --device <key>` prints the exact names.

### Byte templates

Write hex bytes separated by spaces. Fields go in `{name:format}`.

| format | bytes |
|---|---|
| `u8` `i8` | 1 |
| `u16le` `u16be` `i16le` `i16be` | 2 |
| `u32le` `u32be` `i32le` `i32be` `f32le` `f32be` | 4 |

- A field may do simple arithmetic: `{id*2:u8}`, `{id+1:u8}`, `{cmd-1:u8}`.
- `bit0` … `bit7` read or write one bit of a byte, for status bitmasks. Example: `"reply": "23 24 00 {value:bit1}"`.
- `??` is a wildcard byte. It is sent as `00` and matches anything in a reply, so you can skip bytes you don't care about.
- `value` is the value being written. Every other name comes from the value's `args`.
- In a `reply`, AudioDeck searches the incoming report for the template and reads `value` from it.
- `send` is a list. Each packet is sent in order, which suits devices that need a "commit" packet afterwards.
- Test a template in **Developer tools** (switch them on in Settings) before using it.

### Value types

| type | UI | notes |
|---|---|---|
| `bool` | switch | written as 1 / 0 |
| `number` | slider, dial | panels choose the range, and `scale` converts it (effects default to 0.01: UI 0–100 % → device 0–1) |
| `enum` | segmented buttons, choice cards | `options` maps labels to raw numbers (HID) or item names (ALSA) |

- `"readOptions"` (enum) maps numbers read back to labels, for devices that report other numbers than they're sent.
  Example for the X7 output: `"options": { "Speakers": 2147483648 }`, `"readOptions": { "2": "Speakers", "4": "Speakers" }`.
- `"remember": true` makes AudioDeck store the last written value and reapply it. Use it for things the device can't report.
- `"default"` sets the starting value.

### Colour editions

When one device was sold in several colours with the same USB IDs, list them as `variants`. The user picks theirs from the swatches on the device card; the first one is the default.

```jsonc
"variants": [
  { "id": "black-gold", "label": "Black & Gold", "image": "images/device.png",           "colors": ["#1B1C20", "#C9A24A"] },
  { "id": "white-gold", "label": "White & Gold", "image": "images/device-white-gold.png", "colors": ["#ECE9E2", "#C9A24A"], "note": "Limited Edition" }
]
```

`colors` is the swatch: body colour first, accent second.

### Inheritance

`"base": "Realtek/_template"` takes everything from the base profile that the child doesn't define. That covers values, commands, transports, panels, presets and images. Folders starting with `_` are templates.

A whole chip profile can be this small:

```jsonc
{ "base": "Realtek/_template", "vendor": "Realtek", "model": "ALC1220",
  "match": [ { "bus": "hda", "vendor": "Realtek", "codec": "ALC1220" } ] }
```

## app.json

```jsonc
{
  "outputSwitch": "Output",          // enum value shown as a switch under the device picture
  "navigation": [
    { "panel": "home" },
    { "header": "Sound" },
    { "panel": "equalizer" }
  ]
}
```

## panels/*.json

A page is a title, a subtitle and sections. A section has a `style` (`card`, `hero`, `board` for vertical faders like a mixing desk, or plain) and a list of controls.

| control | binds | |
|---|---|---|
| `toggle` | `bind` | switch row |
| `effect` | `toggle` + `level` | switch plus level, as a `slider` or a `knob` (`display`); sub-controls go in `items` |
| `slider` | `bind` | `min`, `max`, `step`, `unit`, `scale` |
| `segmented` | `bind` | `options` with `label` and an optional `value` / `icon` |
| `choice` | `bind` | big picture cards, `options` with `image` or `icon` |
| `eq` | `bands`, `enable`, `preamp` | graphic EQ, any number of bands, presets from `presets/eq.json` |
| `tiles` | `items` | shortcuts to other pages (`panel`), with an optional `toggle` |
| `speakers` | `bind` (layout), `mode`, `output`, `levels`, `polarity` | top-down room view: click speakers to add or remove them, and click a speaker to calibrate it. The layout number is 1 + sub + 2×centre + 4×rear |
| `device` | none | device picture, name and connection status |
| `text` `image` `button` | none | `button` runs `panel` or `action` (`refresh`, `reload-ui`, `open-profiles`) |

A `toggle` with `"confirm": "message"` asks before switching on. Use it for anything that can harm hearing or hardware, such as high-gain headphone modes.

Icons are [Material Design Icons](https://pictogrammers.com/library/mdi/) names, for example `Headphones`, `SineWave` or `Microphone`.

## Check your work

```sh
audiodeck --validate devices/Creative\ Labs/X7
```

The validator reports:
- missing match rules;
- unknown transports;
- broken byte templates;
- values whose command or args are missing;
- panel bindings to values that don't exist.

Unknown icon names are reported too.

With the hardware connected:

```sh
audiodeck --get SurroundLevel EqOn                 # read values by name
audiodeck --set EqPreamp=-2 EqOn=false             # write, then read back
audiodeck --verify                                 # read every value, write the same value back, read again
audiodeck --check-capture capture.decoded.txt      # decode a USB capture with your profile: what maps, what doesn't
```

`--verify` doesn't change anything you can hear, so it's safe to run on your own setup.
`--check-capture` turns a USBPcap/usbmon capture of the vendor's app into a list of "step → value = number" lines, plus every packet your profile doesn't explain yet.

## Sharing

The community repository holds `devices/<Vendor>/<Model>/` folders. Its CI runs `audiodeck --make-index . dist`, which creates:
- one zip per device;
- an `index.json` with SHA-256 checksums.

In AudioDeck, **My devices** reads that index. Packs may contain only data (`.json .png .jpg .svg .webp .md .txt`), never code.

You can also give someone a zip of your folder. They import it on the **My devices** page.

Only include pictures you are allowed to share. Manufacturer product photos are usually copyrighted, so draw your own or use a photo you took.

## What a profile can't do

- Choose the theme. Skins belong to the app (`profiles/skins/<id>/skin.json`), and the user picks one in Settings for all devices.
- Run programs or commands.
