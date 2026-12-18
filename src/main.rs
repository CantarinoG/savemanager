mod actions;
mod detect;
mod hotkey;
mod manifest;
mod notify;
mod paths;
mod resolve;
mod snapshot;
mod update;

use anyhow::Result;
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
    /// Save or load the running game and show a notification (bind this to a key)
    Hotkey {
        action: hotkey::Action,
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
            let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
            let (title, _) = manifest::find(&games, &game)?;
            let snap = actions::save(&paths, &games, title, label.as_deref())?;
            println!("Saved {title}: {} ({} paths)", snap.id, snap.meta.entries.len());
        }
        Command::Load { game, snapshot: id } => {
            let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
            let (title, _) = manifest::find(&games, &game)?;
            let loaded = actions::load(&paths, &games, title, id.as_deref())?;
            println!("Loaded {title}: {}", loaded.snapshot.id);
            if let Some(s) = loaded.safety {
                println!("Previous state kept as {}", s.id);
            }
        }
        Command::Hotkey { action } => {
            if hotkey::run(&paths, action).is_err() {
                std::process::exit(1);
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
