use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{library::Game, store};

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_GAMES: usize = 50_000;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    steam_id: u64,
    synced_at: u64,
    games: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: u32,
    name: String,
    developer: Option<String>,
    publisher: Option<String>,
    playtime_minutes: Option<u64>,
    achievement_progress: Option<(u32, u32)>,
    achievements: Option<bool>,
    cards: Option<bool>,
    cloud: bool,
}

fn path(steam_id: u64) -> PathBuf {
    store::config_dir().join("library-cache").join(format!("{steam_id}.json"))
}

pub fn load(steam_id: u64) -> Option<(Vec<Game>, u64)> {
    read(&path(steam_id), steam_id)
}

fn read(path: &Path, steam_id: u64) -> Option<(Vec<Game>, u64)> {
    if steam_id == 0 { return None; }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES { return None; }
    let snapshot: Snapshot = serde_json::from_slice(&bytes).ok()?;
    if snapshot.version != VERSION || snapshot.steam_id != steam_id || snapshot.synced_at == 0
        || snapshot.games.len() > MAX_GAMES { return None; }
    let mut ids = HashSet::new();
    let mut games = Vec::with_capacity(snapshot.games.len());
    for entry in snapshot.games {
        if entry.id == 0 || !ids.insert(entry.id) || entry.name.is_empty() || entry.name.len() > 1024
            || entry.developer.as_ref().is_some_and(|value| value.len() > 1024)
            || entry.publisher.as_ref().is_some_and(|value| value.len() > 1024) { return None; }
        let mut game = Game::new(entry.id, &entry.name);
        game.developer = entry.developer;
        game.publisher = entry.publisher;
        game.playtime_minutes = entry.playtime_minutes;
        game.achievement_progress = entry.achievement_progress;
        game.achievements = entry.achievements;
        game.cards = entry.cards;
        game.cloud_cached = entry.cloud;
        games.push(game);
    }
    Some((games, snapshot.synced_at))
}

pub fn save(steam_id: u64, games: &[Game]) -> io::Result<()> {
    let synced_at = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_secs();
    save_at(&path(steam_id), steam_id, games, synced_at)
}

fn save_at(target: &Path, steam_id: u64, games: &[Game], synced_at: u64) -> io::Result<()> {
    if steam_id == 0 || games.len() > MAX_GAMES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid library cache"));
    }
    let snapshot = Snapshot {
        version: VERSION,
        steam_id,
        synced_at,
        games: games.iter().map(|game| Entry {
            id: game.id,
            name: game.name.clone(),
            developer: game.developer.clone(),
            publisher: game.publisher.clone(),
            playtime_minutes: game.playtime_minutes,
            achievement_progress: game.achievement_progress,
            achievements: game.achievements,
            cards: game.cards,
            cloud: game.cloud_cached || game.content.as_ref().and_then(|content| content.cloud.as_ref()).is_some(),
        }).collect(),
    };
    let bytes = serde_json::to_vec(&snapshot).map_err(io::Error::other)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Library cache exceeds 16 MiB"));
    }
    store::write_private(target, &bytes)
}

pub fn update_progress(steam_id: u64, app_id: u32, progress: Option<(u32, u32)>) -> io::Result<()> {
    update_progress_at(&path(steam_id), steam_id, app_id, progress)
}

fn update_progress_at(target: &Path, steam_id: u64, app_id: u32, progress: Option<(u32, u32)>) -> io::Result<()> {
    let (mut games, synced_at) = read(target, steam_id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Library cache unavailable"))?;
    let game = games.iter_mut().find(|game| game.id == app_id)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "App missing from library cache"))?;
    game.achievement_progress = progress;
    if progress.is_some_and(|(_, total)| total > 0) { game.achievements = Some(true); }
    save_at(target, steam_id, &games, synced_at)
}

pub fn clear(steam_id: u64) -> io::Result<()> {
    if steam_id == 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid account")); }
    match std::fs::remove_file(path(steam_id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_is_scoped_versioned_and_recovers_from_damage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.json");
        let snapshot = Snapshot { version: VERSION, steam_id: 10, synced_at: 123,
            games: vec![Entry { id: 42, name: "Game".into(), developer: Some("Dev".into()), publisher: None,
                playtime_minutes: Some(5), achievement_progress: Some((1, 3)), achievements: Some(true),
                cards: Some(false), cloud: true }] };
        let encoded = serde_json::to_vec(&snapshot).unwrap();
        let text = String::from_utf8(encoded.clone()).unwrap();
        for secret in ["refresh_token", "access_token", "password", "guard_data"] {
            assert!(!text.contains(secret));
        }
        std::fs::write(&path, encoded).unwrap();
        let (games, synced) = read(&path, 10).unwrap();
        assert_eq!(synced, 123);
        assert_eq!(games[0].id, 42);
        assert_eq!(games[0].achievement_progress, Some((1, 3)));
        assert!(games[0].cloud_cached);
        assert!(games[0].content.is_none());
        assert!(read(&path, 11).is_none());
        update_progress_at(&path, 10, 42, Some((2, 3))).unwrap();
        let (updated, updated_at) = read(&path, 10).unwrap();
        assert_eq!(updated_at, 123);
        assert_eq!(updated[0].achievement_progress, Some((2, 3)));
        assert!(updated[0].cloud_cached);
        let mut wrong_version = snapshot;
        wrong_version.version += 1;
        std::fs::write(&path, serde_json::to_vec(&wrong_version).unwrap()).unwrap();
        assert!(read(&path, 10).is_none());
        std::fs::write(&path, b"{broken").unwrap();
        assert!(read(&path, 10).is_none());
    }
}
