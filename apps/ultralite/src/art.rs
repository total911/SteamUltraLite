use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use eframe::egui::ColorImage;
use tokio::sync::watch;

const MAX_JPEG_BYTES: u64 = 5 * 1024 * 1024;
const CACHE_BYTES: u64 = 16 * 1024 * 1024;

fn cache_dir() -> PathBuf { crate::store::config_dir().join("capsules") }

pub fn capsule(id: u32, mut cancel: watch::Receiver<bool>) -> Option<ColorImage> {
    if *cancel.borrow() { return None; }
    let dir = cache_dir();
    let path = dir.join(format!("{id}.jpg"));
    if std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir() && !local::is_symlink_or_reparse(&meta))
        && let Ok(meta) = std::fs::symlink_metadata(&path)
        && meta.is_file() && !local::is_symlink_or_reparse(&meta) && meta.len() <= MAX_JPEG_BYTES
        && let Ok(bytes) = std::fs::read(&path)
        && let Some(image) = decode_jpeg(&bytes)
    {
        return Some(image);
    }
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    runtime.block_on(fetch(id, &path, &mut cancel))
}

async fn fetch(id: u32, path: &Path, cancel: &mut watch::Receiver<bool>) -> Option<ColorImage> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build().ok()?;
    'candidate: for url in [
        model::art::capsule(id),
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/capsule_616x353.jpg"),
        model::art::header(id),
    ] {
        let Ok(mut response) = (tokio::select! {
            result = client.get(url).send() => result,
            _ = cancel.changed() => return None,
        }) else { continue };
        if !response.status().is_success() || response.content_length().is_some_and(|size| size > MAX_JPEG_BYTES) {
            continue;
        }
        let mut bytes = Vec::new();
        loop {
            match tokio::select! {
                result = response.chunk() => result,
                _ = cancel.changed() => return None,
            } {
                Ok(Some(chunk)) if bytes.len() as u64 + chunk.len() as u64 <= MAX_JPEG_BYTES => bytes.extend_from_slice(&chunk),
                Ok(None) => break,
                _ => continue 'candidate,
            }
        }
        if let Some(image) = decode_jpeg(&bytes) {
            if !*cancel.borrow() && crate::store::write_private(path, &bytes).is_ok() {
                prune_cache(&cache_dir());
            }
            return Some(image);
        }
    }
    None
}

fn decode_jpeg(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.resize(320, 480, image::imageops::FilterType::Triangle).to_rgba8();
    let (width, height) = image.dimensions();
    Some(ColorImage::from_rgba_unmultiplied([width as usize, height as usize], image.as_raw()))
}

fn prune_cache(dir: &Path) {
    if !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir() && !local::is_symlink_or_reparse(&meta)) { return; }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files = entries.filter_map(Result::ok).filter_map(|entry| {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "jpg") { return None; }
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || local::is_symlink_or_reparse(&meta) { return None; }
        Some((path, meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
    }).collect::<Vec<_>>();
    files.sort_by_key(|item| std::cmp::Reverse(item.2));
    let mut used = 0;
    for (path, size, _) in files {
        used += size;
        if used > CACHE_BYTES { let _ = std::fs::remove_file(path); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_jpeg_and_large_dimensions() {
        assert!(decode_jpeg(b"not a jpeg").is_none());
        let too_large = image::RgbImage::new(2049, 1);
        let mut bytes = Vec::new();
        too_large.write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut bytes)).unwrap();
        assert!(decode_jpeg(&bytes).is_none());
        let normal = image::RgbImage::new(616, 353);
        bytes.clear();
        normal.write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut bytes)).unwrap();
        let decoded = decode_jpeg(&bytes).unwrap();
        assert!(decoded.size[0] <= 320 && decoded.size[1] <= 480);
    }

    #[test]
    fn capsule_cache_stays_below_its_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        for id in 0..3 {
            let file = std::fs::File::create(dir.path().join(format!("{id}.jpg"))).unwrap();
            file.set_len(8 * 1024 * 1024).unwrap();
        }
        prune_cache(dir.path());
        let used: u64 = std::fs::read_dir(dir.path()).unwrap()
            .map(|entry| entry.unwrap().metadata().unwrap().len()).sum();
        assert!(used <= CACHE_BYTES);
    }

    #[test]
    fn cancelled_capsule_does_not_start_a_request() {
        let (cancel, receiver) = watch::channel(false);
        cancel.send(true).unwrap();
        assert!(capsule(610670, receiver).is_none());
    }

    #[test]
    #[ignore = "requires Steam CDN"]
    fn fetches_public_capsule_with_store_fallback() {
        let (_sender, cancel) = watch::channel(false);
        assert!(capsule(610670, cancel).is_some());
    }
}
