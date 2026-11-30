use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::library::Game;

#[derive(Deserialize)]
struct Database {
    version: u32,
    games: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    app_id: u32,
    name: String,
    executable: String,
    bitness: u8,
    status: Method,
    tested_build_id: u64,
    verified_on: String,
    limitations: String,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Direct,
    Steam,
    Problem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unknown,
    Direct,
    Steam,
    NeedsRetest,
    Problem,
}

impl Status {
    pub fn label(self, russian: bool) -> &'static str {
        match (self, russian) {
            (Self::Unknown, true) => "Совместимость не проверена",
            (Self::Unknown, false) => "Compatibility not tested",
            (Self::Direct, true) => "Поддерживается прямой запуск",
            (Self::Direct, false) => "Direct launch supported",
            (Self::Steam, true) => "Требуется официальный Steam",
            (Self::Steam, false) => "Official Steam required",
            (Self::NeedsRetest, true) => "Требуется проверка после обновления",
            (Self::NeedsRetest, false) => "Retest required after update",
            (Self::Problem, true) => "Обнаружена проблема запуска",
            (Self::Problem, false) => "Launch problem found",
        }
    }
}

fn database() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let parsed: Result<Database, _> = serde_json::from_str(include_str!("../compatibility.json"));
        match parsed {
            Ok(db) if db.valid() => db,
            _ => Database { version: 1, games: Vec::new() },
        }
    })
}

impl Database {
    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        self.version == 1 && self.games.iter().all(|game| {
            game.app_id > 0 && ids.insert(game.app_id) && !game.name.trim().is_empty()
                && depot::install::validate_rel_path(&game.executable).is_ok()
                && matches!(game.bitness, 32 | 64) && game.tested_build_id > 0
                && game.verified_on.len() == 10 && !game.limitations.trim().is_empty()
        })
    }
}

fn record(id: u32) -> Option<&'static Record> {
    database().games.iter().find(|game| game.app_id == id)
}

fn official_launch_matches(game: &Game, expected: &str) -> bool {
    let Some(app) = &game.content else { return true };
    if app.launch.is_empty() { return true; }
    app.launch.iter().filter(|option| option.runs_on_this_os()).any(|option| {
        let value = option.executable.trim().trim_matches('"').replace('\\', "/");
        let value = value.strip_prefix("%INSTALLDIR%/").unwrap_or(&value);
        let value = value.strip_prefix("./").unwrap_or(value);
        value.eq_ignore_ascii_case(expected)
            && option.arguments.trim().is_empty()
            && matches!(option.working_dir.trim(), "" | "." | "%INSTALLDIR%")
    })
}

pub fn status(game: &Game) -> Status {
    let Some(record) = record(game.id) else { return Status::Unknown };
    match record.status {
        Method::Direct if game.build_id != Some(record.tested_build_id)
            || !official_launch_matches(game, &record.executable) => Status::NeedsRetest,
        Method::Direct => Status::Direct,
        Method::Steam => Status::Steam,
        Method::Problem => Status::Problem,
    }
}

pub fn direct(game: &Game) -> Result<Option<PathBuf>, String> {
    if status(game) != Status::Direct { return Ok(None); }
    let record = record(game.id).ok_or("Compatibility record is unavailable")?;
    let dir = game.install_dir.as_ref().ok_or("Game folder is unavailable")?;
    for ancestor in dir.ancestors().filter(|path| !path.as_os_str().is_empty()) {
        depot::install::ensure_real_dir(ancestor).map_err(|_| "Unsafe game folder")?;
    }
    let exe = depot::install::resolve_inside(dir, &record.executable).map_err(|_| "Unsafe game executable path")?;
    let metadata = std::fs::symlink_metadata(&exe).map_err(|_| "Game executable is unavailable")?;
    if !metadata.is_file() || local::is_symlink_or_reparse(&metadata) {
        return Err("Unsafe game executable".into());
    }
    Ok(Some(exe))
}

pub struct Session {
    child: Child,
    started: Instant,
}

impl Session {
    pub fn elapsed(&self) -> Duration { self.started.elapsed() }
    pub fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> { self.child.try_wait() }
}

pub fn start(game: &Game) -> Result<Option<Session>, String> {
    if let Some(exe) = direct(game)? {
        let dir = game.install_dir.as_ref().ok_or("Game folder is unavailable")?;
        let child = Command::new(exe).current_dir(dir).spawn()
            .map_err(|error| format!("Could not start the game: {error}"))?;
        Ok(Some(Session { child, started: Instant::now() }))
    } else {
        start_steam(game.id)?;
        Ok(None)
    }
}

pub fn start_steam(id: u32) -> Result<(), String> {
    if id == 0 { return Err("Invalid AppID".into()); }
    open::that_detached(format!("steam://run/{id}"))
        .map_err(|error| format!("Could not open Steam: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_builds_use_a_real_direct_executable() {
        assert!(database().valid());
        let folder = tempfile::tempdir().unwrap();
        let mut game = Game::new(3048420, "Set Yourself on Fire");
        game.install_dir = Some(folder.path().to_path_buf());
        game.build_id = Some(25793065);
        assert_eq!(status(&game), Status::Direct);
        assert!(direct(&game).is_err());
        std::fs::write(folder.path().join("SetYourselfonFire.exe"), b"test").unwrap();
        assert_eq!(direct(&game).unwrap(), Some(folder.path().join("SetYourselfonFire.exe")));
        game.build_id = Some(25793066);
        assert_eq!(status(&game), Status::NeedsRetest);
        assert!(direct(&game).unwrap().is_none());
        game.id = 610670;
        assert_eq!(status(&game), Status::Unknown);
        assert!(direct(&game).unwrap().is_none());
        game.id = 260750;
        assert_eq!(status(&game), Status::Steam);
    }

    #[test]
    fn changed_official_launch_configuration_requires_retest() {
        let mut game = Game::new(757170, "KOLOBOK");
        game.build_id = Some(2316778);
        game.content = Some(model::OwnedApp {
            launch: vec![model::LaunchOption { executable: "different.exe".into(), arguments: String::new(), working_dir: String::new(), description: String::new(), os_list: model::THIS_OS.into() }],
            ..Default::default()
        });
        assert_eq!(status(&game), Status::NeedsRetest);
    }
}
