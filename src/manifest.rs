//! Parsing and merging of Ludusavi-format game manifests.
//!
//! Format reference:
//! <https://github.com/mtkennerly/ludusavi-manifest/blob/data/data/schema.yaml>
//!
//! Parsing is deliberately tolerant: unknown fields are ignored so that new
//! manifest fields do not break older versions of this tool.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

/// All known games, keyed by title.
pub type Games = BTreeMap<String, Game>;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Game {
    pub files: BTreeMap<String, PathRule>,
    #[serde(rename = "installDir")]
    pub install_dir: BTreeMap<String, serde_yaml::Value>,
    pub registry: BTreeMap<String, PathRule>,
    pub steam: StoreId,
    pub gog: StoreId,
    pub id: ExtraIds,
    /// When set, this entry is only a nickname for another game's title.
    pub alias: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PathRule {
    pub tags: Vec<String>,
    pub when: Vec<Constraint>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Constraint {
    pub os: Option<String>,
    pub store: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StoreId {
    pub id: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ExtraIds {
    pub flatpak: Option<String>,
    pub lutris: Option<String>,
    #[serde(rename = "steamExtra")]
    pub steam_extra: Vec<u64>,
    #[serde(rename = "gogExtra")]
    pub gog_extra: Vec<u64>,
}

impl PathRule {
    /// Untagged rules count as saves so that hand-written overrides can omit tags.
    pub fn is_save(&self) -> bool {
        self.tags.is_empty() || self.tags.iter().any(|t| t == "save")
    }
}

/// Parse a manifest from YAML text.
#[cfg(test)]
pub fn parse(text: &str) -> Result<Games> {
    serde_yaml::from_str(text).context("invalid manifest YAML")
}

/// Load a manifest from a file.
pub fn load(path: &Path) -> Result<Games> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    serde_yaml::from_reader(BufReader::new(file))
        .with_context(|| format!("invalid manifest YAML in {}", path.display()))
}

/// Merge `overrides` into `base`. An override replaces the base entry with the
/// same title entirely; new titles are added.
pub fn merge(mut base: Games, overrides: Games) -> Games {
    base.extend(overrides);
    base
}

/// Load the downloaded manifest (if present) merged with the user's overrides
/// (if present). Missing files are treated as empty.
pub fn load_all(manifest: &Path, overrides: &Path) -> Result<Games> {
    let base = if manifest.exists() {
        load(manifest)?
    } else {
        Games::new()
    };
    let extra = if overrides.exists() {
        load(overrides)?
    } else {
        Games::new()
    };
    Ok(merge(base, extra))
}

/// Case-insensitive substring search over game titles.
pub fn search<'a>(games: &'a Games, query: &str) -> Vec<(&'a String, &'a Game)> {
    let q = query.to_lowercase();
    games
        .iter()
        .filter(|(name, _)| name.to_lowercase().contains(&q))
        .collect()
}

/// Find one game by a user-supplied name: exact title (case-insensitive),
/// following one alias hop, otherwise a unique substring match.
pub fn find<'a>(games: &'a Games, name: &str) -> Result<(&'a String, &'a Game)> {
    let lower = name.to_lowercase();
    if let Some((title, game)) = games.iter().find(|(t, _)| t.to_lowercase() == lower) {
        if let Some(target) = &game.alias {
            if let Some(entry) = games.get_key_value(target) {
                return Ok(entry);
            }
        }
        return Ok((title, game));
    }
    let mut matches = search(games, name);
    match matches.len() {
        0 => anyhow::bail!("no game matches {name:?}"),
        1 => Ok(matches.remove(0)),
        n => {
            let shown: Vec<&str> = matches.iter().take(10).map(|(t, _)| t.as_str()).collect();
            anyhow::bail!(
                "{n} games match {name:?}, be more specific: {}{}",
                shown.join(", "),
                if n > 10 { ", ..." } else { "" }
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
An Example Game:
  files:
    <base>/saves:
      tags:
        - save
    <base>/settings.json:
      when:
        - os: windows
        - os: linux
      tags:
        - config
  installDir:
    AnExampleGame: {}
  registry:
    HKEY_CURRENT_USER/Software/An Example Game:
      tags:
        - save
  steam:
    id: 123
  futureField:
    anything: goes
Other Game:
  files:
    <home>/other:
      tags:
        - save
"#;

    #[test]
    fn parses_example() {
        let games = parse(SAMPLE).unwrap();
        let g = &games["An Example Game"];
        assert_eq!(g.steam.id, Some(123));
        assert!(g.files["<base>/saves"].is_save());
        assert!(!g.files["<base>/settings.json"].is_save());
        assert_eq!(g.files["<base>/settings.json"].when.len(), 2);
        assert!(g.install_dir.contains_key("AnExampleGame"));
        assert_eq!(g.registry.len(), 1);
    }

    #[test]
    fn override_replaces_whole_entry_and_adds_new() {
        let base = parse(SAMPLE).unwrap();
        let over = parse(
            "Other Game:\n  files:\n    <home>/mine:\n      tags: [save]\nNew Game:\n  files: {}\n",
        )
        .unwrap();
        let merged = merge(base, over);
        assert_eq!(merged.len(), 3);
        let other = &merged["Other Game"];
        assert!(other.files.contains_key("<home>/mine"));
        assert!(!other.files.contains_key("<home>/other"));
    }

    #[test]
    fn load_all_tolerates_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let games = load_all(&dir.path().join("a.yaml"), &dir.path().join("b.yaml")).unwrap();
        assert!(games.is_empty());
    }

    #[test]
    fn find_exact_unique_alias_and_ambiguous() {
        let games = parse(
            "Alpha Game:\n  files: {}\nBeta Game:\n  files: {}\nNick:\n  alias: Beta Game\n",
        )
        .unwrap();
        assert_eq!(find(&games, "alpha game").unwrap().0, "Alpha Game");
        assert_eq!(find(&games, "alph").unwrap().0, "Alpha Game");
        assert_eq!(find(&games, "nick").unwrap().0, "Beta Game");
        assert!(find(&games, "game").is_err());
        assert!(find(&games, "zzz").is_err());
    }

    #[test]
    fn search_is_case_insensitive() {
        let games = parse(SAMPLE).unwrap();
        assert_eq!(search(&games, "EXAMPLE").len(), 1);
        assert_eq!(search(&games, "game").len(), 2);
    }
}
