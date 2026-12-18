//! The `hotkey` command: act on whichever game is running, then report the
//! result with a desktop notification. Meant to be bound to a key, e.g. in sway.

use std::path::Path;

use anyhow::{Result, bail};
use clap::ValueEnum;

use crate::actions::{self, last_game};
use crate::detect::{self, Index};
use crate::manifest;
use crate::notify;
use crate::paths::Paths;
use crate::snapshot::Snapshot;

#[derive(Clone, Copy, ValueEnum)]
pub enum Action {
    Save,
    Load,
}

pub fn run(paths: &Paths, action: Action) -> Result<()> {
    match perform(paths, action) {
        Ok((title, body)) => {
            println!("{title}: {}", body.replace('\n', " - "));
            notify::info(&title, &body);
            Ok(())
        }
        Err(e) => {
            eprintln!("Error: {e:#}");
            notify::error("savemanager failed", &format!("{e:#}"));
            Err(e)
        }
    }
}

fn perform(paths: &Paths, action: Action) -> Result<(String, String)> {
    let games = manifest::load_all(&paths.manifest, &paths.overrides)?;
    if games.is_empty() {
        bail!("no games known; run `savemanager update-manifest`");
    }

    let index = Index::new(&games);
    let focus = detect::sway_focus();
    let (title, how) = match detect::detect(&index, focus.as_ref(), Path::new("/proc")) {
        Some(d) => (d.title, format!("detected from {}", d.how)),
        None => match last_game(paths).filter(|t| games.contains_key(t)) {
            Some(t) => (t, "no running game found, using last used game".to_string()),
            None => bail!("no running game detected and no game used before"),
        },
    };

    Ok(match action {
        Action::Save => {
            let snap = actions::save(paths, &games, &title, None)?;
            ("Saved".to_string(), format!("{title}\n{} ({how})", describe(&snap)))
        }
        Action::Load => {
            let loaded = actions::load(paths, &games, &title, None)?;
            (
                "Loaded".to_string(),
                format!(
                    "{title}\nrestored {} ({how})\nprevious state kept{}",
                    describe(&loaded.snapshot),
                    if loaded.safety.is_some() { "" } else { " (there was none)" },
                ),
            )
        }
    })
}

/// "snapshot from 14:32:05", plus the label if there is one.
fn describe(snap: &Snapshot) -> String {
    let time = chrono::DateTime::parse_from_rfc3339(&snap.meta.created)
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_else(|_| snap.id.clone());
    match &snap.meta.label {
        Some(l) => format!("snapshot from {time} \"{l}\""),
        None => format!("snapshot from {time}"),
    }
}
