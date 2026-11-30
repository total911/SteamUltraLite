//! A durable per-account reminder to upload saves after a direct game session.
use std::path::PathBuf;

fn path(root: &std::path::Path, steam_id: u64, app_id: u32) -> PathBuf {
    root.join("cloud-pending").join(steam_id.to_string()).join(format!("{app_id}.json"))
}

pub fn mark(steam_id: u64, app_id: u32) -> Result<(), String> {
    mark_in(&crate::store::config_dir(), steam_id, app_id)
}

fn mark_in(root: &std::path::Path, steam_id: u64, app_id: u32) -> Result<(), String> {
    crate::store::write_private(&path(root, steam_id, app_id), b"{\"pending\":true}")
        .map_err(|error| error.to_string())
}

pub fn exists(steam_id: u64, app_id: u32) -> bool {
    path(&crate::store::config_dir(), steam_id, app_id).is_file()
}

pub fn clear(steam_id: u64, app_id: u32) -> Result<(), String> {
    clear_in(&crate::store::config_dir(), steam_id, app_id)
}

fn clear_in(root: &std::path::Path, steam_id: u64, app_id: u32) -> Result<(), String> {
    match std::fs::remove_file(path(root, steam_id, app_id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_sync_is_account_scoped_and_survives_reopen() {
        let root = tempfile::tempdir().unwrap();
        let app = 987_654_321;
        let first = 76561190000000101;
        let second = 76561190000000102;
        mark_in(root.path(), first, app).unwrap();
        assert!(path(root.path(), first, app).is_file());
        assert!(!path(root.path(), second, app).exists());
        clear_in(root.path(), first, app).unwrap();
        assert!(!path(root.path(), first, app).exists());
    }
}
