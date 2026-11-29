use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::store;

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    steam_id: u64,
    app_ids: Vec<u32>,
}

fn path(steam_id: u64) -> PathBuf {
    store::config_dir().join("favorites").join(format!("{steam_id}.json"))
}

fn read(path: &Path, steam_id: u64) -> HashSet<u32> {
    let Ok(file) = std::fs::File::open(path) else { return HashSet::new() };
    let mut bytes = Vec::new();
    if file.take(64 * 1024 + 1).read_to_end(&mut bytes).is_err() || bytes.len() > 64 * 1024 {
        return HashSet::new();
    }
    let Ok(saved) = serde_json::from_slice::<Saved>(&bytes) else { return HashSet::new() };
    if saved.version != 1 || saved.steam_id != steam_id || saved.app_ids.len() > 10_000 {
        return HashSet::new();
    }
    saved.app_ids.into_iter().filter(|id| *id != 0).collect()
}

pub fn load(steam_id: u64) -> HashSet<u32> {
    if steam_id == 0 { HashSet::new() } else { read(&path(steam_id), steam_id) }
}

pub fn save(steam_id: u64, ids: &HashSet<u32>) -> io::Result<()> {
    if steam_id == 0 || ids.len() > 10_000 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid favorites"));
    }
    let mut app_ids: Vec<u32> = ids.iter().copied().collect();
    app_ids.sort_unstable();
    let bytes = serde_json::to_vec(&Saved { version: 1, steam_id, app_ids }).map_err(io::Error::other)?;
    store::write_private(&path(steam_id), &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorites_are_scoped_and_damaged_data_is_ignored() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("favorites.json");
        store::write_private(&file, &serde_json::to_vec(&Saved { version: 1, steam_id: 10, app_ids: vec![42, 42, 0] }).unwrap()).unwrap();
        assert_eq!(read(&file, 10), HashSet::from([42]));
        assert!(read(&file, 11).is_empty());
        std::fs::write(&file, b"bad json").unwrap();
        assert!(read(&file, 10).is_empty());
    }
}
