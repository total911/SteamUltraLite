use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{library, store};

#[derive(Clone, Serialize, Deserialize)]
pub struct Pending {
    version: u32,
    pub steam_id: u64,
    pub app_id: u32,
    pub library: PathBuf,
    pub update_dir: Option<PathBuf>,
    pub folder: String,
}

impl Pending {
    pub fn new(steam_id: u64, app_id: u32, library: PathBuf, update_dir: Option<PathBuf>, folder: String) -> Option<Self> {
        let item = Self { version: 1, steam_id, app_id, library, update_dir, folder };
        item.valid().then_some(item)
    }

    fn valid(&self) -> bool {
        self.version == 1 && self.steam_id != 0 && self.app_id != 0
            && library::configured_root(&self.library)
            && depot::install::validate_folder_name(&self.folder).is_ok()
            && self.update_dir.as_ref().is_none_or(|dir| {
                dir == &self.library.join("steamapps").join("common").join(&self.folder)
            })
    }
}

fn path(steam_id: u64) -> PathBuf {
    store::config_dir().join("operations").join(format!("{steam_id}.json"))
}

fn read(path: &Path, steam_id: u64) -> Option<Pending> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(16 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 16 * 1024 { return None; }
    let item: Pending = serde_json::from_slice(&bytes).ok()?;
    (item.steam_id == steam_id && item.valid()).then_some(item)
}

pub fn load(steam_id: u64) -> Option<Pending> {
    (steam_id != 0).then(|| read(&path(steam_id), steam_id)).flatten()
}

pub fn save(item: &Pending) -> io::Result<()> {
    if !item.valid() { return Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid operation")); }
    let bytes = serde_json::to_vec(item).map_err(io::Error::other)?;
    store::write_private(&path(item.steam_id), &bytes)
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
    fn unfinished_operations_are_account_scoped_and_validate_paths() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("pending.json");
        let library = if cfg!(windows) { PathBuf::from("E:\\Games") } else { root.path().to_path_buf() };
        let item = Pending::new(10, 42, library.clone(), None, "Game".into()).unwrap();
        store::write_private(&file, &serde_json::to_vec(&item).unwrap()).unwrap();
        assert_eq!(read(&file, 10).unwrap().app_id, 42);
        assert!(read(&file, 11).is_none());
        assert!(Pending::new(10, 42, library, None, "..".into()).is_none());
    }
}
