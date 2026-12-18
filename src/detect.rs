//! Working out which game is running, so a hotkey needs no game name.
//!
//! Tried in order, most reliable first:
//! 1. The focused window's class/app id (`steam_app_<id>` for Proton games).
//! 2. The focused window's process (`SteamGameId` in its environment, or a
//!    `steamapps/common/<dir>` path in its command line).
//! 3. Any running process, if that points to exactly one game.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::manifest::Games;

/// Lookup tables from Steam ids and install folder names to game titles.
pub struct Index {
    steam: HashMap<u64, String>,
    install: HashMap<String, String>,
}

impl Index {
    pub fn new(games: &Games) -> Self {
        let mut steam = HashMap::new();
        let mut install = HashMap::new();
        for (title, game) in games {
            if game.alias.is_some() {
                continue;
            }
            for id in game.steam.id.iter().chain(&game.id.steam_extra) {
                steam.entry(*id).or_insert_with(|| title.clone());
            }
            for dir in game.install_dir.keys() {
                install.entry(dir.to_lowercase()).or_insert_with(|| title.clone());
            }
        }
        Self { steam, install }
    }
}

/// The focused window, as reported by the compositor.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Focus {
    pub app_id: Option<String>,
    pub class: Option<String>,
    pub pid: Option<u32>,
}

/// Find the focused window in the output of `swaymsg -t get_tree`.
pub fn parse_focus(json: &str) -> Option<Focus> {
    fn walk(node: &serde_json::Value) -> Option<Focus> {
        if node["focused"].as_bool() == Some(true) {
            return Some(Focus {
                app_id: node["app_id"].as_str().map(str::to_string),
                class: node["window_properties"]["class"].as_str().map(str::to_string),
                pid: node["pid"].as_u64().map(|p| p as u32),
            });
        }
        ["nodes", "floating_nodes"]
            .iter()
            .filter_map(|k| node[k].as_array())
            .flatten()
            .find_map(walk)
    }
    walk(&serde_json::from_str(json).ok()?)
}

/// Ask sway for the focused window. `None` outside sway.
pub fn sway_focus() -> Option<Focus> {
    let out = Command::new("swaymsg").args(["-t", "get_tree"]).output().ok()?;
    out.status.success().then(|| parse_focus(&String::from_utf8_lossy(&out.stdout)))?
}

pub fn steam_id_from_class(class: &str) -> Option<u64> {
    class.strip_prefix("steam_app_")?.parse().ok()
}

/// Read `SteamGameId` / `SteamAppId` from a NUL-separated environment block.
pub fn steam_id_from_environ(environ: &[u8]) -> Option<u64> {
    environ.split(|&b| b == 0).find_map(|var| {
        let var = String::from_utf8_lossy(var);
        let value = var
            .strip_prefix("SteamGameId=")
            .or_else(|| var.strip_prefix("SteamAppId="))?;
        value.parse().ok().filter(|&id| id != 0)
    })
}

/// The folder name after `steamapps/common/` in a NUL-separated command line.
/// Windows-style paths (as seen under Proton) are understood too.
pub fn install_dir_from_cmdline(cmdline: &[u8]) -> Option<String> {
    const MARKER: &str = "steamapps/common/";
    cmdline.split(|&b| b == 0).find_map(|arg| {
        let arg = String::from_utf8_lossy(arg).replace('\\', "/");
        let at = arg.to_ascii_lowercase().find(MARKER)?;
        let dir = arg[at + MARKER.len()..].split('/').next()?;
        (!dir.is_empty()).then(|| dir.to_string())
    })
}

