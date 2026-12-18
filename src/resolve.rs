//! Turning a manifest entry into real paths on this machine.
//!
//! A game can have saves in two kinds of places on Linux:
//!
//! * **Native** locations (`<home>`, `<xdgData>`, `<xdgConfig>`, `<base>`),
//!   used by rules that apply to Linux (or to no OS in particular).
//! * **Proton** locations: the Windows paths of a game running under Proton,
//!   which live inside `compatdata/<appid>/pfx`.
//!
//! Each place is described by a [`Context`]: a set of placeholder values plus
//! the OS/store the context stands for. A rule is expanded in every context
//! where its `when` constraints hold, and the paths that exist are returned.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::manifest::{Game, PathRule};

/// A Steam installation and the library folders it knows about.
#[derive(Debug, Clone)]
pub struct SteamInstall {
    pub root: PathBuf,
    pub libraries: Vec<PathBuf>,
}

/// Everything about the machine that path expansion depends on.
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    pub xdg_data: PathBuf,
    pub xdg_config: PathBuf,
    pub steam: Vec<SteamInstall>,
}

impl Env {
    pub fn detect() -> Self {
        let home = directories::BaseDirs::new()
            .map(|d| d.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("/"));
        let xdg = |var: &str, fallback: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        let xdg_data = xdg("XDG_DATA_HOME", ".local/share");
        let xdg_config = xdg("XDG_CONFIG_HOME", ".config");
        let steam = detect_steam(&home, &xdg_data);
        Self { home, xdg_data, xdg_config, steam }
    }
}

