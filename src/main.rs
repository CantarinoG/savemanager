mod manifest;
mod paths;
mod resolve;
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
    }
    Ok(())
}
