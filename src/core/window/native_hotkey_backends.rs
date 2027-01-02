use super::*;

#[cfg(target_os = "macos")]
pub(crate) struct NativeHotkeyMonitor {
    global_token: Retained<AnyObject>,
    local_token: Retained<AnyObject>,
}

#[cfg(target_os = "macos")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        Self::install_with_sink(
            move |chord_id| {
                let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
            },
            chord,
        )
    }

    /// Install both an AppKit *global* monitor (other applications) and a
    /// *local* monitor (this application, while focused). The local monitor
    /// consumes a matched chord so it cannot fire twice through the focused
    /// window's key dispatcher; both monitors are removed on drop.
    pub(crate) fn install_with_sink<S>(sink: S, chord: HotkeyChord) -> Result<Self, String>
    where
        S: Fn(u32) + Send + Sync + 'static,
    {
        let chord_id = chord.chord_id();
        let sink = std::sync::Arc::new(sink);
        // `FlagsChanged` is intentionally omitted: a chord fires on the key
        // press only, not again when a modifier is released.
        let global_sink = std::sync::Arc::clone(&sink);
        let global_handler = StackBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit supplies a live event for the callback duration.
            let event = unsafe { event.as_ref() };
            // SAFETY: keyCode and modifierFlags are metadata valid on every
            // NSEvent, matching the local stylus monitor's usage.
            let code = unsafe { event.keyCode() };
            let flags = unsafe { event.modifierFlags() };
            if matches_chord(code, modifier_mask_from_flags(flags), &chord) {
                global_sink(chord_id);
            }
            // Global monitor blocks return `()`; there is no event to hand
            // back, so a match is simply not forwarded anywhere else.
        })
        .copy();

        // SAFETY: called on winit's main event-loop thread; AppKit retains the
        // copied block for the lifetime of the returned monitor token.
        let global_token = unsafe {
            NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown,
                &global_handler,
            )
        }
        .ok_or_else(|| "AppKit refused to install a global hotkey monitor".to_owned())?;

        let local_sink = std::sync::Arc::clone(&sink);
        let local_handler = StackBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit supplies a live event for the callback duration.
            let ns_event = unsafe { event.as_ref() };
            // SAFETY: keyCode and modifierFlags are metadata valid on every
            // NSEvent, matching the local stylus monitor's usage.
            let code = unsafe { ns_event.keyCode() };
            let flags = unsafe { ns_event.modifierFlags() };
            if matches_chord(code, modifier_mask_from_flags(flags), &chord) {
                local_sink(chord_id);
                std::ptr::null_mut()
            } else {
                event.as_ptr()
            }
        })
        .copy();

        // SAFETY: same main-thread contract as the global monitor above.
        let local_token = match unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown,
                &local_handler,
            )
        } {
            Some(token) => token,
            None => {
                // SAFETY: `global_token` is the monitor token returned by `addLocalMonitorForEventsMatchingMask_handler` and has not been removed yet.
                unsafe { NSEvent::removeMonitor(&global_token) };
                return Err("AppKit refused to install a local hotkey monitor".to_owned());
            }
        };
        Ok(Self {
            global_token,
            local_token,
        })
    }
}

#[cfg(target_os = "macos")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        // SAFETY: these tokens are the exact objects returned by AppKit's API.
        unsafe {
            NSEvent::removeMonitor(&self.global_token);
            NSEvent::removeMonitor(&self.local_token);
        }
    }
}

#[cfg(target_os = "macos")]
fn modifier_mask_from_flags(flags: NSEventModifierFlags) -> u16 {
    let mut mask = 0;
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagCommand) {
        mask |= MOD_COMMAND;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagOption) {
        mask |= MOD_OPTION;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagControl) {
        mask |= MOD_CONTROL;
    }
    if flags.contains(NSEventModifierFlags::NSEventModifierFlagShift) {
        mask |= MOD_SHIFT;
    }
    mask
}