fn detect_steam(home: &Path, xdg_data: &Path) -> Vec<SteamInstall> {
    let candidates = [
        home.join(".steam/steam"),
        home.join(".steam/debian-installation"),
        xdg_data.join("Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    let mut seen = BTreeSet::new();
    let mut installs = Vec::new();
    for candidate in candidates {
        let Ok(root) = candidate.canonicalize() else { continue };
        if !root.join("steamapps").is_dir() || !seen.insert(root.clone()) {
            continue;
        }
        let mut libraries = vec![root.clone()];
        if let Ok(vdf) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
            for lib in parse_library_folders(&vdf) {
                if let Ok(lib) = lib.canonicalize() {
                    if !libraries.contains(&lib) {
                        libraries.push(lib);
                    }
                }
            }
        }
        installs.push(SteamInstall { root, libraries });
    }
    installs
}

/// Extract the `"path"` entries from Steam's `libraryfolders.vdf`.
pub fn parse_library_folders(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('"').collect();
            (parts.len() >= 4 && parts[1] == "path").then(|| PathBuf::from(parts[3]))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Native,
    Proton,
}

/// One place a game's files may live, and how to expand placeholders there.
#[derive(Debug)]
struct Context {
    kind: Kind,
    store: Option<&'static str>,
    /// Placeholder name (without angle brackets) to value.
    values: Vec<(&'static str, String)>,
}

impl Context {
    fn matches(&self, rule: &PathRule) -> bool {
        if rule.when.is_empty() {
            return true;
        }
        let os = match self.kind {
            Kind::Native => "linux",
            Kind::Proton => "windows",
        };
        rule.when.iter().any(|c| {
            c.os.as_deref().is_none_or(|o| o == os)
                && c.store.as_deref().is_none_or(|s| Some(s) == self.store)
        })
    }

    /// Replace placeholders; `None` if one is not available in this context.
    /// Substituted values are glob-escaped so they match literally.
    fn expand(&self, template: &str) -> Option<String> {
        let mut out = String::new();
        let mut rest = template;
        while let Some(start) = rest.find('<') {
            let Some(len) = rest[start..].find('>') else { break };
            let name = &rest[start + 1..start + len];
            out.push_str(&rest[..start]);
            if name.chars().all(|c| c.is_ascii_alphabetic()) && !name.is_empty() {
                if name == "storeUserId" {
                    out.push('*');
                } else {
                    let (_, value) = self.values.iter().find(|(n, _)| *n == name)?;
                    out.push_str(&glob::Pattern::escape(value));
                }
            } else {
                out.push_str(&rest[start..=start + len]);
            }
            rest = &rest[start + len + 1..];
        }
        out.push_str(rest);
        Some(out)
    }
}

fn contexts(game: &Game, env: &Env) -> Vec<Context> {
    let user = std::env::var("USER").unwrap_or_default();
    let native_values = |extra: Vec<(&'static str, String)>| {
        let mut v = vec![
            ("home", env.home.display().to_string()),
            ("xdgData", env.xdg_data.display().to_string()),
            ("xdgConfig", env.xdg_config.display().to_string()),
            ("osUserName", user.clone()),
        ];
        v.extend(extra);
        v
    };

    // Native, with no store: covers emulators and custom entries.
    let mut out = vec![Context { kind: Kind::Native, store: None, values: native_values(vec![]) }];

    let mut app_ids: Vec<u64> = game.steam.id.into_iter().collect();
    app_ids.extend(&game.id.steam_extra);

    for install in &env.steam {
        // Steam Cloud data (`<root>/userdata/...`) needs no install folder.
        out.push(Context {
            kind: Kind::Native,
            store: Some("steam"),
            values: native_values(vec![("root", install.root.display().to_string())]),
        });
        for library in &install.libraries {
            let common = library.join("steamapps/common");
            let bases: Vec<PathBuf> = game
                .install_dir
                .keys()
                .map(|d| common.join(d))
                .filter(|p| p.is_dir())
                .collect();

            for base in &bases {
                out.push(Context {
                    kind: Kind::Native,
                    store: Some("steam"),
                    values: native_values(vec![
                        ("base", base.display().to_string()),
                        ("root", install.root.display().to_string()),
                    ]),
                });
            }

            for id in &app_ids {
                let pfx = library.join(format!("steamapps/compatdata/{id}/pfx"));
                let user_dir = pfx.join("drive_c/users/steamuser");
                if !user_dir.is_dir() {
                    continue;
                }
                let shown = |p: PathBuf| p.display().to_string();
                let mut values = vec![
                    ("home", shown(user_dir.clone())),
                    ("osUserName", "steamuser".to_string()),
                    ("winAppData", shown(user_dir.join("AppData/Roaming"))),
                    ("winLocalAppData", shown(user_dir.join("AppData/Local"))),
                    ("winDocuments", shown(user_dir.join("Documents"))),
                    ("winPublic", shown(pfx.join("drive_c/users/Public"))),
                    ("winProgramData", shown(pfx.join("drive_c/ProgramData"))),
                    ("winDir", shown(pfx.join("drive_c/windows"))),
                    ("root", install.root.display().to_string()),
                ];
                if let Some(base) = bases.first() {
                    values.push(("base", shown(base.clone())));
                }
                out.push(Context { kind: Kind::Proton, store: Some("steam"), values });
            }
        }
    }
    out
}

/// Existing save paths for `game` on this machine, sorted and de-duplicated.
/// Only rules tagged as saves (or untagged) are considered.
pub fn save_paths(game: &Game, env: &Env) -> Vec<PathBuf> {
    let options = glob::MatchOptions {
        case_sensitive: false,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    };
    let mut found = BTreeSet::new();
    for ctx in contexts(game, env) {
        for (template, rule) in &game.files {
            if !rule.is_save() || !ctx.matches(rule) {
                continue;
            }
            let Some(pattern) = ctx.expand(template) else { continue };
            let Ok(matches) = glob::glob_with(&pattern, options) else { continue };
            found.extend(matches.flatten().filter(|p| p.exists()));
        }
    }
    drop_nested(found)
}

/// Remove paths that live inside another path in the set (the parent already
/// covers them). Input is sorted, so parents come before their children.
fn drop_nested(paths: BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !out.iter().any(|parent| p.starts_with(parent)) {
            out.push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest;
    use std::fs;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    fn env(root: &Path) -> Env {
        Env {
            home: root.join("home"),
            xdg_data: root.join("home/.local/share"),
            xdg_config: root.join("home/.config"),
            steam: vec![SteamInstall {
                root: root.join("steam"),
                libraries: vec![root.join("steam")],
            }],
        }
    }

    #[test]
    fn parses_libraryfolders() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/a/b\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/c\"\n\t}\n}\n";
        assert_eq!(parse_library_folders(vdf), vec![PathBuf::from("/a/b"), PathBuf::from("/c")]);
    }

    #[test]
    fn native_xdg_path() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        touch(&env.xdg_data.join("shadPS4/savedata/1/slot.bin"));
        let games = manifest::parse(
            "Emu:\n  files:\n    <xdgData>/shadPS4/savedata:\n      tags: [save]\n",
        )
        .unwrap();
        assert_eq!(save_paths(&games["Emu"], &env), vec![env.xdg_data.join("shadPS4/savedata")]);
    }

    #[test]
    fn proton_prefix_for_windows_rules() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        let pfx = dir.path().join("steam/steamapps/compatdata/42/pfx/drive_c/users/steamuser");
        touch(&pfx.join("AppData/Local/Game/Saved/SaveGames/777/slot1.sav"));
        touch(&pfx.join("AppData/Local/Game/Saved/Config/settings.ini"));
        let games = manifest::parse(
            r#"
Game:
  files:
    "<winLocalAppData>/Game/Saved/SaveGames/<storeUserId>/slot*.sav":
      tags: [save]
      when:
        - os: windows
          store: steam
    "<winLocalAppData>/Game/Saved/Config/*.ini":
      tags: [config]
      when:
        - os: windows
  steam:
    id: 42
"#,
        )
        .unwrap();
        let found = save_paths(&games["Game"], &env);
        assert_eq!(found, vec![pfx.join("AppData/Local/Game/Saved/SaveGames/777/slot1.sav")]);
    }

    #[test]
    fn windows_rule_ignored_without_prefix_and_linux_rule_ignored_for_proton() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        touch(&env.home.join(".local/share/Game/save.dat"));
        let games = manifest::parse(
            r#"
Game:
  files:
    "<winAppData>/Game":
      tags: [save]
      when:
        - os: windows
    "<xdgData>/Game":
      tags: [save]
      when:
        - os: linux
    "<xdgConfig>/Game":
      tags: [save]
      when:
        - os: mac
"#,
        )
        .unwrap();
        assert_eq!(save_paths(&games["Game"], &env), vec![env.home.join(".local/share/Game")]);
    }

    #[test]
    fn base_placeholder_needs_install_dir() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        touch(&dir.path().join("steam/steamapps/common/MyGame/saves/a.sav"));
        let with_install = manifest::parse(
            "G:\n  files:\n    <base>/saves:\n      tags: [save]\n  installDir:\n    MyGame: {}\n",
        )
        .unwrap();
        let without = manifest::parse("G:\n  files:\n    <base>/saves:\n      tags: [save]\n").unwrap();
        assert_eq!(save_paths(&with_install["G"], &env).len(), 1);
        assert!(save_paths(&without["G"], &env).is_empty());
    }

    #[test]
    fn steam_userdata_without_install_dir() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        touch(&dir.path().join("steam/userdata/123/105600/remote/players/a.plr"));
        let games = manifest::parse(
            "T:\n  files:\n    <root>/userdata/<storeUserId>/105600/remote/players/*.plr:\n      tags: [save]\n      when:\n        - store: steam\n",
        )
        .unwrap();
        assert_eq!(save_paths(&games["T"], &env).len(), 1);
    }

    #[test]
    fn nested_paths_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let env = env(dir.path());
        touch(&env.home.join("g/a/one.sav"));
        let games = manifest::parse(
            "G:\n  files:\n    <home>/g:\n      tags: [save]\n    <home>/g/a/*.sav:\n      tags: [save]\n",
        )
        .unwrap();
        assert_eq!(save_paths(&games["G"], &env), vec![env.home.join("g")]);
    }

    #[test]
    fn untagged_rules_count_as_saves_config_does_not() {
        let games = manifest::parse(
            "G:\n  files:\n    a: {}\n    b:\n      tags: [config]\n    c:\n      tags: [save]\n",
        )
        .unwrap();
        let g = &games["G"];
        assert!(g.files["a"].is_save());
        assert!(!g.files["b"].is_save());
        assert!(g.files["c"].is_save());
    }
}
