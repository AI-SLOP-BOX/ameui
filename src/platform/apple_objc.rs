//! Audited Objective-C message-send helpers for the Apple platform adapters (#3157).
//!
//! Each helper wraps one repeated pointer conversion so the platform modules
//! above it only state the selector contract. The `// SAFETY:` notes here are
//! the single place that documents the ownership/lifetime invariants:
//!
//! - [`owned`] / [`alloc_init`] / [`new_object`] take a `+1` reference and
//!   immediately hand it to a [`Retained`].
//! - [`retained`] returns an owned handle to a borrowed reference, or `None`
//!   for a null pointer.
//! - [`string_from_obj`] converts a borrowed `NSString` pointer to a Rust
//!   `String` (null yields `None`).
//! - [`ObjcHandle`] stores a `+1` reference in a `Send`-safe static and
//!   reclaims it as a `Retained` on the thread that releases it.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use objc2_foundation::NSString;
use std::ffi::CStr;

/// Look up a registered Objective-C class by name.
pub(crate) fn class(name: &CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

/// Own an Objective-C `NSString` created from a Rust string.
pub(crate) fn ns_string(value: &str) -> Retained<NSString> {
    NSString::from_str(value)
}

/// Take ownership of a `+1` Objective-C reference returned by `alloc` / `init` / `new` / `copy`.
pub(crate) fn owned(raw: *mut AnyObject) -> Option<Retained<AnyObject>> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: non-null `raw` is a +1 reference handed over by the Objective-C runtime.
    unsafe { Retained::from_raw(raw) }
}

/// Retain a borrowed Objective-C object reference; null yields `None`.
pub(crate) fn retained(raw: *mut AnyObject) -> Option<Retained<AnyObject>> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: non-null `raw` is a live Objective-C object for the duration of this call.
    unsafe { Retained::retain(raw) }
}

/// Run the standard `alloc` + `init` creation sequence and own the resulting `+1` object.
pub(crate) fn alloc_init(cls: &AnyClass) -> Option<Retained<AnyObject>> {
    // SAFETY: `alloc`/`init` is the standard +1 creation sequence on a registered class.
    let raw: *mut AnyObject = unsafe {
        let alloc: *mut AnyObject = objc2::msg_send![cls, alloc];
        if alloc.is_null() {
            return None;
        }
        objc2::msg_send![alloc, init]
    };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `raw` is the +1 object returned by `alloc`/`init`.
    unsafe { Retained::from_raw(raw) }
}

/// Run the standard `new` creation message and own the resulting `+1` object.
pub(crate) fn new_object(cls: &AnyClass) -> Option<Retained<AnyObject>> {
    // SAFETY: `new` is the standard +1 creation message on a registered class.
    let raw: *mut AnyObject = unsafe { objc2::msg_send![cls, new] };
    if raw.is_null() {
        return None;
    }
    // SAFETY: `raw` is the +1 object returned by `new`.
    unsafe { Retained::from_raw(raw) }
}

/// Convert a borrowed `NSString` object pointer to a Rust `String`.
pub(crate) fn string_from_obj(raw: *mut AnyObject) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    let ptr: *const NSString = raw.cast();
    // SAFETY: non-null `raw` is a live NSString reference for the duration of this call.
    Some(unsafe { (*ptr).to_string() })
}

/// Whether an object responds to `selector`.
pub(crate) fn responds_to(obj: *mut AnyObject, selector: Sel) -> bool {
    // SAFETY: msg_send on a valid receiver with a Bool-returning selector.
    let responds: Bool = unsafe { objc2::msg_send![obj, respondsToSelector: selector] };
    responds.as_bool()
}

/// Whether a class object responds to a class-side selector.
pub(crate) fn class_responds_to(cls: &AnyClass, selector: Sel) -> bool {
    responds_to(cls as *const AnyClass as *mut AnyObject, selector)
}

/// Whether `obj` is an instance of `cls` (or a subclass).
pub(crate) fn is_kind_of(obj: *mut AnyObject, cls: &AnyClass) -> bool {
    // SAFETY: msg_send on a valid receiver; `isKindOfClass:` takes a class pointer.
    let is: Bool =
        unsafe { objc2::msg_send![obj, isKindOfClass: cls as *const AnyClass as *const AnyObject] };
    is.as_bool()
}

/// Stored `+1` Objective-C reference kept in a `Send`-safe static.
///
/// `Retained` is not `Send`, so long-lived sessions store the ownership in an
/// `ObjcHandle` and move it back to a `Retained` only where it is released.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ObjcHandle(usize);

impl ObjcHandle {
    /// Take ownership of a retained object into a stored handle.
    pub(crate) fn from_retained(object: Retained<AnyObject>) -> Self {
        // SAFETY: `into_raw` transfers the +1 reference; the returned handle owns it until
        // `into_retained` reclaims it exactly once.
        Self(Retained::into_raw(object) as usize)
    }

    /// Borrow the raw receiver pointer without releasing the handle's `+1` reference.
    pub(crate) fn as_ptr(&self) -> *mut AnyObject {
        // SAFETY: the `+1` reference stays alive in `self`, so the pointer is valid for reads
        // while the handle is stored.
        self.0 as *mut AnyObject
    }

    /// Reclaim the retained object.
    pub(crate) fn into_retained(self) -> Option<Retained<AnyObject>> {
        if self.0 == 0 {
            return None;
        }
        // SAFETY: the handle carries the +1 reference created by `from_retained`.
        unsafe { Retained::from_raw(self.0 as *mut AnyObject) }
    }
}