/// Resolve the X11 keycode that currently produces `XK_space`. X keycodes are
/// layout-dependent, so this reads the live keyboard mapping via the core
/// XPROTO `GetKeyboardMapping` request and falls back to the standard evdev
/// keycode if the keysym is not present.
#[cfg(target_os = "linux")]
fn resolve_space_keycode(conn: &x11rb::rust_connection::RustConnection) -> Result<u8, String> {
    let setup = conn.setup();
    let first = setup.min_keycode;
    let last = setup.max_keycode;
    if first > last {
        return Err("X11 keyboard mapping has an empty keycode range".to_owned());
    }
    // Keycodes are inclusive (XPROTO min/max are typically 8..=255); compute
    // the count in a wider type so the +1 can never overflow a u8.
    let count = (u16::from(last) - u16::from(first) + 1) as u8;
    let reply = conn
        .get_keyboard_mapping(first, count)
        .map_err(|error| format!("X11 GetKeyboardMapping request failed: {error}"))?
        .reply()
        .map_err(|error| format!("X11 GetKeyboardMapping reply failed: {error}"))?;
    let per_keycode = reply.keysyms_per_keycode.max(1) as usize;
    for (index, &keysym) in reply.keysyms.iter().enumerate() {
        if keysym == X11_SPACE_KEYSYM {
            let keycode = first as usize + index / per_keycode;
            if keycode <= last as usize {
                return Ok(keycode as u8);
            }
        }
    }
    Ok(X11_SPACE_KEYCODE_FALLBACK as u8)
}

/// Convert a chord's platform-independent modifiers into an X11 `ModMask`.
/// Super is Mod4 and Alt is Mod1 on conventional X11 layouts.
#[cfg(target_os = "linux")]
fn x11_mod_mask(chord: &HotkeyChord) -> xproto::ModMask {
    let mut mask = xproto::ModMask::default();
    if chord.command {
        mask |= xproto::ModMask::M4;
    }
    if chord.option {
        mask |= xproto::ModMask::M1;
    }
    if chord.control {
        mask |= xproto::ModMask::CONTROL;
    }
    if chord.shift {
        mask |= xproto::ModMask::SHIFT;
    }
    mask
}

/// Expand a base X11 modifier mask to include Caps Lock (`LOCK`) and
/// Num Lock (`M2`) combinations so `XGrabKey` fires regardless of lock state.
#[cfg(target_os = "linux")]
fn x11_grab_mask_variants(base: xproto::ModMask) -> [xproto::ModMask; 4] {
    [
        base,
        base | xproto::ModMask::LOCK,
        base | xproto::ModMask::M2,
        base | xproto::ModMask::LOCK | xproto::ModMask::M2,
    ]
}

