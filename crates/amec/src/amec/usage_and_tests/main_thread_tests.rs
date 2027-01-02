use super::super::runs_native_window;

#[test]
fn measure_help_documents_every_quality_audit_flag() {
    let help = super::measure_usage();
    let source = include_str!("../measure/quality_audits_flags.rs");
    let mut flags: Vec<&str> = source
        .match_indices("\"--")
        .filter_map(|(index, _)| {
            let rest = &source[index + 1..];
            let end = rest.find('"')?;
            let flag = &rest[..end];
            (flag.len() > 2
                && flag
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'))
            .then_some(flag)
        })
        .collect();
    flags.sort_unstable();
    flags.dedup();
    assert!(
        flags.len() >= 10,
        "expected at least the ten audit flags, parsed {}",
        flags.len()
    );
    for flag in flags {
        assert!(help.contains(flag), "amec measure --help is missing {flag}");
    }
}

#[test]
fn measure_help_documents_every_supported_measure_flag() {
    let help = super::measure_usage();
    let sources = [
        include_str!("../measure/args_parse.rs"),
        include_str!("../measure/args_parse/interactions.rs"),
        include_str!("../measure/args_parse/layout_assertions.rs"),
        include_str!("../measure/args.rs"),
        include_str!("../measure/ime_flags.rs"),
        include_str!("../measure/quality_audits.rs"),
        include_str!("../measure/theme_override.rs"),
    ];
    let mut flags: Vec<String> = Vec::new();
    for source in sources {
        let source = source.split("#[cfg(test)]").next().unwrap_or(source);
        for (index, _) in source.match_indices("\"--") {
            let rest = &source[index + 1..];
            let Some(end) = rest.find('"') else { continue };
            let flag = &rest[..end];
            if flag.len() > 2
                && flag
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
            {
                flags.push(flag.to_owned());
            }
        }
    }
    flags.sort();
    flags.dedup();
    assert!(
        flags.len() >= 80,
        "expected 80+ measure flags, parsed {}",
        flags.len()
    );
    for flag in flags {
        assert!(
            help.contains(flag.as_str()),
            "amec measure --help is missing {flag}"
        );
    }
}

#[test]
fn native_window_commands_stay_on_the_main_thread() {
    assert!(runs_native_window(Some("run")));
    assert!(runs_native_window(Some("preview")));
    for command in [
        None,
        Some("measure"),
        Some("check"),
        Some("record"),
        Some("--help"),
    ] {
        assert!(
            !runs_native_window(command),
            "{command:?} must use the worker"
        );
    }
}
