# savemanager

An external save manager for games that only autosave (Bloodborne, Sifu, ...).
Snapshot your save with one hotkey, roll back with another.

## Design

- **Save locations** come from the [Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest) (MIT).
- **Local overrides**: a user YAML file in the same format adds games or overrides manifest entries.
- **Hotkeys** (Linux first, via evdev): one saves a snapshot, one loads it.
- **CLI**: a command pulls the latest manifest.

## Usage

```
savemanager update-manifest           # download the Ludusavi manifest
savemanager games [query]             # list known games
savemanager where <game>              # show save paths found on this machine
savemanager save <game> [-l note]     # take a snapshot
savemanager load <game> [-s id]       # restore the newest (or a given) snapshot
savemanager snapshots <game>          # list snapshots
```

`<game>` is a title or any unique part of one. Loading first stores the
current files as an automatic `before-load` snapshot (the last 10 are kept),
so a load can always be undone with `load -s <that id>`.

### Hotkeys (sway)

`savemanager hotkey save|load` acts on the game you are playing and shows a
desktop notification (`notify-send`, e.g. via mako), so you can see it worked.
Bind it in `~/.config/sway/config`:

```
bindsym $mod+F1 exec savemanager hotkey save
bindsym $mod+F3 exec savemanager hotkey load
```

Install the binary somewhere sway's `PATH` includes (`cargo install --path .`
puts it in `~/.cargo/bin`; use the absolute path in the binding if needed).

The game is detected, in order, from: the focused window (`steam_app_<id>`
for Proton games), the focused window's process (`SteamGameId`, or a
`steamapps/common/<dir>` path), and any single running Steam game. If none
match, the last game you saved or loaded is used, and the notification says so.
Games outside Steam (emulators) therefore rely on that fallback for now:
run `savemanager save <game>` once to select them.

Your own games go in `~/.config/savemanager/games.yaml`, using the manifest
format. An entry with the same title as a manifest game replaces it:

```yaml
Bloodborne (ShadPS4):
  files:
    <xdgData>/shadPS4/savedata:
      tags: [save]
```

Snapshots live in `~/.local/share/savemanager/snapshots/`.

## Status

Manifest, overrides, path resolution (native Linux, Steam, Proton),
snapshots, running-game detection and notifying sway hotkeys work. Still to
do: an evdev daemon for non-sway setups, and detecting non-Steam games
(emulators).