/// Linux/X11 monitor. The grab is owned by a worker thread on its own X
/// connection; dropping the monitor flips the stop flag and joins the worker
/// so all grabbed lock variants are ungrabbed synchronously before return.
#[cfg(target_os = "linux")]
pub(crate) struct NativeHotkeyMonitor {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "linux")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        Self::install_with_sink(
            move |chord_id| {
                let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
            },
            chord,
        )
    }

    /// Install the X11 grab and forward matched chord ids to `sink`. Exposed
    /// to crate tests so a real X server (Xvfb) can verify the grab without an
    /// event loop proxy.
    pub(crate) fn install_with_sink<S>(sink: S, chord: HotkeyChord) -> Result<Self, String>
    where
        S: Fn(u32) + Send + 'static,
    {
        if std::env::var_os("DISPLAY").is_none() {
            return Err("DISPLAY is not set; X11 global hotkeys are unavailable".to_owned());
        }
        // A dedicated connection keeps the grab independent of winit's own X
        // connection and of any other client in the process.
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|error| format!("could not connect to X11: {error}"))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| format!("X11 screen {screen_num} is missing from the setup"))?
            .root;
        let keycode = resolve_space_keycode(&conn)?;
        let grab_variants = x11_grab_mask_variants(x11_mod_mask(&chord));
        let mut grabbed = Vec::with_capacity(grab_variants.len());

        // owner_events = false: the chord is delivered to this connection on
        // the root window regardless of which application has focus.
        for modifiers in grab_variants {
            let result = conn
                .grab_key(
                    false,
                    root,
                    modifiers,
                    keycode,
                    xproto::GrabMode::ASYNC,
                    xproto::GrabMode::ASYNC,
                )
                .map_err(|error| format!("XGrabKey request failed: {error}"))
                .and_then(|cookie| {
                    cookie.check().map_err(|error| {
                        format!(
                            "XGrabKey refused the chord (already grabbed by another client?): {error}"
                        )
                    })
                });
            if let Err(error) = result {
                for prev in grabbed {
                    let _ = conn.ungrab_key(keycode, root, prev);
                }
                let _ = conn.flush();
                return Err(error);
            }
            grabbed.push(modifiers);
        }
        if let Err(error) = conn
            .flush()
            .map_err(|error| format!("could not flush the X11 grab: {error}"))
        {
            for prev in grabbed {
                let _ = conn.ungrab_key(keycode, root, prev);
            }
            let _ = conn.flush();
            return Err(error);
        }

        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        // The live keycode replaces the preset's representative keycode; only
        // Space is meaningful here, the modifier set comes from `chord`.
        let effective = HotkeyChord::new(
            keycode as u16,
            chord.command,
            chord.option,
            chord.control,
            chord.shift,
        );
        let chord_id = effective.chord_id();
        let thread_grabbed = grabbed.clone();

        let join = std::thread::Builder::new()
            .name("ame-global-hotkey-x11".to_owned())
            .spawn(move || {
                while !worker_stop.load(Ordering::Relaxed) {
                    match conn.poll_for_event() {
                        Ok(Some(Event::KeyPress(event))) => {
                            // KeyPress.state is an x11rb `KeyButMask` newtype;
                            // the pure matcher works on its raw u16 bits.
                            let flags = modifier_mask_from_x11_state(u16::from(event.state));
                            if matches_chord(event.detail as u16, flags, &effective) {
                                sink(chord_id);
                            }
                        }
                        Ok(Some(_)) | Ok(None) => {
                            // Short poll keeps the stop flag responsive.
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(error) => {
                            eprintln!("Ame UI X11 hotkey listener stopped: {error}");
                            break;
                        }
                    }
                }
                for modifiers in thread_grabbed {
                    let _ = conn.ungrab_key(keycode, root, modifiers);
                }
                let _ = conn.flush();
            })
            .map_err(|error| format!("could not spawn the X11 hotkey thread: {error}"))?;
        Ok(Self {
            stop,
            join: Some(join),
        })
    }
}

#[cfg(target_os = "linux")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) struct NativeHotkeyMonitor {
    thread_id: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        proxy: EventLoopProxy<RuntimeEvent>,
        chord: HotkeyChord,
    ) -> Result<Self, String> {
        Self::install_with_sink(
            move |chord_id| {
                let _ = proxy.send_event(RuntimeEvent::GlobalHotkey { chord_id });
            },
            chord,
        )
    }

    /// Install `RegisterHotKey` on a dedicated message thread and forward its
    /// chord id to `sink`. Shared by the production proxy path and crate tests.
    pub(crate) fn install_with_sink<S>(sink: S, chord: HotkeyChord) -> Result<Self, String>
    where
        S: Fn(u32) + Send + 'static,
    {
        use core::ffi::c_void;
        use std::sync::mpsc;

        const WM_HOTKEY: u32 = 0x0312;
        const PM_NOREMOVE: u32 = 0x0000;
        const HOTKEY_ID: i32 = 1;

        #[repr(C)]
        struct Msg {
            hwnd: *mut c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            time: u32,
            pt_x: i32,
            pt_y: i32,
        }

        #[link(name = "user32")]
        unsafe extern "system" {
            fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
            fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
            fn GetMessageW(lp_msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32) -> i32;
            fn PeekMessageW(
                lp_msg: *mut Msg,
                hwnd: *mut c_void,
                min: u32,
                max: u32,
                remove_msg: u32,
            ) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentThreadId() -> u32;
        }

        let (mods, vk) = win32_modifiers_and_vk(&chord);
        let chord_id = chord.chord_id();
        let (tx, rx) = mpsc::channel::<Result<u32, String>>();
        let join = std::thread::Builder::new()
            .name("ame-win32-hotkey".to_owned())
            // SAFETY: the spawned thread owns the Win32 message loop: it registers the hotkey on its own thread id and pumps messages until WM_QUIT.
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                if RegisterHotKey(core::ptr::null_mut(), HOTKEY_ID, mods, vk) == 0 {
                    let _ = tx.send(Err(
                        "Win32 RegisterHotKey failed (already claimed)".to_owned()
                    ));
                    return;
                }
                let mut msg = core::mem::zeroed::<Msg>();
                // Force creation of this thread's message queue before publishing `tid`,
                // so `Drop`'s `PostThreadMessageW(WM_QUIT)` cannot race and drop.
                let _ = PeekMessageW(&mut msg, core::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let _ = tx.send(Ok(tid));
                while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY && msg.wparam == HOTKEY_ID as usize {
                        sink(chord_id);
                    }
                }
                let _ = UnregisterHotKey(core::ptr::null_mut(), HOTKEY_ID);
            })
            .map_err(|error| format!("could not spawn the Win32 hotkey thread: {error}"))?;

        let thread_id = rx
            .recv()
            .map_err(|_| "Win32 hotkey thread terminated unexpectedly".to_owned())??;
        Ok(Self {
            thread_id,
            join: Some(join),
        })
    }
}

