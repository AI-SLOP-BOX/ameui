//! REQ: a coherent, dependency-free icon set large enough for daily-use UI.
//!
//! The built-in set must cover the glyphs an Electron/Lucide app would normally
//! supply, while preserving the 24x24 stroke-based rendering convention.
//! All assertions go through the public `ame_ui::icons` API only.

use ame_ui::icons::{names, svg, svg_tinted, svg_with_color};

/// Fixture: every name the daily-use GUI categories require.
const REQUIRED: &[&str] = &[
    // navigation
    "menu",
    "home",
    "search",
    "settings",
    "back",
    "forward",
    "refresh",
    "more_horizontal",
    "more_vertical",
    "external_link",
    "log_out",
    "log_in",
    // files/folders
    "folder",
    "folder_open",
    "file",
    "file_text",
    "file_image",
    "file_code",
    "file_archive",
    "copy",
    "paste",
    "cut",
    "save",
    "upload",
    "download_cloud",
    "trash",
    "archive",
    "create_new_folder",
    // editing
    "edit",
    "pencil",
    "eraser",
    "check",
    "check_circle",
    "x_circle",
    "plus_circle",
    "minus_circle",
    "filter",
    "sort",
    "list",
    "grid",
    "table",
    "align_left",
    "align_center",
    "align_right",
    // media
    "play",
    "pause",
    "stop",
    "skip_forward",
    "skip_back",
    "volume",
    "volume_mute",
    "image",
    "video",
    "music",
    "camera",
    // status/feedback
    "info",
    "warning",
    "error",
    "help",
    "bell",
    "bell_off",
    "lock",
    "unlock",
    "eye",
    "eye_off",
    "star",
    "heart",
    "bookmark_add",
    "flag_fill",
    "clock",
    "calendar",
    "mail",
    "send",
    "link",
    "unlink",
    // system
    "monitor",
    "laptop",
    "phone",
    "server",
    "database",
    "cloud",
    "wifi",
    "bluetooth",
    "power",
    "terminal",
    "code",
    "bug",
    "wrench",
    "sliders",
    "layers",
    "maximize",
    "minimize2",
];

/// Fixture size used by the per-name rendering pin. Inside the clamp range.
const PROBE_SIZE: u32 = 24;

fn all_names() -> Vec<&'static str> {
    names().collect()
}

fn assert_valid_svg(markup: &str, size: u32) {
    let prefix = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'>"
    );
    assert!(markup.starts_with(&prefix), "bad svg header: {markup}");
    assert!(markup.ends_with("</svg>"), "bad svg footer: {markup}");
    assert!(markup.contains("<g "), "missing glyph group");
    assert!(markup.contains("</g>"), "unclosed glyph group");
    assert!(
        markup.contains("<path") || markup.contains("<circle") || markup.contains("<rect"),
        "glyph has no drawing primitive: {markup}"
    );
    assert!(
        !markup.contains("NaN") && !markup.contains("inf"),
        "non-finite markup"
    );
    // Single quotes must be balanced around attribute values.
    assert_eq!(
        markup.bytes().filter(|b| *b == b'\'').count() % 2,
        0,
        "unbalanced attribute quotes: {markup}"
    );
    // Path `d` data may only contain the SVG number/command alphabet.
    for chunk in markup.split("d='").skip(1) {
        let end = chunk.find('\'').expect("d attribute closed");
        let data = &chunk[..end];
        assert!(
            data.bytes().all(|b| {
                b.is_ascii_digit()
                    || b.is_ascii_alphabetic()
                    || matches!(b, b' ' | b',' | b'.' | b'-' | b'+')
            }),
            "unexpected byte in path data: {data}"
        );
    }
}

// -- pin 1: size/uniqueness/order ------------------------------------------------

#[test]
fn names_are_plentiful_unique_and_sorted() {
    let list = all_names();
    assert!(
        list.len() >= 90,
        "expected at least 90 icons, got {}",
        list.len()
    );
    let mut sorted = list.clone();
    sorted.sort_unstable();
    assert_eq!(list, sorted, "names() must yield sorted names");
    sorted.dedup();
    assert_eq!(sorted.len(), list.len(), "duplicate icon names found");
}

// -- pin 2: every glyph renders as valid SVG at the requested size --------------

#[test]
fn every_name_renders_valid_svg_with_requested_size() {
    for name in all_names() {
        let markup =
            svg(name, PROBE_SIZE).unwrap_or_else(|| panic!("svg({name}) should return Some"));
        assert_valid_svg(&markup, PROBE_SIZE);
        assert!(
            markup.contains("viewBox='0 0 24 24'"),
            "{name} lost its 24x24 viewBox"
        );
    }
}

// -- pin 3: colour variants embed the colour and remain valid UTF-8 -------------