fn game_of_process(index: &Index, proc_dir: &Path) -> Option<String> {
    if let Ok(environ) = fs::read(proc_dir.join("environ")) {
        if let Some(title) = steam_id_from_environ(&environ).and_then(|id| index.steam.get(&id)) {
            return Some(title.clone());
        }
    }
    let cmdline = fs::read(proc_dir.join("cmdline")).ok()?;
    let dir = install_dir_from_cmdline(&cmdline)?;
    index.install.get(&dir.to_lowercase()).cloned()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Detected {
    pub title: String,
    /// Human-readable explanation of how the game was found.
    pub how: &'static str,
}

/// Detect the running game. `proc` is the `/proc` directory (a parameter so
/// tests can use a fake one).
pub fn detect(index: &Index, focus: Option<&Focus>, proc: &Path) -> Option<Detected> {
    if let Some(focus) = focus {
        let ids = [&focus.class, &focus.app_id]
            .into_iter()
            .flatten()
            .filter_map(|c| steam_id_from_class(c));
        for id in ids {
            if let Some(title) = index.steam.get(&id) {
                return Some(Detected { title: title.clone(), how: "focused window" });
            }
        }
        if let Some(pid) = focus.pid {
            if let Some(title) = game_of_process(index, &proc.join(pid.to_string())) {
                return Some(Detected { title, how: "focused process" });
            }
        }
    }

    let mut running = BTreeSet::new();
    for entry in fs::read_dir(proc).ok()?.flatten() {
        if entry.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            running.extend(game_of_process(index, &entry.path()));
        }
    }
    if running.len() == 1 {
        return running.into_iter().next().map(|title| Detected { title, how: "running process" });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest;

    fn index() -> Index {
        let games = manifest::parse(
            "Sifu:\n  steam:\n    id: 2138710\n  installDir:\n    Sifu: {}\nOther Game:\n  steam:\n    id: 5\n  installDir:\n    OtherDir: {}\nNick:\n  alias: Sifu\n",
        )
        .unwrap();
        Index::new(&games)
    }

    fn fake_proc(procs: &[(u32, &[u8], &[u8])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (pid, env, cmd) in procs {
            let p = dir.path().join(pid.to_string());
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("environ"), env).unwrap();
            fs::write(p.join("cmdline"), cmd).unwrap();
        }
        fs::create_dir_all(dir.path().join("self")).unwrap();
        dir
    }

    #[test]
    fn finds_focused_node_in_tree() {
        let json = r#"{"focused":false,"nodes":[{"focused":false,"nodes":[
            {"focused":true,"app_id":null,"pid":42,"window_properties":{"class":"steam_app_5"}}
        ],"floating_nodes":[]}],"floating_nodes":[]}"#;
        let f = parse_focus(json).unwrap();
        assert_eq!(f.pid, Some(42));
        assert_eq!(f.class.as_deref(), Some("steam_app_5"));
        assert_eq!(f.app_id, None);
        assert!(parse_focus("not json").is_none());
    }

    #[test]
    fn parses_class_environ_and_cmdline() {
        assert_eq!(steam_id_from_class("steam_app_2138710"), Some(2138710));
        assert_eq!(steam_id_from_class("firefox"), None);
        assert_eq!(steam_id_from_environ(b"A=1\0SteamGameId=77\0B=2\0"), Some(77));
        assert_eq!(steam_id_from_environ(b"SteamAppId=0\0"), None);
        assert_eq!(
            install_dir_from_cmdline(b"/x/SteamApps/Common/My Game/bin/run\0--flag\0"),
            Some("My Game".to_string())
        );
        assert_eq!(
            install_dir_from_cmdline(b"Z:\\home\\u\\steamapps\\common\\Sifu\\Sifu.exe\0"),
            Some("Sifu".to_string())
        );
        assert_eq!(install_dir_from_cmdline(b"/usr/bin/foot\0"), None);
    }

    #[test]
    fn detects_from_window_class() {
        let proc = fake_proc(&[]);
        let focus = Focus { class: Some("steam_app_2138710".into()), ..Default::default() };
        let d = detect(&index(), Some(&focus), proc.path()).unwrap();
        assert_eq!((d.title.as_str(), d.how), ("Sifu", "focused window"));
    }

    #[test]
    fn detects_from_focused_process_env_then_cmdline() {
        let proc = fake_proc(&[(10, b"SteamGameId=5\0", b"wine\0"), (11, b"", b"/g/steamapps/common/Sifu/s\0")]);
        let idx = index();
        let by_env = Focus { pid: Some(10), ..Default::default() };
        assert_eq!(detect(&idx, Some(&by_env), proc.path()).unwrap().title, "Other Game");
        let by_cmd = Focus { pid: Some(11), ..Default::default() };
        assert_eq!(detect(&idx, Some(&by_cmd), proc.path()).unwrap().title, "Sifu");
    }

    #[test]
    fn falls_back_to_unique_running_game_but_not_ambiguous() {
        let one = fake_proc(&[(1, b"SteamGameId=5\0", b""), (2, b"SteamGameId=5\0", b""), (3, b"", b"foot\0")]);
        let d = detect(&index(), None, one.path()).unwrap();
        assert_eq!((d.title.as_str(), d.how), ("Other Game", "running process"));

        let two = fake_proc(&[(1, b"SteamGameId=5\0", b""), (2, b"SteamGameId=2138710\0", b"")]);
        assert!(detect(&index(), None, two.path()).is_none());
        assert!(detect(&index(), None, fake_proc(&[]).path()).is_none());
    }

    #[test]
    fn aliases_are_not_indexed() {
        assert!(!index().install.values().any(|t| t == "Nick"));
    }
}
