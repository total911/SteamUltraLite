use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use sha1::{Digest, Sha1};

use crate::download;

#[derive(Clone, Default)]
pub struct Report {
    pub checked: usize,
    pub damaged: usize,
    pub missing: usize,
    pub download_bytes: u64,
}

fn installed_depots(root: &Path, app_id: u32) -> Result<HashSet<u32>, String> {
    let path = root.join("steamapps").join(format!("appmanifest_{app_id}.acf"));
    let meta = std::fs::symlink_metadata(&path).map_err(|_| "Game manifest is unavailable")?;
    if local::is_symlink_or_reparse(&meta) || !meta.is_file() { return Err("Unsafe game manifest".into()); }
    let mut bytes = Vec::new();
    std::fs::File::open(path).map_err(|_| "Game manifest is unavailable")?
        .take(1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|_| "Game manifest is unavailable")?;
    if bytes.len() > 1024 * 1024 { return Err("Game manifest exceeds 1 MiB".into()); }
    let text = String::from_utf8(bytes).map_err(|_| "Invalid game manifest")?;
    let doc = vdf::parse(&text).map_err(|_| "Invalid game manifest")?;
    Ok(doc.path(&["AppState", "InstalledDepots"])
        .into_iter().flat_map(vdf::Obj::iter).filter_map(|(id, _)| id.parse().ok()).collect())
}

fn file_ok(path: &Path, expected_size: u64, expected_sha: &[u8]) -> Result<Option<bool>, String> {
    if expected_sha.len() != 20 { return Err("Steam manifest has no file SHA-1".into()); }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    if local::is_symlink_or_reparse(&meta) || !meta.is_file() {
        return Err("Unsafe game file".into());
    }
    if meta.len() != expected_size { return Ok(Some(false)); }
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut sha = Sha1::new();
    let mut block = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut block).map_err(|error| error.to_string())?;
        if count == 0 { break; }
        sha.update(&block[..count]);
    }
    Ok(Some((expected_size == 0 && expected_sha.iter().all(|byte| *byte == 0))
        || sha.finalize().as_slice() == expected_sha))
}

pub async fn run(
    conn: &net::Connection,
    app: &model::OwnedApp,
    req: &download::InstallRequest,
    owned: &HashSet<u32>,
    cell_id: u32,
) -> Result<Report, String> {
    let installed = installed_depots(&req.library, app.app_id)?;
    let depots = download::pick_depots(app, owned, req, &installed);
    if depots.is_empty() { return Err("No content depots to verify".into()); }
    let servers = download::content_servers(conn, cell_id).await?;
    let cdn = depot::Cdn::new(servers);
    if cdn.server_count() == 0 { return Err("Steam returned no HTTPS content servers".into()); }
    cdn.rank().await;
    let dir = req.library.join("steamapps").join("common").join(&app.install_dir);
    let mut files = HashMap::new();
    for depot in depots {
        let Some((gid, _)) = depot.manifest(&req.branch) else { continue };
        let key = download::depot_key(conn, app.app_id, depot.id).await?;
        let code = download::request_code(conn, app.app_id, depot.id, gid, &req.branch).await;
        let raw = cdn.manifest(depot.id, gid, code).await.map_err(|error| error.to_string())?;
        let mut manifest = depot::Manifest::from_cdn(&raw).map_err(|error| error.to_string())?;
        manifest.decrypt_names(&key).map_err(|error| error.to_string())?;
        for file in manifest.files.into_iter().filter(|file| !file.directory && file.link.is_none()) {
            files.insert(file.name.replace('\\', "/").to_lowercase(), file);
        }
    }
    let mut report = Report::default();
    for file in files.into_values() {
        let path = depot::install::resolve_inside(&dir, &file.name).map_err(|error| error.to_string())?;
        report.checked += 1;
        match file_ok(&path, file.size, &file.sha)? {
            Some(true) => {}
            Some(false) => { report.damaged += 1; report.download_bytes += file.chunks.iter().map(|chunk| chunk.compressed as u64).sum::<u64>(); }
            None => { report.missing += 1; report.download_bytes += file.chunks.iter().map(|chunk| chunk.compressed as u64).sum::<u64>(); }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_missing_damaged_and_correct_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("file.bin");
        let digest = Sha1::digest(b"correct");
        assert_eq!(file_ok(&path, 7, &digest).unwrap(), None);
        std::fs::write(&path, b"damaged").unwrap();
        assert_eq!(file_ok(&path, 7, &digest).unwrap(), Some(false));
        std::fs::write(&path, b"correct").unwrap();
        assert_eq!(file_ok(&path, 7, &digest).unwrap(), Some(true));
        std::fs::write(&path, b"").unwrap();
        assert_eq!(file_ok(&path, 0, &[0; 20]).unwrap(), Some(true));
    }

    #[test]
    #[ignore = "read-only local depot diagnostic; set ULTRALITE_DIAG_LIBRARY and ULTRALITE_DIAG_APPID"]
    fn inspect_installed_manifest_mismatches() {
        let root = std::path::PathBuf::from(std::env::var_os("ULTRALITE_DIAG_LIBRARY").unwrap());
        let app_id: u32 = std::env::var("ULTRALITE_DIAG_APPID").unwrap().parse().unwrap();
        let doc = vdf::parse(&std::fs::read_to_string(root.join("steamapps").join(format!("appmanifest_{app_id}.acf"))).unwrap()).unwrap();
        let state = doc.obj("AppState").unwrap();
        let dir = root.join("steamapps").join("common").join(state.str("installdir").unwrap());
        let mut files = HashMap::new();
        for (depot_id, info) in state.obj("InstalledDepots").unwrap().iter() {
            let gid = info.as_obj().unwrap().str("manifest").unwrap();
            let raw = std::fs::read(root.join("depotcache").join(format!("{depot_id}_{gid}.manifest"))).unwrap();
            let manifest = depot::Manifest::parse(&raw).unwrap();
            for file in manifest.files.into_iter().filter(|file| !file.directory && file.link.is_none()) {
                files.insert(file.name.replace('\\', "/").to_lowercase(), file);
            }
        }
        let mut bad = 0;
        let mut zero = 0;
        for file in files.into_values() {
            let path = depot::install::resolve_inside(&dir, &file.name).unwrap();
            if file_ok(&path, file.size, &file.sha).unwrap() == Some(false) {
                bad += 1;
                if file.size == 0 {
                    zero += 1;
                    eprintln!("zero-size mismatch: {} sha={:02x?}", file.name, file.sha);
                }
                if bad <= 12 { eprintln!("mismatch: {} expected={} actual={:?} chunks={}", file.name, file.size, std::fs::metadata(path).map(|m| m.len()), file.chunks.len()); }
            }
        }
        eprintln!("mismatches={bad} zero_size={zero}");
    }
}