#[cfg(target_os = "windows")]
impl Drop for NativeHotkeyMonitor {
    fn drop(&mut self) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn PostThreadMessageW(id_thread: u32, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        // SAFETY: `self.thread_id` is the live Win32 hotkey thread id recorded at monitor creation; posting WM_QUIT to it is thread-safe.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, 0x0012 /* WM_QUIT */, 0, 0);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub(crate) struct NativeHotkeyMonitor {
    token: (),
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl NativeHotkeyMonitor {
    pub(crate) fn install(
        _proxy: EventLoopProxy<RuntimeEvent>,
        _chord: HotkeyChord,
    ) -> Result<Self, String> {
        Err("global hotkeys are only supported on desktop targets".to_owned())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;

    #[test]
    fn x11_grab_mask_variants_covers_caps_and_num_lock() {
        let base = xproto::ModMask::CONTROL;
        let variants = x11_grab_mask_variants(base);
        assert_eq!(variants.len(), 4);
        assert!(variants.contains(&base));
        assert!(variants.contains(&(base | xproto::ModMask::LOCK)));
        assert!(variants.contains(&(base | xproto::ModMask::M2)));
        assert!(variants.contains(&(base | xproto::ModMask::LOCK | xproto::ModMask::M2)));
    }

    #[test]
    fn x11_mod_mask_uses_mod1_for_alt_and_mod4_for_super() {
        let chord = HotkeyChord::new(65, true, true, true, true);
        assert_eq!(
            x11_mod_mask(&chord),
            xproto::ModMask::M4
                | xproto::ModMask::M1
                | xproto::ModMask::CONTROL
                | xproto::ModMask::SHIFT
        );
        assert_eq!(
            x11_mod_mask(&HotkeyChord::control_space()),
            xproto::ModMask::CONTROL
        );
    }

    #[test]
    #[ignore = "requires an X11 display (run under Xvfb) and xdotool"]
    fn x11_grab_forwards_ctrl_space_and_ungrabs_on_drop() {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        if std::process::Command::new("xdotool")
            .arg("version")
            .output()
            .is_err()
        {
            return;
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let monitor = NativeHotkeyMonitor::install_with_sink(
            move |chord_id| {
                let _ = tx.send(chord_id);
            },
            HotkeyChord::control_space(),
        )
        .expect("X11 grab must succeed on an idle X server");

        let press = |keys: &str| {
            let status = std::process::Command::new("xdotool")
                .args(["key", "--clearmodifiers", keys])
                .status()
                .expect("xdotool must run");
            assert!(status.success(), "xdotool key {keys} failed");
        };

        press("ctrl+space");
        let chord_id = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the X11 grab must forward the registered Ctrl+Space chord");
        assert_eq!(chord_id >> 16, u32::from(MOD_CONTROL));
        assert_ne!(chord_id & 0xFFFF, 0);

        // An unregistered chord is left for normal X11 focus dispatch.
        press("ctrl+a");
        assert!(rx.recv_timeout(Duration::from_millis(250)).is_err());

        // Dropping the monitor releases the grab so another client can claim it.
        drop(monitor);
        let _replacement =
            NativeHotkeyMonitor::install_with_sink(|_| {}, HotkeyChord::control_space())
                .expect("the X11 grab must be released when the monitor is dropped");
    }
}
