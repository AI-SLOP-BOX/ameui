use super::*;

// ---------------------------------------------------------------------------
// #2662: browser API parity + ARIA mirror bindings.
// ---------------------------------------------------------------------------

pub(super) fn web_global() -> JsValue {
    js_sys::global().into()
}

pub(super) fn web_prop(object: &JsValue, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(object, &JsValue::from_str(key))
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

pub(super) fn web_call(object: &JsValue, method: &str, args: &[JsValue]) -> Option<JsValue> {
    let function: js_sys::Function = web_prop(object, method)?.dyn_into().ok()?;
    let array = js_sys::Array::new();
    for arg in args {
        array.push(arg);
    }
    function.apply(object, &array).ok()
}

/// Probes the browser APIs the Web host bridges (localStorage, IndexedDB,
/// clipboard, matchMedia, History, File System Access, Notifications).
#[wasm_bindgen]
pub fn web_probe_capabilities() -> String {
    let window = web_global();
    let navigator = web_prop(&window, "navigator").unwrap_or(JsValue::UNDEFINED);
    let capabilities = crate::web_host_bridge::WebCapabilities {
        local_storage: web_prop(&window, "localStorage").is_some(),
        indexed_db: web_prop(&window, "indexedDB").is_some(),
        clipboard: web_prop(&navigator, "clipboard").is_some(),
        match_media: web_prop(&window, "matchMedia").is_some(),
        history: web_prop(&window, "history").is_some(),
        file_system_access: web_prop(&window, "showSaveFilePicker").is_some(),
        notifications: web_prop(&window, "Notification").is_some(),
    };
    serde_json::json!({
        "local_storage": capabilities.local_storage,
        "indexed_db": capabilities.indexed_db,
        "clipboard": capabilities.clipboard,
        "match_media": capabilities.match_media,
        "history": capabilities.history,
        "file_system_access": capabilities.file_system_access,
        "notifications": capabilities.notifications,
        "fallbacks": capabilities.fallback_summary(),
    })
    .to_string()
}

/// Reads a string from `localStorage` (returns `None` on unsupported browsers).
#[wasm_bindgen]
pub fn web_local_storage_get(key: &str) -> Option<String> {
    let storage = web_prop(&web_global(), "localStorage")?;
    web_call(&storage, "getItem", &[JsValue::from_str(key)])?.as_string()
}

/// Writes a string to `localStorage`; returns `false` when unavailable.
#[wasm_bindgen]
pub fn web_local_storage_set(key: &str, value: &str) -> bool {
    let Some(storage) = web_prop(&web_global(), "localStorage") else {
        return false;
    };
    web_call(
        &storage,
        "setItem",
        &[JsValue::from_str(key), JsValue::from_str(value)],
    )
    .is_some()
}

/// Removes a key from `localStorage`; returns `false` when unavailable.
#[wasm_bindgen]
pub fn web_local_storage_remove(key: &str) -> bool {
    let Some(storage) = web_prop(&web_global(), "localStorage") else {
        return false;
    };
    web_call(&storage, "removeItem", &[JsValue::from_str(key)]).is_some()
}

/// Evaluates a CSS media query; unsupported browsers get the fallback value.
#[wasm_bindgen]
pub fn web_match_media(query: &str, fallback: bool) -> bool {
    let window = web_global();
    let Some(list) = web_call(&window, "matchMedia", &[JsValue::from_str(query)]) else {
        return fallback;
    };
    web_prop(&list, "matches")
        .and_then(|value| value.as_bool())
        .unwrap_or(fallback)
}

/// Requests write access to `navigator.clipboard` and writes `text`.
#[wasm_bindgen]
pub fn web_clipboard_write_text(text: &str) -> bool {
    let Some(navigator) = web_prop(&web_global(), "navigator") else {
        return false;
    };
    let Some(clipboard) = web_prop(&navigator, "clipboard") else {
        return false;
    };
    web_call(&clipboard, "writeText", &[JsValue::from_str(text)]).is_some()
}

/// Syncs the current route into the History API (no-op when unavailable).
#[wasm_bindgen]
pub fn web_history_push(path: &str) -> bool {
    let Some(history) = web_prop(&web_global(), "history") else {
        return false;
    };
    web_call(
        &history,
        "pushState",
        &[
            JsValue::NULL,
            JsValue::from_str(""),
            JsValue::from_str(path),
        ],
    )
    .is_some()
}

/// Returns the current Web Notifications permission or `"unsupported"`.
#[wasm_bindgen]
pub fn web_notification_permission() -> String {
    let Some(notification) = web_prop(&web_global(), "Notification") else {
        return "unsupported".into();
    };
    web_prop(&notification, "permission")
        .and_then(|value| value.as_string())
        .unwrap_or_else(|| "unsupported".into())
}

/// Applies the hidden DOM ARIA mirror from `AriaMirror::to_hidden_dom_json`.
///
/// Nodes are built with `createElement`/`setAttribute` rather than assigned
/// through `innerHTML`, so untrusted labels and ids can never become markup.
#[wasm_bindgen]
pub fn web_apply_aria_mirror(nodes_json: &str) -> bool {
    let Ok(nodes) = serde_json::from_str::<Vec<crate::web_host_bridge::AriaNode>>(nodes_json)
    else {
        return false;
    };
    let Some(document) = web_prop(&web_global(), "document") else {
        return false;
    };
    let id = JsValue::from_str("ameui-aria-root");
    let (element, created) = match web_call(&document, "getElementById", &[id.clone()]) {
        Some(existing) if !existing.is_null() && !existing.is_undefined() => (existing, false),
        _ => {
            let Some(element) = web_call(&document, "createElement", &[JsValue::from_str("div")])
            else {
                return false;
            };
            (element, true)
        }
    };
    let _ = js_sys::Reflect::set(
        &element,
        &JsValue::from_str("id"),
        &JsValue::from_str("ameui-aria-root"),
    );
    let _ = js_sys::Reflect::set(
        &element,
        &JsValue::from_str("textContent"),
        &JsValue::from_str(""),
    );
    let set_attr = |node: &JsValue, name: &str, value: &str| {
        let _ = web_call(
            node,
            "setAttribute",
            &[JsValue::from_str(name), JsValue::from_str(value)],
        );
    };
    let Some(mirror) = web_call(&document, "createElement", &[JsValue::from_str("div")]) else {
        return false;
    };
    set_attr(&mirror, "id", "ameui-aria-mirror");
    set_attr(&mirror, "aria-hidden", "false");
    set_attr(
        &mirror,
        "style",
        "position:absolute;left:-9999px;top:auto;width:1px;height:1px;overflow:hidden;",
    );
    for node in nodes {
        let Some(child) = web_call(&document, "createElement", &[JsValue::from_str("div")]) else {
            return false;
        };
        set_attr(&child, "id", &node.id);
        set_attr(&child, "role", &node.role);
        set_attr(&child, "aria-label", &node.label);
        let (x, y, w, h) = node.bounds;
        set_attr(
            &child,
            "style",
            &format!(
                "position:absolute;left:{x}px;top:{y}px;width:{w}px;height:{h}px;"
            ),
        );
        if let Some(value) = &node.value {
            set_attr(&child, "aria-valuetext", value);
        }
        if node.disabled {
            set_attr(&child, "aria-disabled", "true");
        }
        set_attr(
            &child,
            "tabindex",
            if node.focused { "0" } else { "-1" },
        );
        if node.focused {
            set_attr(&child, "aria-current", "true");
        }
        if web_call(&mirror, "appendChild", &[child]).is_none() {
            return false;
        }
    }
    if web_call(&element, "appendChild", &[mirror]).is_none() {
        return false;
    }
    if created {
        let Some(body) = web_prop(&document, "body") else {
            return false;
        };
        web_call(&body, "appendChild", &[element]).is_some()
    } else {
        true
    }
}
