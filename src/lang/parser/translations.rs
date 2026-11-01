//! Localized-string table parsing for app declarations.

use super::*;

pub(super) struct ParsedTranslations {
    pub(super) locale_binding: String,
    pub(super) fallback_locale: String,
    pub(super) entries: HashMap<String, HashMap<String, String>>,
}

impl Parser {
    pub(super) fn parse_translations(&mut self) -> Result<ParsedTranslations, Diagnostic> {
        self.expect_symbol('(')?;
        self.expect_keyword("locale")?;
        self.expect_symbol(':')?;
        let locale_binding = self.take_ident("locale String binding")?;
        self.expect_symbol(',')?;
        self.expect_keyword("fallback")?;
        self.expect_symbol(':')?;
        let fallback_locale = self.take_string("fallback locale")?;
        self.expect_symbol(')')?;
        self.expect_symbol('{')?;

        let mut translations = HashMap::new();
        while !self.at_symbol('}') {
            self.expect_keyword("locale")?;
            let locale = self.take_string("locale tag")?;
            if !super::analysis::valid_locale_tag(&locale) {
                return Err(
                    self.error_here("locale tags must be 1–64 ASCII letters, digits, or hyphens")
                );
            }
            if translations.contains_key(&locale) {
                return Err(self.error_here(format!("duplicate locale `{locale}`")));
            }
            self.expect_symbol('{')?;
            let mut entries = HashMap::new();
            while !self.at_symbol('}') {
                let (key_line, key_column) = self.location();
                let key = self.take_ident("translation key")?;
                if key.len() > 128 {
                    return Err(self.error_at(
                        key_line,
                        key_column,
                        "translation keys may not exceed 128 bytes",
                    ));
                }
                self.expect_symbol(':')?;
                let value = self.take_string("translated string")?;
                self.expect_symbol(';')?;
                if entries.insert(key.clone(), value).is_some() {
                    return Err(self.error_at(
                        key_line,
                        key_column,
                        format!("duplicate translation key `{key}` in locale `{locale}`"),
                    ));
                }
            }
            self.expect_symbol('}')?;
            translations.insert(locale, entries);
        }
        self.expect_symbol('}')?;
        if !translations.contains_key(&fallback_locale) {
            return Err(self.error_here(format!(
                "fallback locale `{fallback_locale}` is not declared in translations"
            )));
        }
        Ok(ParsedTranslations {
            locale_binding,
            fallback_locale,
            entries: translations,
        })
    }
}
