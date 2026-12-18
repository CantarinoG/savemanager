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

Manifest, overrides, path resolution (native Linux, Steam, Proton) and
snapshots work from the command line. Still to do: global hotkeys, desktop
notifications as feedback, and detecting the running game.
