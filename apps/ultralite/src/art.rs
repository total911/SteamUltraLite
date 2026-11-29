use std::io::Cursor;
use std::time::Duration;

use eframe::egui::ColorImage;

const MAX_JPEG_BYTES: u64 = 5 * 1024 * 1024;

pub fn capsule(id: u32) -> Option<ColorImage> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    runtime.block_on(fetch(id))
}

async fn fetch(id: u32) -> Option<ColorImage> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build().ok()?;
    'candidate: for url in [
        model::art::capsule(id),
        format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/capsule_616x353.jpg"),
        model::art::header(id),
    ] {
        let Ok(mut response) = client.get(url).send().await else { continue };
        if !response.status().is_success() || response.content_length().is_some_and(|size| size > MAX_JPEG_BYTES) {
            continue;
        }
        let mut bytes = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if bytes.len() as u64 + chunk.len() as u64 <= MAX_JPEG_BYTES => bytes.extend_from_slice(&chunk),
                Ok(None) => break,
                _ => continue 'candidate,
            }
        }
        if let Some(image) = decode_jpeg(bytes) { return Some(image); }
    }
    None
}

fn decode_jpeg(bytes: Vec<u8>) -> Option<ColorImage> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(ColorImage::from_rgba_unmultiplied([width as usize, height as usize], image.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_jpeg_and_large_dimensions() {
        assert!(decode_jpeg(b"not a jpeg".to_vec()).is_none());
        let too_large = image::RgbImage::new(2049, 1);
        let mut bytes = Vec::new();
        too_large.write_with_encoder(image::codecs::jpeg::JpegEncoder::new(&mut bytes)).unwrap();
        assert!(decode_jpeg(bytes).is_none());
    }

    #[test]
    #[ignore = "requires Steam CDN"]
    fn fetches_public_capsule_with_store_fallback() {
        assert!(capsule(610670).is_some());
    }
}
