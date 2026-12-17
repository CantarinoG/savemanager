# savemanager

An external save manager for games that only autosave (Bloodborne, Sifu, ...).
Snapshot your save with one hotkey, roll back with another.

## Design

- **Save locations** come from the [Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest) (MIT).
- **Local overrides**: a user YAML file in the same format adds games or overrides manifest entries.
- **Hotkeys** (Linux first, via evdev): one saves a snapshot, one loads it.
- **CLI**: a command pulls the latest manifest.

## Status

Early planning. Nothing works yet.
