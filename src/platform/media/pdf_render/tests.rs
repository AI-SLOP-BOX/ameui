use super::*;

#[test]
fn noop_pdf_backend_returns_unsupported() {
    let backend = NoopPdfRenderBackend;
    assert_eq!(backend.page_count(), Err(PdfRenderError::Unsupported));
    assert_eq!(backend.page_size(0), Err(PdfRenderError::Unsupported));
    assert_eq!(
        backend.render_page(0, 1.0),
        Err(PdfRenderError::Unsupported)
    );
}

#[test]
fn validates_page_size_and_raster_buffer() {
    let letter = PdfPageSize {
        width_pt: 612.0,
        height_pt: 792.0,
    };
    assert!(letter.is_valid());
    assert!(letter.aspect_ratio().unwrap() > 0.7);
    assert!(
        !PdfPageSize {
            width_pt: f32::NAN,
            height_pt: 792.0,
        }
        .is_valid()
    );

    let page = PdfRasterPage {
        width_px: 2,
        height_px: 3,
        rgba: vec![0; 24],
    };
    assert_eq!(page.expected_byte_len(), Some(24));
    assert!(page.is_buffer_valid());

    let short = PdfRasterPage {
        width_px: 2,
        height_px: 3,
        rgba: vec![0; 12],
    };
    assert!(!short.is_buffer_valid());
}

