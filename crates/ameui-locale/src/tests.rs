use super::*;

fn locale(tag: &str) -> Locale {
    Locale::parse(tag).expect("test tag parses")
}

fn catalog(tag: &str, entries: &[(&str, &str)]) -> TranslationCatalog<String> {
    TranslationCatalog {
        locale: locale(tag),
        entries: entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

#[test]
fn locale_parse_normalizes_bcp47_and_os_spellings() {
    assert_eq!(locale("ja_JP.UTF-8").to_tag(), "ja-JP");
    assert_eq!(locale("EN-us").to_tag(), "en-US");
    assert_eq!(locale("en_US.UTF-8@euro").to_tag(), "en-US");
    assert_eq!(locale(" fil ").to_tag(), "fil");
    let zh = locale("zh-Hant-TW");
    assert_eq!(zh.language(), "zh");
    assert_eq!(zh.script(), Some("Hant"));
    assert_eq!(zh.region(), Some("TW"));
    assert_eq!(locale("sr_Latn_RS").to_tag(), "sr-Latn-RS");
    assert_eq!(locale("zh-Hans").to_tag(), "zh-Hans");
    assert!(locale("*").is_wildcard());
    assert_eq!(locale("*").to_tag(), Locale::WILDCARD_TAG);

    for invalid in ["", "  ", "C", "POSIX", "C.UTF-8", "123", "!!", "-en"] {
        assert_eq!(Locale::parse(invalid), None, "{invalid} must be rejected");
    }
    assert_eq!(locale("en-US").without_region(), Some(locale("en")));
    assert_eq!(locale("en").without_region(), None);
    assert_eq!(locale("zh-Hant-TW").language_only(), locale("zh"));
}

#[test]
fn parse_accept_language_orders_by_quality_and_drops_unusable_entries() {
    let header = "fr-CA;q=0.9, en-US;q=0.91, ja;q=1.000, de;q=0, zh-Hant;q=0.501, fr;q=0.8";
    let tags: Vec<String> = parse_accept_language(header)
        .iter()
        .map(Locale::to_tag)
        .collect();
    assert_eq!(tags, ["ja", "en-US", "fr-CA", "fr", "zh-Hant"]);

    // Precision and validity are exact; bad q values never win by accident.
    let tags: Vec<String> =
        parse_accept_language("en;q=1.5, fr;q=abc, de;q=0.1234, ja;q=0.901, zh;q=0.91")
            .iter()
            .map(Locale::to_tag)
            .collect();
    assert_eq!(tags, ["zh", "ja"]);
    // Equal quality keeps header order; a repeated tag keeps its best q.
    let tags: Vec<String> = parse_accept_language("en;q=0.3, en-US, en;q=0.9, fr")
        .iter()
        .map(Locale::to_tag)
        .collect();
    assert_eq!(tags, ["en-US", "fr", "en"]);
    assert!(parse_accept_language("").is_empty());
    assert!(parse_accept_language(" , ;q=0.5").is_empty());
}

#[test]
fn negotiate_prefers_exact_then_prefix_then_default() {
    let available = [
        locale("en-US"),
        locale("en"),
        locale("ja-JP"),
        locale("zh-Hant"),
    ];
    let default = locale("fr");

    // Exact wins even when a later preference also has an available match.
    assert_eq!(
        negotiate(
            &[locale("ja-JP"), locale("en")],
            &available,
            default.clone()
        ),
        locale("ja-JP")
    );
    // Region-stripped base beats a same-language sibling region.
    assert_eq!(
        negotiate(&[locale("en-GB")], &available, default.clone()),
        locale("en")
    );
    // A generic request may still select a concrete regional catalog.
    assert_eq!(
        negotiate(&[locale("ja")], &available, default.clone()),
        locale("ja-JP")
    );
    // Script prefix, and a script-stripped ancestor over a different script.
    assert_eq!(
        negotiate(&[locale("zh-Hant-TW")], &available, default.clone()),
        locale("zh-Hant")
    );
    assert_eq!(
        negotiate(&[locale("zh-Hans")], &available, default.clone()),
        locale("zh-Hant")
    );
    // Nothing matches → declared default, even when default is not in the set.
    assert_eq!(
        negotiate(&[locale("de-DE")], &available, default.clone()),
        locale("fr")
    );
    assert_eq!(negotiate(&[], &available, default.clone()), locale("fr"));
    assert_eq!(negotiate(&[locale("en")], &[], locale("fr")), locale("fr"));
    // Wildcard takes the first available catalog; q=0 entries were already
    // dropped by parse_accept_language.
    assert_eq!(
        negotiate(
            &parse_accept_language("de;q=0,*;q=0.5,en;q=0.1"),
            &available,
            default
        ),
        locale("en-US")
    );
}

#[test]
fn fallback_chain_is_exact_prefix_default_and_deduplicated() {
    let available = [locale("ja-JP"), locale("ja"), locale("zh"), locale("en")];
    let default = locale("en");
    assert_eq!(
        fallback_chain(&locale("ja-JP"), &available, &default),
        [locale("ja-JP"), locale("ja"), locale("en")]
    );
    // Only catalogs that exist are ancestors; the default is always last.
    let narrow = [locale("ja-JP"), locale("en")];
    assert_eq!(
        fallback_chain(&locale("ja-JP"), &narrow, &default),
        [locale("ja-JP"), locale("en")]
    );
    assert_eq!(
        fallback_chain(&locale("zh-Hant-TW"), &available, &default),
        [locale("zh"), locale("en")]
    );
    // A missing locale contributes no ancestors: default only.
    assert_eq!(
        fallback_chain(&locale("de-DE"), &available, &default),
        [locale("en")]
    );
    // Sibling regions are not ancestors of the chain.
    let siblings = [locale("en-US"), locale("en-GB"), locale("en")];
    assert_eq!(
        fallback_chain(&locale("en-AU"), &siblings, &default),
        [locale("en")]
    );
    assert_eq!(
        fallback_chain(&locale("*"), &available, &default),
        [locale("en")]
    );
}

#[test]
fn os_locale_discovery_uses_priority_and_skips_placeholders() {
    let discovered =
        discover_os_locale(["C", "POSIX", "ja_JP.UTF-8", "en-US"]).expect("a real locale exists");
    assert_eq!(discovered, locale("ja-JP"));
    // A colon-separated LANGUAGE list is a priority list, not one locale.
    assert_eq!(discover_os_locale(["de:fr_FR", "en"]), Some(locale("de")));
    assert_eq!(
        discover_os_locale(["*:C.UTF-8", "zh-Hant-TW"]),
        Some(locale("zh-Hant-TW"))
    );
    assert_eq!(discover_os_locale(["", "C", "POSIX"]), None);
    assert_eq!(
        OS_LOCALE_ENV_KEYS,
        ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
    );

    let from_env = discover_os_locale_from_env(|key| match key {
        "LC_ALL" => Some("C".to_owned()),
        "LANG" => Some("fr_CA.UTF-8".to_owned()),
        _ => None,
    })
    .expect("host supplied a locale");
    assert_eq!(from_env, locale("fr-CA"));
    assert_eq!(discover_os_locale_from_env(|_| None), None);
}

#[test]
fn live_switch_reresolves_translation_catalogs() {
    let default = locale("en");
    let mut catalogs = TranslationCatalogs::new(
        vec![
            catalog("en", &[("greeting", "Hello"), ("save", "Save")]),
            // `ja-JP` has no `save` entry: key lookup must fall back to `en`.
            catalog("ja-JP", &[("greeting", "こんにちは")]),
            catalog("fr", &[("greeting", "Bonjour"), ("save", "Enregistrer")]),
        ],
        default.clone(),
        std::slice::from_ref(&default),
    );

    assert_eq!(catalogs.active_locale(), &default);
    assert_eq!(catalogs.generation(), 0);
    assert_eq!(
        catalogs.resolve("greeting").map(String::as_str),
        Some("Hello")
    );
    let initial = catalogs.resolve_with("greeting").expect("key exists");
    assert_eq!(initial.locale, &default);
    assert_eq!(initial.generation, 0);

    // An OS/user switch to a generic `ja` negotiates the `ja-JP` catalog;
    // every key is re-resolved against the new active locale.
    let outcome = catalogs.switch(&parse_accept_language("ja;q=0.9,en;q=0.2"));
    assert!(outcome.changed);
    assert_eq!(outcome.from, locale("en"));
    assert_eq!(outcome.to, locale("ja-JP"));
    assert_eq!(outcome.generation, 1);
    assert_eq!(catalogs.active_locale(), &outcome.to);
    assert_eq!(
        catalogs.resolve("greeting").map(String::as_str),
        Some("こんにちは")
    );
    assert_eq!(
        catalogs
            .resolve_with("greeting")
            .expect("key exists")
            .locale,
        &locale("ja-JP")
    );
    assert_eq!(catalogs.resolve("save").map(String::as_str), Some("Save"));
    assert_eq!(
        catalogs.resolve_with("save").expect("fallback key").locale,
        &default
    );

    // Switching to an unavailable language falls back to the default and
    // re-resolves stale strings again.
    let outcome = catalogs.switch(&[locale("de-DE")]);
    assert_eq!(outcome.to, locale("en"));
    assert_eq!(outcome.generation, 2);
    assert_eq!(
        catalogs.resolve("greeting").map(String::as_str),
        Some("Hello")
    );

    // A repeated switch still records a new resolution generation, but is
    // not reported as a locale change.
    let outcome = catalogs.switch(&[]);
    assert!(!outcome.changed);
    assert_eq!(outcome.to, locale("en"));
    assert_eq!(outcome.generation, 3);
    assert_eq!(
        catalogs.resolve("greeting").map(String::as_str),
        Some("Hello")
    );
    assert_eq!(catalogs.resolve("missing"), None);
}

#[test]
fn rtl_detection_covers_sorani_kurdish_and_rohingya_script() {
    assert!(is_rtl_locale(&locale("ckb")));
    assert!(is_rtl_locale(&locale("rhg-Rohg")));
    assert!(!is_rtl_locale(&locale("en-US")));
}

#[test]
fn locale_parse_ignores_bcp47_extensions_and_private_use_subtags() {
    assert_eq!(locale("en-u-ca-gregory").to_tag(), "en");
    assert_eq!(locale("fr-u-ca-gregory").to_tag(), "fr");
    assert_eq!(locale("zh-u-nu-hanidec").to_tag(), "zh");
    assert_eq!(locale("en-x-private").to_tag(), "en");
    assert_eq!(locale("zh-Hant-TW-u-ca-gregory").to_tag(), "zh-Hant-TW");
    assert_eq!(
        parse_accept_language("fr-u-ca-gregory;q=0.9, en-x-foo;q=0.5")
            .iter()
            .map(Locale::to_tag)
            .collect::<Vec<_>>(),
        ["fr", "en"]
    );
    assert_eq!(
        discover_os_locale(["fr-u-ca-gregory", "en-US"]),
        Some(locale("fr"))
    );
    let available = [locale("fr-CA"), locale("fr"), locale("en")];
    assert_eq!(
        negotiate(&[locale("fr-u-ca-gregory")], &available, locale("en")),
        locale("fr")
    );
}
