#[test]
fn measure_help_documents_drag_flags() {
    let usage = super::measure_usage();
    assert!(usage.contains("--drag X1,Y1->X2,Y2[@N]"));
    assert!(usage.contains("--assert-region-color"));
    assert!(usage.contains("--drag-steps N"));
    assert!(usage.contains("--assert-no-overlap FIRST::SECOND"));
    assert!(usage.contains("--content-max-width PX|none"));
}

#[test]
fn help_text_matches_supported_subcommand_flags() {
    let measure = super::measure_usage();
    assert!(
        !measure.contains("--output PATH"),
        "measure --output only accepts json|summary|compact|quiet"
    );
    let visual = crate::visual::usage();
    assert!(visual.contains("--mask SPEC"));
    assert!(visual.contains("--ame FILE.ame"));
    assert!(visual.contains("--report-html PATH"));
    assert!(crate::record::usage().contains("--transparent"));
    let global = super::usage();
    assert!(global.contains("amec verify-dump DUMP.json"));
    assert!(global.contains("amec pack FILE.ame"));
    assert!(global.contains("amec record FILE.ame"));
    assert!(global.contains("amec frames DIR"));
    assert!(crate::frames::usage().contains("--min-motion F"));
    assert!(global.contains("--capability NAME"));
    assert!(global.contains("--translations FILE.ame"));
    assert!(crate::agent_cli::check_usage().contains("--lib"));
    assert!(crate::new_cmd::new_usage().contains("--display-name"));
    assert!(crate::dev::usage().contains("amec dev FILE.ame"));
}
