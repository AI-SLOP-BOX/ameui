pub fn parse_key_press(
    specification: &str,
) -> Result<(String, ame_ui::event::KeyModifiers), String> {
    let mut rest = specification;
    let mut modifiers = ame_ui::event::KeyModifiers::default();
    while rest != "+" {
        let Some((head, tail)) = rest.split_once('+') else {
            break;
        };
        match head.to_ascii_lowercase().as_str() {
            "primary" => match ame_ui::platform::DesktopPlatform::current() {
                ame_ui::platform::DesktopPlatform::MacOs => modifiers.super_key = true,
                _ => modifiers.control = true,
            },
            "ctrl" | "control" => modifiers.control = true,
            "super" | "cmd" => modifiers.super_key = true,
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            _ => return Err("key press may contain modifiers followed by one key".into()),
        }
        if tail.is_empty() {
            return Err("key press must end with a key name".into());
        }
        rest = tail;
    }
    if rest.is_empty() {
        return Err("key press must end with a key name".into());
    }
    let key = rest;
    let normalized = match key.to_ascii_lowercase().as_str() {
        "backspace" => "Named(Backspace)".to_owned(),
        "delete" => "Named(Delete)".to_owned(),
        "enter" | "return" => "Named(Enter)".to_owned(),
        "space" => "Named(Space)".to_owned(),
        "arrowleft" | "left" => "Named(ArrowLeft)".to_owned(),
        "arrowright" | "right" => "Named(ArrowRight)".to_owned(),
        "arrowup" | "up" => "Named(ArrowUp)".to_owned(),
        "arrowdown" | "down" => "Named(ArrowDown)".to_owned(),
        "home" => "Named(Home)".to_owned(),
        "end" => "Named(End)".to_owned(),
        "tab" => "Named(Tab)".to_owned(),
        "escape" | "esc" => "Named(Escape)".to_owned(),
        "pageup" => "Named(PageUp)".to_owned(),
        "pagedown" => "Named(PageDown)".to_owned(),
        "plus" => "+".to_owned(),
        _ if key.chars().count() == 1
            && matches!(
                key.to_ascii_lowercase().as_str(),
                "a" | "c" | "v" | "x" | "z" | "y"
            )
            && modifiers.is_primary() =>
        {
            key.to_lowercase()
        }
        _ if key.chars().count() == 1 && !modifiers.control && !modifiers.super_key => {
            key.to_owned()
        }
        _ => {
            return Err(format!(
                "unsupported key `{key}`; use a named editing key or one character"
            ));
        }
    };
    if modifiers.control && modifiers.super_key {
        return Err("Ctrl and Super cannot be combined in a key press".into());
    }
    Ok((normalized, modifiers))
}

#[cfg(test)]
mod tests {
    use super::parse_key_press;

    #[test]
    fn parses_plus_and_shift_plus_without_breaking_modifiers() {
        let (key, mods) = parse_key_press("+").unwrap();
        assert_eq!(key, "+");
        assert!(!mods.shift && !mods.control && !mods.alt && !mods.super_key);

        let (key, mods) = parse_key_press("Shift++").unwrap();
        assert_eq!(key, "+");
        assert!(mods.shift && !mods.control);

        let (key, mods) = parse_key_press("Plus").unwrap();
        assert_eq!(key, "+");
        assert!(!mods.shift);

        let (key, mods) = parse_key_press("Primary+A").unwrap();
        assert_eq!(key, "a");
        assert!(mods.is_primary());

        assert!(parse_key_press("Shift+").is_err());
    }
}
