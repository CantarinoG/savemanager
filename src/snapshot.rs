//! Snapshots: copies of a game's save files that can be restored later.
//!
//! Layout under the snapshots root:
//!
//! ```text
//! <game-slug>/<id>/meta.yaml   which original paths each copy came from
//! <game-slug>/<id>/0/...       copy of the first path (file or directory)
//! <game-slug>/<id>/1/...
//! ```
//!
//! Ids are timestamps (`20261218-143200`), so sorting them sorts by time.
//! Loading a snapshot first takes an automatic *safety* snapshot of the
//! current files, so a load can always be undone. Safety snapshots are never
//! picked as "the latest" snapshot, otherwise pressing load twice would undo
//! the first load.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

const META_FILE: &str = "meta.yaml";
const SAFETY_LABEL: &str = "before-load";
const SAFETY_KEEP: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub game: String,
    /// RFC 3339 creation time.
    pub created: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Automatic snapshot taken before a load.
    #[serde(default)]
    pub safety: bool,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub index: usize,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub id: String,
    pub dir: PathBuf,
    pub meta: Meta,
}

fn game_dir(root: &Path, game: &str) -> PathBuf {
    let slug: String = game
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    root.join(slug)
}

fn clean_label(label: &str) -> String {
    label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn create(
    root: &Path,
    game: &str,
    targets: &[PathBuf],
    label: Option<&str>,
    safety: bool,
) -> Result<Snapshot> {
    if targets.is_empty() {
        bail!("no save files found for {game}");
    }
    let parent = game_dir(root, game);
    fs::create_dir_all(&parent)?;

    let now = chrono::Local::now();
    let mut id = now.format("%Y%m%d-%H%M%S").to_string();
    if let Some(l) = label.map(clean_label).filter(|l| !l.is_empty()) {
        id = format!("{id}-{l}");
    }
    let mut final_id = id.clone();
    let mut n = 2;
    while parent.join(&final_id).exists() {
        final_id = format!("{id}-{n}");
        n += 1;
    }

    // Build in a temporary directory so an interrupted save is never listed.
    let tmp = parent.join(format!(".{final_id}.part"));
    let result = (|| -> Result<Meta> {
        fs::create_dir_all(&tmp)?;
        let mut entries = Vec::new();
        for (index, path) in targets.iter().enumerate() {
            copy_path(path, &tmp.join(index.to_string()))
                .with_context(|| format!("cannot copy {}", path.display()))?;
            entries.push(Entry { index, path: path.clone() });
        }
        let meta = Meta {
            game: game.to_string(),
            created: now.to_rfc3339(),
            label: label.map(str::to_string),
            safety,
            entries,
        };
        fs::write(tmp.join(META_FILE), serde_yaml::to_string(&meta)?)?;
        Ok(meta)
    })();
    let meta = match result {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    let dir = parent.join(&final_id);
    fs::rename(&tmp, &dir)?;
    Ok(Snapshot { id: final_id, dir, meta })
}

/// Take a manual snapshot of `targets`.
pub fn save(root: &Path, game: &str, targets: &[PathBuf], label: Option<&str>) -> Result<Snapshot> {
    create(root, game, targets, label, false)
}

/// All snapshots of a game, oldest first. Unreadable ones are skipped.
pub fn list(root: &Path, game: &str) -> Vec<Snapshot> {
    let Ok(read) = fs::read_dir(game_dir(root, game)) else {
        return Vec::new();
    };
    let mut out: Vec<Snapshot> = read
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let dir = e.path();
            let text = fs::read_to_string(dir.join(META_FILE)).ok()?;
            let meta: Meta = serde_yaml::from_str(&text).ok()?;
            Some(Snapshot { id: e.file_name().to_string_lossy().into_owned(), dir, meta })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// The newest manual snapshot (safety snapshots are ignored).
pub fn latest(root: &Path, game: &str) -> Option<Snapshot> {
    list(root, game).into_iter().rev().find(|s| !s.meta.safety)
}

/// Find a snapshot by exact id or unique prefix.
pub fn find(root: &Path, game: &str, id: &str) -> Result<Snapshot> {
    let all = list(root, game);
    if let Some(s) = all.iter().find(|s| s.id == id) {
        return Ok(s.clone());
    }
    let mut hits: Vec<&Snapshot> = all.iter().filter(|s| s.id.starts_with(id)).collect();
    match hits.len() {
        0 => bail!("no snapshot {id:?} for {game}"),
        1 => Ok(hits.remove(0).clone()),
        _ => bail!("snapshot id {id:?} is ambiguous"),
    }
}

/// Restore `snapshot`. The files currently at `current` are first saved as a
/// safety snapshot (returned), then replaced by the snapshot's contents.
pub fn load(root: &Path, snapshot: &Snapshot, current: &[PathBuf]) -> Result<Option<Snapshot>> {
    let game = &snapshot.meta.game;
    let safety = if current.is_empty() {
        None
    } else {
        let s = create(root, game, current, Some(SAFETY_LABEL), true)?;
        prune_safety(root, game);
        Some(s)
    };

    // Clear what is there now so slots that did not exist in the snapshot
    // do not linger, then put the snapshot's files back.
    let to_clear = current.iter().chain(snapshot.meta.entries.iter().map(|e| &e.path));
    for path in to_clear {
        remove_path(path)?;
    }
    for entry in &snapshot.meta.entries {
        if let Some(parent) = entry.path.parent() {
            fs::create_dir_all(parent)?;
        }
        copy_path(&snapshot.dir.join(entry.index.to_string()), &entry.path)
            .with_context(|| format!("cannot restore {}", entry.path.display()))?;
    }
    Ok(safety)
}

fn prune_safety(root: &Path, game: &str) {
    let safety: Vec<Snapshot> = list(root, game).into_iter().filter(|s| s.meta.safety).collect();
    for old in safety.iter().take(safety.len().saturating_sub(SAFETY_KEEP)) {
        let _ = fs::remove_dir_all(&old.dir);
    }
}

fn remove_path(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => fs::remove_file(path)?,
        Err(_) => {}
    }
    Ok(())
}

/// Copy a file or directory tree, keeping modification times. Symlinked
/// files are copied as regular files; symlinked directories are skipped.
fn copy_path(src: &Path, dst: &Path) -> Result<()> {
    let meta = fs::metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_symlink() && path.is_dir() {
                continue;
            }
            copy_path(&path, &dst.join(entry.file_name()))?;
        }
    } else {
        fs::copy(src, dst)?;
        if let Ok(modified) = meta.modified() {
            if let Ok(f) = File::options().write(true).open(dst) {
                let _ = f.set_modified(modified);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        saves: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("snapshots");
        let saves = dir.path().join("game/saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("slot1.sav"), "one").unwrap();
        fs::create_dir_all(saves.join("sub")).unwrap();
        fs::write(saves.join("sub/slot2.sav"), "two").unwrap();
        Fixture { root, saves, _dir: dir }
    }

    #[test]
    fn save_then_load_restores_files() {
        let f = fixture();
        let targets = vec![f.saves.clone()];
        let snap = save(&f.root, "G", &targets, None).unwrap();

        fs::write(f.saves.join("slot1.sav"), "changed").unwrap();
        fs::write(f.saves.join("new.sav"), "extra").unwrap();
        fs::remove_file(f.saves.join("sub/slot2.sav")).unwrap();

        load(&f.root, &snap, &targets).unwrap();
        assert_eq!(fs::read_to_string(f.saves.join("slot1.sav")).unwrap(), "one");
        assert_eq!(fs::read_to_string(f.saves.join("sub/slot2.sav")).unwrap(), "two");
        assert!(!f.saves.join("new.sav").exists());
    }

    #[test]
    fn load_makes_safety_snapshot_that_is_not_latest() {
        let f = fixture();
        let targets = vec![f.saves.clone()];
        let snap = save(&f.root, "G", &targets, Some("boss 1")).unwrap();
        fs::write(f.saves.join("slot1.sav"), "after").unwrap();

        let safety = load(&f.root, &snap, &targets).unwrap().expect("safety snapshot");
        assert!(safety.meta.safety);
        assert_eq!(fs::read_to_string(safety.dir.join("0/slot1.sav")).unwrap(), "after");
        assert_eq!(list(&f.root, "G").len(), 2);
        assert_eq!(latest(&f.root, "G").unwrap().id, snap.id);
    }

    #[test]
    fn load_works_when_files_are_gone() {
        let f = fixture();
        let snap = save(&f.root, "G", &[f.saves.clone()], None).unwrap();
        fs::remove_dir_all(&f.saves).unwrap();
        assert!(load(&f.root, &snap, &[]).unwrap().is_none());
        assert_eq!(fs::read_to_string(f.saves.join("slot1.sav")).unwrap(), "one");
    }

    #[test]
    fn save_without_targets_fails_and_ids_are_unique() {
        let f = fixture();
        assert!(save(&f.root, "G", &[], None).is_err());
        let a = save(&f.root, "G", &[f.saves.clone()], None).unwrap();
        let b = save(&f.root, "G", &[f.saves.clone()], None).unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(latest(&f.root, "G").unwrap().id, b.id);
    }

    #[test]
    fn find_by_prefix() {
        let f = fixture();
        let a = save(&f.root, "G", &[f.saves.clone()], Some("x")).unwrap();
        assert_eq!(find(&f.root, "G", &a.id[..8]).unwrap().id, a.id);
        assert!(find(&f.root, "G", "nope").is_err());
    }

    #[test]
    fn old_safety_snapshots_are_pruned() {
        let f = fixture();
        let targets = vec![f.saves.clone()];
        let snap = save(&f.root, "G", &targets, None).unwrap();
        for _ in 0..(SAFETY_KEEP + 3) {
            load(&f.root, &snap, &targets).unwrap();
        }
        let safety = list(&f.root, "G").iter().filter(|s| s.meta.safety).count();
        assert_eq!(safety, SAFETY_KEEP);
    }
}
