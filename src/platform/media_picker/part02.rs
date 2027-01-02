#[cfg(target_os = "ios")]
pub(crate) mod ios_backend {
    use super::super::{
        MediaPickerRequest, PickerFilterKind, ios_extension_for_type_identifier,
        phpicker_filter_kind,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol};
    use objc2::{
        ClassType, DeclaredClass, ProtocolType, declare_class, extern_protocol, msg_send,
        mutability,
    };
    use objc2_foundation::{MainThreadMarker, NSString};
    use objc2_ui_kit::UIApplication;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::time::Duration;

    #[link(name = "PhotosUI", kind = "framework")]
    unsafe extern "C" {}

    unsafe extern "C" {
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn dispatch_get_main_queue() -> *mut c_void;
    }

    static PENDING: Mutex<Option<SyncSender<Result<Vec<String>, String>>>> = Mutex::new(None);
    static COLLECTOR: Mutex<Option<Collector>> = Mutex::new(None);
    static DELEGATE: Mutex<Option<usize>> = Mutex::new(None);

    struct Collector {
        sender: SyncSender<Result<Vec<String>, String>>,
        pending: usize,
        paths: Vec<String>,
        error: Option<String>,
    }

    extern_protocol!(
        unsafe trait PHPickerDelegateProtocol: NSObjectProtocol {
            #[method(picker:didFinishPicking:)]
            fn picker_did_finish_picking(&self, picker: &AnyObject, results: &AnyObject);
        }

        unsafe impl ProtocolType for dyn PHPickerDelegateProtocol {
            const NAME: &'static str = "PHPickerViewControllerDelegate";
        }
    );

    declare_class!(
        struct AmePickerDelegate;

        unsafe impl ClassType for AmePickerDelegate {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "AmeUIPickerDelegate";
        }

        impl DeclaredClass for AmePickerDelegate {}

        unsafe impl PHPickerDelegateProtocol for AmePickerDelegate {
            #[method(picker:didFinishPicking:)]
            fn picker_did_finish_picking(&self, picker: &AnyObject, results: &AnyObject) {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe {
                    let _: () = msg_send![
                        picker,
                        dismissViewControllerAnimated: Bool::YES,
                        completion: std::ptr::null_mut::<AnyObject>()
                    ];
                }
                handle_results(results);
            }
        }
    );

    unsafe impl NSObjectProtocol for AmePickerDelegate {}

