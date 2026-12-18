mod manifest;
mod paths;
mod resolve;
mod snapshot;
mod update;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use crate::paths::Paths;

#[derive(Parser)]
#[command(version, about = "External save manager for games that only autosave")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Download the latest Ludusavi manifest
    UpdateManifest,
    /// List known games, optionally filtered by a title substring
    Games {
        /// Case-insensitive title filter
        query: Option<String>,
    },
    /// Show the save paths found on this machine for a game
    Where {
        /// Game title (exact, or a unique part of it)
        game: String,
    },
    /// Take a snapshot of a game's current save files
    Save {
        /// Game title (exact, or a unique part of it)
        game: String,
        /// Optional note, e.g. "before Vicar Amelia"
        #[arg(short, long)]
        label: Option<String>,
    },
    /// Restore a snapshot (the newest one unless --snapshot is given)
    Load {
        /// Game title (exact, or a unique part of it)
        game: String,
        /// Snapshot id (or unique prefix) from `snapshots`
        #[arg(short, long)]
        snapshot: Option<String>,
    },
    /// List a game's snapshots
    Snapshots {
        /// Game title (exact, or a unique part of it)
        game: String,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = Paths::discover()?;

    match cli.command {
        Command::UpdateManifest => {
            println!("Downloading manifest to {} ...", paths.manifest.display());
            let count = update::download(update::MANIFEST_URL, &paths.manifest)?;
            println!("Done: {count} games.");
        }
        Command::Games { query } => {
            let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
            if games.is_empty() {
                println!("No games known. Run `savemanager update-manifest` first.");
                return Ok(());
            }
            for (name, _) in manifest::search(&games, query.as_deref().unwrap_or("")) {
                println!("{name}");
            }
        }
        Command::Where { game } => {
            let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
            let (title, entry) = manifest::find(&games, &game)?;
            let found = resolve::save_paths(entry, &resolve::Env::detect());
            println!("{title}");
            if found.is_empty() {
                println!("  no save files found on this machine");
            }
            for p in found {
                println!("  {}", p.display());
            }
        }
        Command::Save { game, label } => {
            let (title, targets) = locate(&paths, &game)?;
            let snap = snapshot::save(&paths.snapshots, &title, &targets, label.as_deref())?;
            println!("Saved {title}: {} ({} paths)", snap.id, targets.len());
        }
        Command::Load { game, snapshot: id } => {
            let (title, targets) = locate_allow_empty(&paths, &game)?;
            let snap = match id {
                Some(id) => snapshot::find(&paths.snapshots, &title, &id)?,
                None => snapshot::latest(&paths.snapshots, &title)
                    .with_context(|| format!("no snapshots for {title}"))?,
            };
            let safety = snapshot::load(&paths.snapshots, &snap, &targets)?;
            println!("Loaded {title}: {}", snap.id);
            if let Some(s) = safety {
                println!("Previous state kept as {}", s.id);
            }
        }
        Command::Snapshots { game } => {
            let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
            let (title, _) = manifest::find(&games, &game)?;
            println!("{title}");
            for s in snapshot::list(&paths.snapshots, title) {
                let note = s.meta.label.as_deref().unwrap_or("");
                let tag = if s.meta.safety { " (automatic)" } else { "" };
                println!("  {}  {note}{tag}", s.id);
            }
        }
    }
    Ok(())
}

/// Resolve a game name to its title and the save paths that exist now.
fn locate_allow_empty(paths: &Paths, name: &str) -> Result<(String, Vec<std::path::PathBuf>)> {
    let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
    let (title, entry) = manifest::find(&games, name)?;
    Ok((title.clone(), resolve::save_paths(entry, &resolve::Env::detect())))
}

/// Like [`locate_allow_empty`], but fails when no save files exist.
fn locate(paths: &Paths, name: &str) -> Result<(String, Vec<std::path::PathBuf>)> {
    let (title, targets) = locate_allow_empty(paths, name)?;
    if targets.is_empty() {
        anyhow::bail!("no save files found for {title}; check `savemanager where`");
    }
    Ok((title, targets))
}
