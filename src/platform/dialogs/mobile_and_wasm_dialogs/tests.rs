use super::*;

use crate::platform::{MessageDialogButtons, MessageDialogLevel};

static ANDROID_DIALOG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct MockDialogHandler;

impl PlatformDialogHandler for MockDialogHandler {
    fn show_message(&self, dialog: &NativeMessageDialog) -> Option<bool> {
        Some(
            dialog.title() == Some("Confirm")
                && dialog.message() == "Proceed?"
                && dialog.level() == MessageDialogLevel::Warning
                && dialog.buttons() == MessageDialogButtons::OkCancel,
        )
    }

    fn pick_file(&self, dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        Some(Ok(Some(
            dialog
                .directory()
                .unwrap_or_else(|| std::path::Path::new("/mock"))
                .join("picked.txt"),
        )))
    }

    fn pick_files(&self, _dialog: &NativeFileDialog) -> Option<Result<Vec<PathBuf>, String>> {
        Some(Ok(vec![
            PathBuf::from("/mock/a.png"),
            PathBuf::from("/mock/b.png"),
        ]))
    }

    fn pick_folder(&self, _dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        Some(Ok(Some(PathBuf::from("/mock/folder"))))
    }

    fn save_file(&self, dialog: &NativeFileDialog) -> Option<Result<Option<PathBuf>, String>> {
        Some(Ok(Some(PathBuf::from(
            dialog.file_name().unwrap_or("untitled.txt"),
        ))))
    }
}

#[test]
fn platform_dialog_handler_overrides_message_and_file_dialogs() {
    set_platform_dialog_handler(Arc::new(MockDialogHandler));
    let msg = NativeMessageDialog::new("Proceed?")
        .set_title("Confirm")
        .set_level(MessageDialogLevel::Warning)
        .set_buttons(MessageDialogButtons::OkCancel);
    assert!(msg.show());

    let file = NativeFileDialog::new()
        .set_directory("/workspace")
        .pick_file_result()
        .unwrap();
    assert_eq!(file, Some(PathBuf::from("/workspace/picked.txt")));

    let files = NativeFileDialog::new().pick_files_result().unwrap();
    assert_eq!(
        files,
        vec![PathBuf::from("/mock/a.png"), PathBuf::from("/mock/b.png")]
    );

    let folder = NativeFileDialog::new().pick_folder_result().unwrap();
    assert_eq!(folder, Some(PathBuf::from("/mock/folder")));

    let saved = NativeFileDialog::new()
        .set_file_name("export.json")
        .save_file_result()
        .unwrap();
    assert_eq!(saved, Some(PathBuf::from("export.json")));

    assert_eq!(
        NativeFileDialog::new()
            .set_directory("/workspace")
            .pick_file(),
        Some(PathBuf::from("/workspace/picked.txt"))
    );
    assert_eq!(
        NativeFileDialog::new().pick_files(),
        vec![PathBuf::from("/mock/a.png"), PathBuf::from("/mock/b.png")]
    );
    assert_eq!(
        NativeFileDialog::new().pick_folder(),
        Some(PathBuf::from("/mock/folder"))
    );
    assert_eq!(
        NativeFileDialog::new()
            .set_file_name("export.json")
            .save_file(),
        Some(PathBuf::from("export.json"))
    );

    clear_platform_dialog_handler();
}

#[test]
fn wasm_helpers_format_message_accept_and_relative_root() {
    assert_eq!(
        format_wasm_message(Some("Alert"), "Saved!"),
        "Alert\n\nSaved!"
    );
    assert_eq!(format_wasm_message(Some("  "), "Saved!"), "Saved!");
    assert_eq!(format_wasm_message(None, "Saved!"), "Saved!");

    let filters = vec![
        FileDialogFilter::new("Images", &["png", ".jpg"]),
        FileDialogFilter::new("Docs", &["pdf"]),
    ];
    assert_eq!(
        wasm_accept_attribute(&filters).as_deref(),
        Some(".png,.jpg,.pdf")
    );
    assert_eq!(wasm_accept_attribute(&[]), None);

    assert_eq!(
        wasm_webkit_relative_root("photos/2026/a.png").as_deref(),
        Some("photos")
    );
    assert_eq!(wasm_webkit_relative_root("/leading"), None);
}