    fn send_error(message: impl Into<String>) {
        if let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = sender.send(Err(message.into()));
        }
    }

    unsafe fn string_from_nsstring(value: *mut AnyObject) -> Option<String> {
        if value.is_null() {
            return None;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let text: &NSString = unsafe { &*(value as *mut NSString) };
        Some(text.to_string())
    }

    fn handle_results(results: &AnyObject) {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let count: usize = unsafe { msg_send![results, count] };
        if count == 0 {
            if let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) {
                let _ = sender.send(Ok(Vec::new()));
            }
            return;
        }
        let Some(sender) = PENDING.lock().ok().and_then(|mut slot| slot.take()) else {
            return;
        };
        if let Ok(mut slot) = COLLECTOR.lock() {
            *slot = Some(Collector {
                sender,
                pending: count,
                paths: Vec::new(),
                error: None,
            });
        }
        for index in 0..count {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let result: *mut AnyObject = unsafe { msg_send![results, objectAtIndex: index] };
            if result.is_null() {
                record_failure("PHPicker returned an empty result".to_string());
                continue;
            }
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let provider: *mut AnyObject = unsafe { msg_send![result, itemProvider] };
            if provider.is_null() {
                record_failure("PHPicker result has no item provider".to_string());
                continue;
            }
            let identifiers: *mut AnyObject =
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { msg_send![provider, registeredTypeIdentifiers] };
            let type_count: usize = if identifiers.is_null() {
                0
            } else {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { msg_send![identifiers, count] }
            };
            let type_identifier = if type_count > 0 {
                let first: *mut AnyObject =
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    unsafe { msg_send![identifiers, objectAtIndex: 0usize] };
                unsafe { string_from_nsstring(first) }.unwrap_or_else(|| "public.item".to_string())
            } else {
                "public.item".to_string()
            };
            let extension = ios_extension_for_type_identifier(&type_identifier).to_string();
            let type_ns = NSString::from_str(&type_identifier);
            let block = block2::RcBlock::new(move |data: *mut AnyObject, error: *mut AnyObject| {
                if !error.is_null() || data.is_null() {
                    record_failure("failed to load picked media data".to_string());
                    return;
                }
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                let bytes: *const u8 = unsafe { msg_send![data, bytes] };
                let length: usize = unsafe { msg_send![data, length] };
                if bytes.is_null() {
                    record_failure("picked media data was empty".to_string());
                    return;
                }
                // SAFETY: the buffer and length describe initialized memory within the same allocation.
                let slice = unsafe { std::slice::from_raw_parts(bytes, length) };
                let path = match super::super::stage_picked_media_file(slice, &extension) {
                    Ok(path) => path,
                    Err(error) => {
                        record_failure(format!("failed to copy picked media: {error}"));
                        return;
                    }
                };
                record_success(path.to_string_lossy().into_owned());
            });
            let block_ref: &block2::Block<dyn Fn(*mut AnyObject, *mut AnyObject)> = &block;
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = msg_send![
                    provider,
                    loadDataRepresentationForTypeIdentifier: &*type_ns,
                    completionHandler: block_ref
                ];
            }
        }
    }

    fn record_success(path: String) {
        let mut guard = match COLLECTOR.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        let Some(collector) = guard.as_mut() else {
            return;
        };
        collector.paths.push(path);
        collector.pending = collector.pending.saturating_sub(1);
        if collector.pending == 0 {
            let done = guard.take();
            if let Some(collector) = done {
                let _ = collector.sender.send(match collector.error {
                    Some(error) => Err(error),
                    None => Ok(collector.paths),
                });
            }
        }
    }

    fn record_failure(message: String) {
        let mut guard = match COLLECTOR.lock() {
            Ok(guard) => guard,
            Err(_) => return,
        };
        let Some(collector) = guard.as_mut() else {
            return;
        };
        if collector.error.is_none() {
            collector.error = Some(message);
        }
        collector.pending = collector.pending.saturating_sub(1);
        if collector.pending == 0 {
            let done = guard.take();
            if let Some(collector) = done {
                let _ = collector.sender.send(match collector.error {
                    Some(error) => Err(error),
                    None => Ok(collector.paths),
                });
            }
        }
    }

    struct Setup {
        delegate: usize,
        multiple: bool,
        filter: PickerFilterKind,
    }

    extern "C" fn present_on_main(context: *mut c_void) {
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let setup = unsafe { Box::from_raw(context as *mut Setup) };
        unsafe {
            let delegate = setup.delegate as *mut AnyObject;
            let Some(marker) = MainThreadMarker::new() else {
                send_error("PHPicker must be presented on the main thread");
                return;
            };
            let Some(config_cls) = AnyClass::get("PHPickerConfiguration") else {
                send_error("PHPickerConfiguration is unavailable");
                return;
            };
            let Some(picker_cls) = AnyClass::get("PHPickerViewController") else {
                send_error("PHPickerViewController is unavailable");
                return;
            };
            let config: *mut AnyObject = msg_send![config_cls, alloc];
            let config: *mut AnyObject = msg_send![config, init];
            let Some(config) = Retained::<AnyObject>::from_raw(config) else {
                send_error("failed to create PHPickerConfiguration");
                return;
            };
            let filter = build_filter(setup.filter);
            if !filter.is_null() {
                let _: () = msg_send![&*config, setFilter: filter];
            }
            let limit: isize = if setup.multiple { 0 } else { 1 };
            let _: () = msg_send![&*config, setSelectionLimit: limit];
            let picker: *mut AnyObject = msg_send![picker_cls, alloc];
            let picker: *mut AnyObject = msg_send![picker, initWithConfiguration: &*config];
            let Some(picker) = Retained::<AnyObject>::from_raw(picker) else {
                send_error("failed to create PHPickerViewController");
                return;
            };
            let _: () = msg_send![&*picker, setDelegate: delegate];
            let application = UIApplication::sharedApplication(marker);
            #[allow(deprecated)]
            let windows = application.windows();
            let host = windows
                .iter()
                .find(|window| window.isKeyWindow())
                .or_else(|| windows.iter().next())
                .and_then(|window| window.rootViewController());
            let Some(mut host) = host else {
                send_error("no key window root view controller is available");
                return;
            };
            loop {
                let presented: *mut AnyObject = msg_send![&*host, presentedViewController];
                if presented.is_null() {
                    break;
                }
                let Some(retained) =
                    Retained::<objc2_ui_kit::UIViewController>::retain(presented.cast())
                else {
                    send_error("presented view controller could not be retained");
                    return;
                };
                host = retained;
            }
            let _: () = msg_send![
                &*host,
                presentViewController: &*picker,
                animated: Bool::YES,
                completion: std::ptr::null_mut::<AnyObject>()
            ];
        }
    }

    fn build_filter(kind: PickerFilterKind) -> *mut AnyObject {
        let Some(filter_cls) = AnyClass::get("PHPickerFilter") else {
            return std::ptr::null_mut();
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let images: *mut AnyObject = unsafe { msg_send![filter_cls, imagesFilter] };
        let videos: *mut AnyObject = unsafe { msg_send![filter_cls, videosFilter] };
        match kind {
            PickerFilterKind::None => std::ptr::null_mut(),
            PickerFilterKind::Images => images,
            PickerFilterKind::Videos => videos,
            PickerFilterKind::Both => {
                let Some(array_cls) = AnyClass::get("NSMutableArray") else {
                    return std::ptr::null_mut();
                };
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe {
                    let array: *mut AnyObject = msg_send![array_cls, alloc];
                    let array: *mut AnyObject = msg_send![array, init];
                    let Some(array) = Retained::<AnyObject>::from_raw(array) else {
                        return std::ptr::null_mut();
                    };
                    let _: () = msg_send![&*array, addObject: images];
                    let _: () = msg_send![&*array, addObject: videos];
                    let combined: *mut AnyObject = msg_send![
                        filter_cls,
                        anyFilterMatchingSubfilters: &*array
                    ];
                    combined
                }
            }
        }
    }

    pub(crate) fn pick(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        if MainThreadMarker::new().is_some() {
            return Err(
                "iOS media picker must be called from a background thread while UIKit presents the picker on the main queue".to_string(),
            );
        }
        let delegate_cls = AmePickerDelegate::class();
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let delegate: *mut AnyObject = unsafe { msg_send![delegate_cls, new] };
        if delegate.is_null() {
            return Err("failed to create PHPicker delegate".to_string());
        }
        let (tx, rx) = sync_channel::<Result<Vec<String>, String>>(1);
        if let Ok(mut slot) = PENDING.lock() {
            *slot = Some(tx);
        }
        if let Ok(mut slot) = DELEGATE.lock() {
            *slot = Some(delegate as usize);
        }
        let setup = Box::new(Setup {
            delegate: delegate as usize,
            multiple: request.multiple,
            filter: phpicker_filter_kind(&request.mime_types),
        });
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe {
            dispatch_async_f(
                dispatch_get_main_queue(),
                Box::into_raw(setup) as *mut c_void,
                present_on_main,
            );
        }
        let result = rx
            .recv_timeout(Duration::from_secs(300))
            .unwrap_or_else(|_| Err("timed out waiting for PHPicker selection".to_string()));
        if let Ok(mut slot) = PENDING.lock() {
            *slot = None;
        }
        if let Some(ptr) = DELEGATE.lock().ok().and_then(|mut slot| slot.take()) {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = msg_send![ptr as *mut AnyObject, release];
            }
        }
        result
    }
}
