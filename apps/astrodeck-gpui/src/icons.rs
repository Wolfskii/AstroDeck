//! Bounded background loading for images declared in user-installed plugins.
use base64::{engine::general_purpose::STANDARD, Engine};
use gpui::RenderImage;
use std::{io::Read, sync::Arc, time::Duration};

const MAX_BYTES: usize = 4_000_000;

pub fn load(source: &str) -> Option<Arc<RenderImage>> {
    let (bytes, svg) = if let Some(data) = source.strip_prefix("data:") {
        let (metadata, encoded) = data.split_once(',')?;
        if !metadata.to_ascii_lowercase().ends_with(";base64")
            || encoded.len() > MAX_BYTES * 4 / 3 + 8
        {
            return None;
        }
        let bytes = STANDARD.decode(encoded).ok()?;
        (
            bytes,
            metadata.to_ascii_lowercase().starts_with("image/svg+xml"),
        )
    } else if source.starts_with("https://") || source.starts_with("http://") {
        let response = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()
            .ok()?
            .get(source)
            .send()
            .ok()?
            .error_for_status()
            .ok()?;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_BYTES as u64)
        {
            return None;
        }
        let svg = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().starts_with("image/svg+xml"));
        let mut bytes = Vec::new();
        response
            .take((MAX_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes, svg)
    } else {
        return None;
    };
    if bytes.len() > MAX_BYTES {
        return None;
    }
    if svg {
        decode_svg(&bytes)
    } else {
        crate::media::decode_image(&bytes, Some(128))
    }
}

fn decode_svg(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = (128.0 / size.width()).min(128.0 / size.height());
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let width = (size.width() * scale).ceil().clamp(1.0, 128.0) as u32;
    let height = (size.height() * scale).ceil().clamp(1.0, 128.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let mut data = pixmap.take();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 / alpha).min(255)) as u8;
            }
        }
    }
    let image = image::RgbaImage::from_raw(width, height, data)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}

pub fn load_svg(svg: &str) -> Option<Arc<RenderImage>> {
    decode_svg(svg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_svg_data_and_rejects_bad_inputs() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
        let source = format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg));
        let image = load(&source).unwrap();
        assert_eq!(&image.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
        assert!(load("data:image/png;base64,invalid!").is_none());
        assert!(load("file:///private/file.png").is_none());
    }

    #[test]
    fn renders_raster_data_url() {
        let pixel = image::RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixel)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let source = format!("data:image/png;base64,{}", STANDARD.encode(bytes.get_ref()));
        assert_eq!(
            load(&source).unwrap().as_bytes(0).unwrap(),
            &[30, 20, 10, 255]
        );
    }

    #[test]
    fn large_raster_icons_are_downscaled() {
        let pixel = image::RgbaImage::from_pixel(256, 256, image::Rgba([10, 20, 30, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixel)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let source = format!("data:image/png;base64,{}", STANDARD.encode(bytes.get_ref()));
        assert_eq!(
            load(&source).unwrap().as_bytes(0).unwrap().len(),
            128 * 128 * 4
        );
    }
}
