use super::*;

#[test]
fn android_clipboard_requires_a_prepared_looper() {
    assert!(require_android_clipboard_looper(true).is_ok());
    let error = require_android_clipboard_looper(false).unwrap_err();
    assert!(error.contains("Looper"));
    assert!(error.contains("Android main thread"));
}

#[test]
fn clipboard_image_dimensions_and_bytes_must_agree() {
    assert!(validate_clipboard_image(&ClipboardImage::new(2, 2, vec![0; 16])).is_ok());
    assert!(validate_clipboard_image(&ClipboardImage::new(2, 2, vec![0; 15])).is_err());
    assert!(validate_clipboard_image(&ClipboardImage::new(0, 0, Vec::new())).is_err());
    assert!(validate_clipboard_image(&ClipboardImage::new(usize::MAX, 2, vec![0; 8])).is_err());
}

#[test]
fn clipboard_byte_caps_reject_oversized_payloads() {
    assert!(
        validate_clipboard_byte_len("HTML", MAX_CLIPBOARD_HTML_BYTES, MAX_CLIPBOARD_HTML_BYTES)
            .is_ok()
    );
    assert!(
        validate_clipboard_byte_len(
            "HTML",
            MAX_CLIPBOARD_HTML_BYTES + 1,
            MAX_CLIPBOARD_HTML_BYTES
        )
        .is_err()
    );
    assert!(
        validate_clipboard_byte_len(
            "image",
            MAX_CLIPBOARD_IMAGE_BYTES,
            MAX_CLIPBOARD_IMAGE_BYTES
        )
        .is_ok()
    );
    assert!(
        validate_clipboard_byte_len(
            "image",
            MAX_CLIPBOARD_IMAGE_BYTES + 1,
            MAX_CLIPBOARD_IMAGE_BYTES
        )
        .is_err()
    );
}

#[test]
fn clipboard_png_decode_bounds_dimensions_and_returns_rgba() {
    let mut png = Vec::new();
    let frame = image::RgbaImage::from_raw(2, 2, vec![255; 16]).expect("2x2 frame");
    image::DynamicImage::from(frame)
        .write_with_encoder(image::codecs::png::PngEncoder::new(std::io::Cursor::new(
            &mut png,
        )))
        .expect("encode png");
    let decoded = decode_clipboard_png(&png).expect("decode clipboard png");
    assert_eq!((decoded.width, decoded.height), (2, 2));
    assert_eq!(decoded.rgba, vec![255; 16]);

    let oversized = png_header(crate::image::MAX_DIMENSION + 1, 1);
    assert!(decode_clipboard_png(&oversized).is_err());
    let empty = png_header(0, 1);
    assert!(decode_clipboard_png(&empty).is_err());
}

fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = Vec::new();
    chunk.extend_from_slice(b"IHDR");
    chunk.extend_from_slice(&width.to_be_bytes());
    chunk.extend_from_slice(&height.to_be_bytes());
    chunk.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(&chunk);
    bytes.extend_from_slice(&crc32(&chunk).to_be_bytes());
    bytes
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}
