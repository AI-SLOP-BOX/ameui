//! Configurable font fallback chain and system emoji font policy (#952).
//!
//! Allows multilingual applications to specify an ordered list of fallback font
//! families and whether color emoji fonts should be preferred over monochrome
//! glyphs.

use std::sync::RwLock;

/// Preference for resolving emoji glyphs when multiple fonts match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiFontPolicy {
    /// Follow the host operating system's default emoji presentation.
    #[default]
    SystemDefault,
    /// Prefer color emoji fonts (e.g. Apple Color Emoji, Segoe UI Emoji, Noto Color Emoji).
    PreferColor,
    /// Prefer monochrome outline glyphs when available.
    PreferMonochrome,
}

/// App-level font fallback chain and emoji rendering configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontFallbackConfig {
    /// Ordered list of fallback font family names (trimmed, non-empty, deduplicated).
    pub families: Vec<String>,
    /// Policy for selecting color vs. monochrome emoji fonts.
    pub emoji_policy: EmojiFontPolicy,
}

impl FontFallbackConfig {
    /// Build a normalized fallback config by trimming whitespace, dropping empty
    /// entries, and removing case-insensitive duplicates while preserving order.
    pub fn new<I, S>(families: I, emoji_policy: EmojiFontPolicy) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut normalized: Vec<String> = Vec::new();
        for family in families {
            let trimmed = family.as_ref().trim();
            if trimmed.is_empty() {
                continue;
            }
            if !normalized
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(trimmed))
            {
                normalized.push(trimmed.to_owned());
            }
        }
        Self {
            families: normalized,
            emoji_policy,
        }
    }
}

static FONT_FALLBACK_CONFIG: RwLock<FontFallbackConfig> = RwLock::new(FontFallbackConfig {
    families: Vec::new(),
    emoji_policy: EmojiFontPolicy::SystemDefault,
});

/// Returns the active font fallback configuration.
pub fn font_fallback_config() -> FontFallbackConfig {
    FONT_FALLBACK_CONFIG
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Updates the active font fallback configuration (normalizing family names).
pub fn set_font_fallback_config(config: FontFallbackConfig) {
    if let Ok(mut guard) = FONT_FALLBACK_CONFIG.write() {
        *guard = FontFallbackConfig::new(config.families, config.emoji_policy);
    }
}

/// Resets the font fallback configuration back to empty / `SystemDefault`.
pub fn reset_font_fallback_config() {
    set_font_fallback_config(FontFallbackConfig::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn normalizes_fallback_chain_and_stores_emoji_policy() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_font_fallback_config();
        assert!(font_fallback_config().families.is_empty());
        assert_eq!(
            font_fallback_config().emoji_policy,
            EmojiFontPolicy::SystemDefault
        );

        let cfg = FontFallbackConfig::new(
            [
                "  Noto Sans CJK JP ",
                "",
                "noto sans cjk jp",
                "Noto Sans Arabic",
                "   ",
            ],
            EmojiFontPolicy::PreferColor,
        );
        assert_eq!(
            cfg.families,
            vec![
                "Noto Sans CJK JP".to_owned(),
                "Noto Sans Arabic".to_owned()
            ]
        );
        set_font_fallback_config(cfg);

        let current = font_fallback_config();
        assert_eq!(current.families.len(), 2);
        assert_eq!(current.emoji_policy, EmojiFontPolicy::PreferColor);

        reset_font_fallback_config();
    }
}
