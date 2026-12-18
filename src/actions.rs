//! The user-facing operations, shared by the CLI and the hotkey command.

use anyhow::{Context, Result, bail};

use crate::manifest::Games;
use crate::paths::Paths;
use crate::resolve::{self, Env};
use crate::snapshot::{self, Snapshot};

pub struct Loaded {
    pub snapshot: Snapshot,
    /// The automatic snapshot of what was there before the load, if any.
    pub safety: Option<Snapshot>,
}

/// Remember `title` as the last game worked on.
fn remember(paths: &Paths, title: &str) {
    if let Some(dir) = paths.last_game.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&paths.last_game, title);
}

/// The game last saved or loaded, if any.
pub fn last_game(paths: &Paths) -> Option<String> {
    let text = std::fs::read_to_string(&paths.last_game).ok()?;
    let title = text.trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn current_paths(games: &Games, title: &str) -> Result<Vec<std::path::PathBuf>> {
    let game = games.get(title).with_context(|| format!("unknown game {title:?}"))?;
    Ok(resolve::save_paths(game, &Env::detect()))
}

/// Snapshot the game's current save files.
pub fn save(paths: &Paths, games: &Games, title: &str, label: Option<&str>) -> Result<Snapshot> {
    let targets = current_paths(games, title)?;
    if targets.is_empty() {
        bail!("no save files found for {title}; check `savemanager where`");
    }
    let snap = snapshot::save(&paths.snapshots, title, &targets, label)?;
    remember(paths, title);
    Ok(snap)
}

/// Restore a snapshot: the one with id `id` (or unique prefix), else the newest.
pub fn load(paths: &Paths, games: &Games, title: &str, id: Option<&str>) -> Result<Loaded> {
    let targets = current_paths(games, title)?;
    let snap = match id {
        Some(id) => snapshot::find(&paths.snapshots, title, id)?,
        None => snapshot::latest(&paths.snapshots, title)
            .with_context(|| format!("no snapshots for {title}"))?,
    };
    let safety = snapshot::load(&paths.snapshots, &snap, &targets)?;
    remember(paths, title);
    Ok(Loaded { snapshot: snap, safety })
}