fn minimal_pdf() -> Vec<u8> {
    let objects = [
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << >> >>\nendobj\n",
        "4 0 obj\n<< /Length 0 >>\nstream\n\nendstream\nendobj\n",
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for obj in objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for off in offsets {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    pdf
}

#[test]
fn parses_pdfinfo_output_and_enforces_limits() {
    assert_eq!(parse_pdfinfo_page_count("Pages:           3\n"), Some(3));
    assert_eq!(parse_pdfinfo_page_count("Title: x"), None);
    let size = parse_pdfinfo_page_size("Page    1 size: 612 x 792 pts (letter)\n").unwrap();
    assert_eq!(
        size,
        PdfPageSize {
            width_pt: 612.0,
            height_pt: 792.0
        }
    );
    let limits = PdfRenderLimits::default();
    assert_eq!(limits.check_raster_size(10, 10).unwrap(), 400);
    assert!(limits.check_raster_size(0, 10).is_err());
    let small = PdfRenderLimits {
        max_memory_bytes: 100,
        ..limits
    };
    assert!(small.check_raster_size(10, 10).is_err());
    assert!(
        raster_dimensions(
            PdfPageSize {
                width_pt: 200.0,
                height_pt: 100.0
            },
            f32::NAN,
            &limits
        )
        .is_err()
    );
    assert_eq!(
        raster_dimensions(
            PdfPageSize {
                width_pt: 200.0,
                height_pt: 100.0
            },
            2.0,
            &limits
        )
        .unwrap(),
        (400, 200)
    );
}

#[test]
fn open_file_reads_only_five_byte_header() {
    let dir =
        std::env::temp_dir().join(format!("ameui-pdf-header-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let valid = dir.join("valid.pdf");
    std::fs::write(&valid, minimal_pdf()).unwrap();
    let backend =
        NativePdfRenderBackend::open_file_with_limits(&valid, PdfRenderLimits::default())
            .unwrap();
    assert_eq!(backend.path, valid);
    assert!(!backend.owned_temp);

    for (name, bytes) in [
        ("corrupt.pdf", b"%PDX-1.4".as_slice()),
        ("short.pdf", b"PDF".as_slice()),
        ("empty.pdf", b"".as_slice()),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert!(
            NativePdfRenderBackend::open_file_with_limits(&path, PdfRenderLimits::default())
                .is_err()
        );
    }

    let sparse = dir.join("sparse.pdf");
    let mut file = std::fs::File::create(&sparse).unwrap();
    file.write_all(b"%PDF-1.7\n").unwrap();
    file.set_len(16 * 1024 * 1024).unwrap();
    drop(file);
    assert!(
        NativePdfRenderBackend::open_file_with_limits(&sparse, PdfRenderLimits::default())
            .is_ok()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn open_bytes_stages_private_temp_pdf_and_cleans_up() {
    use std::os::unix::fs::PermissionsExt;

    let bytes = minimal_pdf();
    let backend = NativePdfRenderBackend::open_bytes(&bytes).unwrap();
    assert!(backend.owned_temp);
    let path = backend.path.clone();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    drop(backend);
    assert!(!path.exists());
}

fn png_crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::new();
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    let mut crc_input = kind.to_vec();
    crc_input.extend_from_slice(data);
    chunk.extend_from_slice(&png_crc32(&crc_input).to_be_bytes());
    chunk
}

fn oversized_png_header(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &[]));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

#[test]
fn rejects_oversized_raster_dimensions_before_decoding_pixels() {
    let dir = create_private_temp_dir(&std::env::temp_dir(), "ameui-pdf-dims-test-").unwrap();
    let png = dir.join("oversized.png");
    std::fs::write(&png, oversized_png_header(20_000, 20_000)).unwrap();
    let limits = PdfRenderLimits::default();
    let err = decode_raster_png(&png, &limits).unwrap_err();
    let PdfRenderError::Backend(message) = err else {
        panic!("expected backend limit error");
    };
    assert!(
        message.contains("exceed limits"),
        "unexpected error: {message}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn temp_dir_guard_removes_rendered_artifacts() {
    use std::os::unix::fs::PermissionsExt;

    let dir = create_private_temp_dir(&std::env::temp_dir(), "ameui-pdf-guard-test-").unwrap();
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    std::fs::write(dir.join("page.png"), b"png").unwrap();
    {
        let _guard = TempDirGuard(dir.clone());
    }
    assert!(!dir.exists());
}

#[test]
fn cli_args_place_option_terminator_before_positional_paths() {
    let pdf = std::path::Path::new("-secret.pdf");
    let args = pdfinfo_args(
        pdf,
        &[
            "-f".to_string(),
            "1".to_string(),
            "-l".to_string(),
            "1".to_string(),
        ],
    );
    let terminator = args.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(terminator, 4);
    assert_eq!(args[terminator + 1], std::ffi::OsStr::new("-secret.pdf"));

    let args = pdftoppm_args(pdf, std::path::Path::new("-secret-prefix"), 1, 100, 200);
    let terminator = args.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(args[terminator + 1], std::ffi::OsStr::new("-secret.pdf"));
    assert_eq!(args[terminator + 2], std::ffi::OsStr::new("-secret-prefix"));
}

#[test]
fn rejects_corrupt_pdf_and_renders_single_page_when_poppler_exists() {
    assert!(NativePdfRenderBackend::open_bytes(b"not a pdf").is_err());
    let truncated = NativePdfRenderBackend::open_bytes(b"%PDF-1.4 truncated");
    assert!(truncated.and_then(|backend| backend.page_count()).is_err());

    let Ok(backend) = NativePdfRenderBackend::open_bytes(&minimal_pdf()) else {
        return;
    };
    let Ok(count) = backend.page_count() else {
        // Poppler is not installed; the limit/validation tests still ran.
        return;
    };
    assert_eq!(count, 1);
    let size = backend.page_size(0).unwrap();
    assert!((size.width_pt - 200.0).abs() < 0.01);
    assert!((size.height_pt - 100.0).abs() < 0.01);
    assert_eq!(backend.page_size(1), Err(PdfRenderError::PageOutOfRange));
    let raster = backend.render_page(0, 1.0).unwrap();
    assert_eq!((raster.width_px, raster.height_px), (200, 100));
    assert!(raster.is_buffer_valid());
    assert_eq!(raster.rgba.len(), 200 * 100 * 4);
    assert!(
        raster
            .rgba
            .chunks_exact(4)
            .any(|px| px[0] > 200 && px[1] > 200)
    );
    assert!(backend.render_page(0, 0.0).is_err());
    assert!(backend.render_page(1, 1.0).is_err());

    let limited = NativePdfRenderBackend::open_bytes_with_limits(
        &minimal_pdf(),
        PdfRenderLimits {
            max_memory_bytes: 16,
            ..PdfRenderLimits::default()
        },
    )
    .unwrap();
    assert!(limited.render_page(0, 1.0).is_err());

    let page_limited = NativePdfRenderBackend::open_bytes_with_limits(
        &minimal_pdf(),
        PdfRenderLimits {
            max_pages: 0,
            ..PdfRenderLimits::default()
        },
    )
    .unwrap();
    assert!(page_limited.page_count().is_err());
}

#[test]
fn missing_tool_maps_to_unsupported() {
    let missing = super::super::cli_runner::CliError::Missing {
        program: "pdfinfo".into(),
    };
    assert_eq!(
        pdf_spawn_error("pdfinfo", missing),
        PdfRenderError::Unsupported
    );
    let launch = super::super::cli_runner::CliError::Launch {
        program: "pdftoppm".into(),
        message: "boom".into(),
    };
    assert!(matches!(
        pdf_spawn_error("pdftoppm", launch),
        PdfRenderError::Backend(_)
    ));
}
