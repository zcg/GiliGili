use image::imageops::FilterType;
use qrcode::{Color, QrCode};
use rqrr::PreparedImage;

const MAX_QR_TEXT_BYTES: usize = 4096;
const MAX_DECODE_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_DECODE_SIDE: u32 = 2048;

pub enum Size {
    Compact,
    Large,
}

pub struct Image {
    pub side: u32,
    pub rgba: Vec<u8>,
}

pub fn render(text: &str, size: Size) -> Option<Image> {
    if text.len() > MAX_QR_TEXT_BYTES {
        return None;
    }
    let code = QrCode::new(text.as_bytes()).ok()?;
    let modules = code.width();
    let padded = modules + 8;
    let scale = match size {
        Size::Compact => 140_usize.div_ceil(padded),
        Size::Large => (384 / padded).clamp(1, 6),
    };
    let side = padded * scale;
    let mut rgba = vec![255; side * side * 4];
    for y in 0..modules {
        for x in 0..modules {
            if code[(x, y)] != Color::Dark {
                continue;
            }
            for dy in 0..scale {
                let offset = (((y + 4) * scale + dy) * side + (x + 4) * scale) * 4;
                for pixel in rgba[offset..offset + scale * 4].as_chunks_mut::<4>().0 {
                    pixel[..3].fill(0);
                }
            }
        }
    }
    Some(Image { side: side as u32, rgba })
}

pub fn decode_luma(width: usize, height: usize, luma: &[u8]) -> Option<String> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    if width.checked_mul(height)? != luma.len() {
        return None;
    }
    let mut prepared = PreparedImage::prepare_from_greyscale(width, height, |x, y| luma[y * width + x]);
    for grid in prepared.detect_grids() {
        let Ok((_, content)) = grid.decode() else {
            continue;
        };
        let trimmed = content.trim();
        if !trimmed.is_empty()
            && trimmed.len() <= MAX_QR_TEXT_BYTES
            && !trimmed
                .chars()
                .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        {
            return Some(trimmed.to_owned());
        }
    }
    None
}

pub fn decode_image_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > MAX_DECODE_IMAGE_BYTES {
        return None;
    }
    let decoded = image::load_from_memory(bytes).ok()?;
    let scaled = if decoded.width() > MAX_DECODE_SIDE || decoded.height() > MAX_DECODE_SIDE {
        decoded.resize(MAX_DECODE_SIDE, MAX_DECODE_SIDE, FilterType::Triangle)
    } else {
        decoded
    };
    let gray = scaled.to_luma8();
    decode_luma(gray.width() as usize, gray.height() as usize, gray.as_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sizes_keep_the_four_module_quiet_zone_and_opaque_pixels() {
        for size in [Size::Compact, Size::Large] {
            let text = "https://example.com/video/av123?p=2&t=61.23";
            let image = render(text, size).unwrap();
            let side = image.side as usize;
            let modules = QrCode::new(text).unwrap().width();
            let quiet = side / (modules + 8) * 4;
            assert!((140..=384).contains(&side));
            for (index, pixel) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
                let x = index % side;
                let y = index / side;
                assert_eq!(pixel[3], 255);
                if x < quiet || x >= side - quiet || y < quiet || y >= side - quiet {
                    assert_eq!(*pixel, [255; 4]);
                } else if (x == quiet || x == side - quiet - 1) && y == quiet {
                    assert_eq!(*pixel, [0, 0, 0, 255]);
                }
            }
        }
    }

    #[test]
    fn decode_round_trips_rendered_qr_from_luma_and_png_bytes() {
        let text = "https://passport.bilibili.com/x/passport-tv-login/h5/qrcode/auth?auth_code=ed65a6268d0930a9682c9b4c2d61dbd1&mobi_app=android_hd";
        for size in [Size::Compact, Size::Large] {
            let rendered = render(text, size).unwrap();
            let luma: Vec<u8> = rendered.rgba.as_chunks::<4>().0.iter().map(|pixel| pixel[0]).collect();
            assert_eq!(
                decode_luma(rendered.side as usize, rendered.side as usize, &luma).as_deref(),
                Some(text)
            );
            let mut png = std::io::Cursor::new(Vec::new());
            let rgba = image::RgbaImage::from_raw(rendered.side, rendered.side, rendered.rgba).unwrap();
            rgba.write_to(&mut png, image::ImageFormat::Png).unwrap();
            assert_eq!(decode_image_bytes(png.get_ref()).as_deref(), Some(text));
        }
    }
}