#[test]
fn colored_and_tinted_variants_embed_color_and_stay_utf8() {
    let color = "#12AB9F";
    for name in all_names() {
        let colored = svg_with_color(name, PROBE_SIZE, color)
            .unwrap_or_else(|e| panic!("svg_with_color({name}) failed: {e}"));
        let colored = String::from_utf8(colored.into_bytes()).expect("valid UTF-8");
        assert!(
            colored.contains(&format!("stroke='{color}'")),
            "{name} stroke"
        );
        assert_valid_svg(&colored, PROBE_SIZE);

        let tinted = svg_tinted(name, PROBE_SIZE, [0x12, 0xAB, 0x9F, 0x80])
            .unwrap_or_else(|| panic!("svg_tinted({name}) should return Some"));
        let tinted = String::from_utf8(tinted.into_bytes()).expect("valid UTF-8");
        assert!(tinted.contains("stroke='#12AB9F'"), "{name} tint colour");
        assert!(tinted.contains("opacity='0.502'"), "{name} alpha");
        assert_valid_svg(&tinted, PROBE_SIZE);
    }
    // Palette accents inside a glyph are replaced, not left behind. The built-in
    // palette accent is the shared Linear brand hue (#5e6ad2), never orange.
    let eye = svg_with_color("eye", PROBE_SIZE, color).expect("eye renders");
    assert!(!eye.contains("#5e6ad2"), "accent colour must be replaced");
    // Fully opaque tints do not add an opacity attribute.
    let opaque = svg_tinted("home", PROBE_SIZE, [1, 2, 3, 255]).expect("home renders");
    assert!(!opaque.contains("opacity="), "opaque tint needs no opacity");
}

// -- pin 4: unknown names are rejected by every entry point --------------------

#[test]
fn unknown_names_return_none_or_err() {
    let bogus = "__definitely_not_an_icon__";
    assert!(!all_names().contains(&bogus));
    assert!(svg(bogus, PROBE_SIZE).is_none(), "svg unknown -> None");
    assert!(
        svg_with_color(bogus, PROBE_SIZE, "#ffffff").is_err(),
        "svg_with_color unknown -> Err"
    );
    assert!(
        svg_tinted(bogus, PROBE_SIZE, [255, 255, 255, 255]).is_none(),
        "svg_tinted unknown -> None"
    );
    // Bad colours are rejected independently of name lookup.
    assert!(svg_with_color("home", PROBE_SIZE, "red").is_err());
}

// -- pin 5: hostile sizes clamp safely without panicking -----------------------

#[test]
fn hostile_sizes_clamp_without_panic() {
    for name in ["home", "eye", "camera", "star"] {
        let zero = svg(name, 0).expect("size 0 still renders");
        assert!(zero.contains("width='1'") && zero.contains("height='1'"));
        assert_valid_svg(&zero, 1);

        let huge = svg(name, u32::MAX).expect("u32::MAX still renders");
        assert!(huge.contains("width='1024'") && huge.contains("height='1024'"));
        assert_valid_svg(&huge, 1024);

        let colored = svg_with_color(name, u32::MAX, "#abcdef").expect("colored renders");
        assert!(colored.contains("width='1024'"));
        let tinted = svg_tinted(name, 0, [1, 2, 3, 128]).expect("tinted renders");
        assert!(tinted.contains("width='1'"));
    }
}

// -- pin 6: all required category names are present ----------------------------

#[test]
fn required_category_names_all_exist() {
    let available = all_names();
    assert_eq!(REQUIRED.len(), 92, "fixture covers all six categories");
    for name in REQUIRED {
        assert!(available.contains(name), "missing required icon `{name}`");
        assert!(
            svg(name, PROBE_SIZE).is_some(),
            "required icon `{name}` does not render"
        );
    }
}

// -- pin 7: markup stays monochrome, ASCII and dependency-free ------------------

#[test]
fn markup_has_no_emoji_gradient_or_external_refs() {
    for name in all_names() {
        let markup = svg(name, PROBE_SIZE).expect("renders");
        assert!(markup.is_ascii(), "{name} markup must be plain ASCII");
        for forbidden in [
            "<image",
            "href=",
            "xlink",
            "linearGradient",
            "radialGradient",
            "<style",
            "<script",
            "url(",
        ] {
            assert!(!markup.contains(forbidden), "{name} contains {forbidden}");
        }
    }
}

// -- pin 8: the standard set never carries the rejected orange brand hue -------

/// The user rejected orange for AmeUI's standard look ("オレンジとかアホやしな").
/// Palette accents inside glyphs must use the single shared Linear lavender-blue
/// (#5e6ad2), never a stray orange. This guards both the shipped `svg()` output
/// and the colour-replacement variants from reintroducing it.
#[test]
fn standard_icons_never_contain_orange() {
    for name in all_names() {
        let plain = svg(name, PROBE_SIZE).expect("renders");
        for orange in ["#ff8a36", "#E98245", "#f68e20", "#eb9339", "#d95f1b"] {
            assert!(
                !plain
                    .to_ascii_lowercase()
                    .contains(&orange.to_ascii_lowercase()),
                "{name} still carries the rejected orange {orange}"
            );
        }
        let tinted = svg_with_color(name, PROBE_SIZE, "#12AB9F").expect("tinted renders");
        assert!(
            !tinted.to_ascii_lowercase().contains("ff8a36"),
            "tint failed to replace an orange palette literal in {name}"
        );
    }
}