#[test]
fn android_mime_and_activity_result_roundtrip() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let img_filters = vec![FileDialogFilter::new("Images", &["png", "webp"])];
    assert_eq!(android_mime_type_for_filters(&img_filters), "image/*");
    let mixed = vec![
        FileDialogFilter::new("Images", &["png"]),
        FileDialogFilter::new("Docs", &["pdf"]),
    ];
    assert_eq!(android_mime_type_for_filters(&mixed), "*/*");
    assert_eq!(android_mime_type_for_filters(&[]), "*/*");

    let code1 = allocate_android_request_code();
    let slot1 = register_pending_android_dialog(code1);
    assert!(complete_android_file_dialog(
        code1,
        vec![PathBuf::from("content://doc/1")]
    ));
    assert_eq!(
        *slot1.0.lock().unwrap(),
        Some(DialogOutcome::Picked(PathBuf::from("content://doc/1")))
    );
    assert!(!complete_android_file_dialog(code1, vec![]));

    let code2 = allocate_android_request_code();
    let slot2 = register_pending_android_dialog(code2);
    assert!(cancel_android_file_dialog(code2));
    assert_eq!(*slot2.0.lock().unwrap(), Some(DialogOutcome::Cancelled));

    let code3 = allocate_android_request_code();
    let slot3 = register_pending_android_dialog(code3);
    assert!(fail_android_file_dialog(code3, "permission denied"));
    assert_eq!(
        *slot3.0.lock().unwrap(),
        Some(DialogOutcome::Error("permission denied".to_owned()))
    );
}

#[test]
fn android_mime_spec_preserves_exact_types() {
    assert_eq!(
        android_mime_spec_for_filters(&[FileDialogFilter::new("PNG", &["png"])]),
        ("image/png", vec![])
    );
    assert_eq!(
        android_mime_spec_for_filters(&[FileDialogFilter::new("JSON", &[".JSON"])]),
        ("application/json", vec![])
    );
    assert_eq!(
        android_mime_spec_for_filters(&[FileDialogFilter::new("Images", &["png", "jpg", "png"])]),
        ("image/*", vec!["image/png", "image/jpeg"])
    );
    assert_eq!(
        android_mime_spec_for_filters(&[
            FileDialogFilter::new("Images", &["png"]),
            FileDialogFilter::new("Docs", &["pdf"]),
        ]),
        ("*/*", vec!["image/png", "application/pdf"])
    );
    assert_eq!(
        android_mime_spec_for_filters(&[FileDialogFilter::new("Custom", &["xyz"])]),
        ("*/*", vec![])
    );
    assert_eq!(android_mime_spec_for_filters(&[]), ("*/*", vec![]));
}

#[test]
fn cancel_all_android_dialogs_wakes_and_clears_pending() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let c1 = allocate_android_request_code();
    let c2 = allocate_android_request_code();
    let s1 = register_pending_android_dialog(c1);
    let s2 = register_pending_android_dialog(c2);
    assert!(cancel_all_android_file_dialogs() >= 2);
    assert_eq!(*s1.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
    assert_eq!(*s2.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
    assert!(!complete_android_file_dialog(
        c1,
        vec![PathBuf::from("content://late")]
    ));
    assert!(!complete_android_file_dialog(
        c2,
        vec![PathBuf::from("content://late")]
    ));
}

#[test]
fn android_request_codes_stay_in_16_bit_range() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for _ in 0..70_000 {
        let code = allocate_android_request_code();
        assert!(
            (1..=0xFFFF).contains(&code),
            "request code {code} must fit Android's 16-bit Activity requestCode"
        );
    }
}

#[test]
fn android_dialog_wait_returns_none_when_the_host_never_responds() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let code = allocate_android_request_code();
    let slot = register_pending_android_dialog(code);
    let outcome =
        wait_for_android_dialog(&slot, std::time::Duration::from_millis(20)).expect("no poison");
    assert_eq!(outcome, None);
    assert!(PENDING_ANDROID_DIALOGS.lock().unwrap().contains_key(&code));
    PENDING_ANDROID_DIALOGS.lock().unwrap().remove(&code);
    assert!(!PENDING_ANDROID_DIALOGS.lock().unwrap().contains_key(&code));
}

#[test]
fn android_dialog_wait_wakes_when_activity_result_arrives() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let code = allocate_android_request_code();
    let slot = register_pending_android_dialog(code);
    let responder = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert!(complete_android_file_dialog(
            code,
            vec![PathBuf::from("content://doc/wake")]
        ));
    });
    let outcome =
        wait_for_android_dialog(&slot, std::time::Duration::from_secs(5)).expect("wait succeeds");
    responder.join().expect("responder joins");
    assert_eq!(
        outcome,
        Some(DialogOutcome::Picked(PathBuf::from("content://doc/wake")))
    );
}

#[test]
fn android_dialog_rejects_main_thread_callers() {
    assert!(require_background_dialog_thread(false).is_ok());
    let error = require_background_dialog_thread(true).unwrap_err();
    assert!(error.contains("background thread"));
    assert!(error.contains("deadlock"));
}

#[test]
fn cancel_all_android_dialogs_wakes_waiters_from_another_thread() {
    let _guard = ANDROID_DIALOG_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let code = allocate_android_request_code();
    let slot = register_pending_android_dialog(code);
    let count = std::thread::spawn(cancel_all_android_file_dialogs)
        .join()
        .expect("canceller thread joins");
    assert!(count >= 1);
    assert_eq!(*slot.0.lock().unwrap(), Some(DialogOutcome::Cancelled));
    assert!(!complete_android_file_dialog(
        code,
        vec![PathBuf::from("content://late")]
    ));
}
