/// Writes a picked iOS media payload to a unique private temporary file.
#[cfg(any(target_os = "ios", test))]
pub(crate) fn stage_picked_media_file(
    bytes: &[u8],
    extension: &str,
) -> std::io::Result<std::path::PathBuf> {
    use std::io::Write;
    let (path, mut file) = crate::atomic_file::create_private_temp_file(
        &std::env::temp_dir(),
        "ameui_pick_",
        &format!(".{extension}"),
    )?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    struct StubPicker;
    impl MediaPickerBackend for StubPicker {
        fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
            Ok(vec!["content://media/1".into()])
        }
    }
    #[test]
    fn validates_and_picks_media() {
        let bad = MediaPickerRequest {
            source: MediaPickerSource::Camera,
            multiple: true,
            mime_types: vec!["image/*".into()],
        };
        assert!(pick_media_with(&bad, &StubPicker).is_err());

        let blank_mime = MediaPickerRequest {
            source: MediaPickerSource::Photos,
            multiple: false,
            mime_types: vec!["  ".into()],
        };
        assert!(validate_media_picker_request(&blank_mime).is_err());

        let ok = MediaPickerRequest::photos(true);
        assert_eq!(pick_media_with(&ok, &StubPicker).unwrap().len(), 1);
        assert!(validate_media_picker_request(&MediaPickerRequest::camera()).is_ok());

        struct EmptyOrDenied(bool);
        impl MediaPickerBackend for EmptyOrDenied {
            fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
                if self.0 {
                    Err("permission denied".to_string())
                } else {
                    Ok(Vec::new())
                }
            }
        }
        let cancelled = pick_media_with(&ok, &EmptyOrDenied(false)).unwrap();
        assert!(selection_was_cancelled(&cancelled));
        assert!(pick_media_with(&ok, &EmptyOrDenied(true)).is_err());
        assert!(selection_was_cancelled(&[]));

        assert!(classify_media_picker_failure("", 1).is_empty());
        assert!(
            classify_media_picker_failure("not authorized to read", 1)
                .contains("permission denied")
        );
        assert!(classify_media_picker_failure("boom", 2).contains("boom"));
    }

    #[test]
    fn builds_native_media_picker_commands() {
        let req = MediaPickerRequest::photos(true);
        let mac = macos_media_picker_script(&req).unwrap();
        assert!(mac.contains("with multiple selections allowed"));
        let win = windows_media_picker_script(&req).unwrap();
        assert!(win.contains("$d.Multiselect = $true"));
        assert!(win.contains("*.png"));
        let linux = linux_media_picker_args(&req).unwrap();
        assert!(linux.contains(&"--multiple".to_string()));
        assert!(linux.iter().any(|a| a.contains("--file-filter")));

        let single = MediaPickerRequest::photos(false);
        assert!(
            !windows_media_picker_script(&single)
                .unwrap()
                .contains("$true")
        );
        assert!(
            !linux_media_picker_args(&single)
                .unwrap()
                .contains(&"--multiple".to_string())
        );
        assert!(
            macos_media_picker_script(&MediaPickerRequest::camera())
                .unwrap_err()
                .contains("camera")
        );
        assert!(
            extensions_for_mime_types(&["application/pdf".into()]).contains(&"pdf".to_string())
        );
    }

    #[test]
    fn stages_picked_media_privately_with_unique_names() {
        let first = stage_picked_media_file(b"media-a", "png").unwrap();
        let second = stage_picked_media_file(b"media-b", "png").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"media-a");
        assert_eq!(std::fs::read(&second).unwrap(), b"media-b");
        let name = first.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with("ameui_pick_"));
        assert!(name.ends_with(".png"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
    }

    #[test]
    fn mobile_picker_helpers_map_platform_values() {
        use crate::platform::media_picker::{
            PickerFilterKind, android_picker_action, android_picker_selection_limit,
            ios_extension_for_type_identifier, phpicker_filter_kind,
        };
        assert_eq!(
            phpicker_filter_kind(&["image/*".to_string()]),
            PickerFilterKind::Images
        );
        assert_eq!(
            phpicker_filter_kind(&["image/*".to_string(), "video/*".to_string()]),
            PickerFilterKind::Both
        );
        assert_eq!(
            phpicker_filter_kind(&["*/*".to_string()]),
            PickerFilterKind::None
        );
        assert_eq!(ios_extension_for_type_identifier("public.jpeg"), "jpg");
        assert_eq!(ios_extension_for_type_identifier("public.mpeg-4"), "mp4");
        assert_eq!(
            android_picker_action(33),
            "android.provider.action.PICK_IMAGES"
        );
        assert_eq!(
            android_picker_action(32),
            "android.intent.action.GET_CONTENT"
        );
        assert_eq!(android_picker_selection_limit(true), 100);
        assert_eq!(android_picker_selection_limit(false), 1);
        assert_eq!(android_picker_chunk_len(8192, 8192), Ok(8192));
        assert!(android_picker_chunk_len(8193, 8192).is_err());
        assert!(android_picker_chunk_len(-1, 8192).is_err());
        assert!(!android_picker_transfer_exceeds_limit(10, 5, 15));
        assert!(android_picker_transfer_exceeds_limit(10, 6, 15));
        assert_eq!(MAX_ANDROID_PICKER_TRANSFER_BYTES, 64 * 1024 * 1024);
    }
}
