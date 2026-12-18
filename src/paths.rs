//! Locations of savemanager's own files.

use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::ProjectDirs;

/// Where savemanager keeps its configuration and data.
#[derive(Debug, Clone)]
pub struct Paths {
    /// Downloaded copy of the Ludusavi manifest.
    pub manifest: PathBuf,
    /// User-maintained games file (additions and overrides).
    pub overrides: PathBuf,
    /// Root of all saved snapshots.
    pub snapshots: PathBuf,
    /// Remembers the game last saved or loaded.
    pub last_game: PathBuf,
}

impl Paths {
    pub fn discover() -> Result<Self> {
        let dirs = ProjectDirs::from("", "", "savemanager")
            .context("could not determine the home directory")?;
        Ok(Self {
            manifest: dirs.data_dir().join("manifest.yaml"),
            overrides: dirs.config_dir().join("games.yaml"),
            snapshots: dirs.data_dir().join("snapshots"),
            last_game: dirs.data_dir().join("last_game"),
        })
    }
}
