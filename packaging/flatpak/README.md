# Flatpak

```sh
flatpak install flathub org.freedesktop.Sdk//25.08 org.freedesktop.Sdk.Extension.rust-stable//25.08
flatpak-builder --user --install --force-clean ~/.cache/audiodeck-flatpak org.audiodeck.AudioDeck.yml
flatpak run org.audiodeck.AudioDeck
```

With the Flatpak version of the builder, use `flatpak run org.flatpak.Builder --disable-rofiles-fuse …` instead of `flatpak-builder …`.

`./package.sh flatpak` makes one file that others can install.

Good to know:

- The equalizer is part of the app: the Flatpak brings PipeWire's filter chain, AirPlay and VBAN parts in `/app/pipewire`, and the runtime's PipeWire runs them. A helper (`audiodeck --effects`) keeps it running when the window is closed, and the desktop's background portal starts it at login.
- USB devices such as the X7 need a permission rule on the host. **Device access** adds it: systemd shows the normal password window. That is what the `org.freedesktop.systemd1` permission is for; without your password it can't change anything.
- Your own and downloaded profiles are in `~/.var/app/org.audiodeck.AudioDeck/data/AudioDeck/profiles`.
- The app ID is a placeholder. Pick your own before submitting to Flathub, and list the crates as sources there (the build may not use the network).
