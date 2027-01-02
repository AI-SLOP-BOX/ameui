pub(super) fn usage() -> String {
    "usage:\n  amec --version\n  amec new NAME --android|--ios|--web [--output DIR] [--capability NAME ...] [--package ID] [--display-name NAME] [--version-name V] [--version-code N]  (scaffold; see `amec new --help`)\n  amec fmt FILE.ame [--check]\n  amec doctor PATH... [--format json|text] [--strict-fmt] [--fix-fmt]  (batch compile + lower + bytecode + headless render + fmt check)\n  amec check FILE.ame... [--format json|text] [--dry-run --scenario FILE.json] [--translations FILE.ame] [--locales DIR] [--strict-locales] [--strict] [--lib]  (REQ-494: structured diagnostics / scenario validation; see `amec check --help`)\n  amec lsp [--stdio]
  amec schema  (REQ-494: self-describing widgets, arguments, modifiers, theme/accessibility keys as JSON)
  amec tree FILE.ame [--action NAME ...]
  amec semantic-tree FILE.ame [--scale F]
  amec measure FILE.ame [options]  (headless render + snapshot; see `amec measure --help`)
  amec record FILE.ame --out-dir DIR [--scenario FILE.json] [--fps N] [--frames N] [--width PX --height PX] [--transparent]  (headless PNG frame sequence; see `amec record --help`)
  amec suite CASES.json [--jobs N] [--format json|junit] [--artifacts DIR]  (matrix runner)
  amec trace FILE.ame [--output PATH] [--frames N] [--width PX --height PX]  (Chrome Trace / Perfetto profile with layout + paint events)
  amec visual BASELINE.png ACTUAL.png [--width PX] [--per-channel N] [--max-changed-pixels N] [--ignore-alpha] [--case NAME] [--theme THEME] [--format json|text] [--output PATH]  (pixel diff; nonzero exit on regression)
  amec frames DIR [--format json|text] [--output PATH] [--raw WxH] [--region [NAME=]X,Y,W,H] [--min-mean-luma F] [--max-clipped-white-ratio R] [--max-flicker F] [--min-motion F] [--max-black-frames N] [--max-single-color-ratio R]  (frame-sequence QC; see `amec frames --help`)
  amec snapshot --scene SCENE.json [--baseline SCENE.json] [--format json|text] [--output PATH]  (digest + caller-supplied perf report; see `amec snapshot --help`)
  amec svg FILE.ame [--output PATH] [--width PX --height PX]  (vector snapshot of painted nodes)
  amec codegen FILE.ame --target typescript|python
  amec build FILE.ame --target rust [-o OUT.rs] [--emit-app DIR] [--minimal] [--platform native|wasm32] [--manifest FILE.json]  (static view tree transpile; --minimal resolves an opt-level=z + LTO + strip + unused-asset-exclusion profile, with wasm-opt -Oz on wasm32, recorded in the manifest)
  amec build --android --direct [PROJECT_DIR] [--release] [--abi ABI ...] [--out DIR] [--skip-rust] [--minify] [--keystore FILE --key-alias ALIAS] [--unsigned]  (RFC #3354 opt-in Gradle-less APK build: cargo ndk + aapt2 + d8/R8 + zipalign -P 16 + apksigner; see `amec build --android --direct --help`)
  amec build FILE.ame --target bytecode -o OUT.amec [--minimal] [--manifest FILE.json]  (static view tree + window/theme blob; format version 1; see docs/req-204-aot.md)
  amec bundle FILE.ame --out DIR [--platform desktop|macos|windows|linux|android|ios] [--dry-run] [--version V] [--bundle-id ID] [--sign-identity ID]  (distribution bundle + packaging/signing plan + plugin manifest merge)\n  amec dev FILE.ame [--once] [--interval-ms N] [--debounce-ms N] [--iterations N]  (file-watching live reload loop preserving binding state)\n  amec export-assets FILE.ame [--output DIR]\n  amec pack FILE.ame [-o OUT.amec]\n  amec verify-dump DUMP.json  (validate a Rust-host layout dump and report quality gates)\n  amec preview FILE.ame [--watch] [--metrics] [--inspect] [--layout-motion] [--smoke FLOW.json] [--output json|text] [--timeout-ms N]\n  amec run FILE.ame\n  amec --help"
        .to_owned()
}

pub(super) fn measure_usage() -> String {
    "usage: amec measure FILE.ame [options]

Renders the app offscreen through the headless harness and prints JSON diagnostics.

Viewport and output:
  --width PX --height PX     logical viewport size (default 1280x800)
  --viewport WIDTHxHEIGHT    same as --width x --height
  --sweep-width MIN:MAX:STEP render across a width sweep
  --find-min-width MIN:MAX[:COARSE[:REFINE]]
                             find minimum passing viewport width and adjacent failing width
  --scale F                  scale factor (e.g. 2.0); repeat for multi-scale with {scale} in paths
  --bindings NAME=VALUE      inject an initial binding value; repeat for multiple
                             bindings. Scalars: true/false -> Bool, int -> Int, decimal ->
                             Float, otherwise String. JSON `[...]`/`{...}` is parsed into
                             List/Record values (quotes inside are JSON strings, e.g.
                             rows=[{id: 1, title: \"Draft\"}])
  --report-html PATH            write a self-contained offline HTML audit report
  --snapshot PATH            write a PNG capture (requires --width/--height or accepts full-page)
  --full-page / --full-bleed extend the capture beyond the viewport
  --content-max-width PX|none override centered content max width (default 1240; `none` for full width)
  --mask SPEC                   exclude rect or target selector from --baseline comparison
  --baseline PATH            compare against a stored baseline
  --approve-baseline PATH    bless the current capture as the baseline
  --diff PATH                write a diff image against the baseline
  --scroll-x X --scroll-y Y  scroll into view before capture
  --output json|summary|compact|quiet  select output format or suppress stdout
  --list-targets             REQ-494: list clickable/typable elements as JSON (label, role, bounds, value, binding)
  --translations FILE.ame    load an external .ame translation catalog
  --locales DIR              load locale catalogs from DIR
  --assets DIR               resolve app assets from DIR
  --threshold N              pixel comparison threshold (0..=255)
  --baseline-mask SPEC       alias for --mask
  --frame-count N            number of frames for --frames-dir output
  --frame-fps N              frame rate for --frames-dir output
  --frames-dir DIR           write per-frame PNGs to DIR
  --inspect, --inspect-hud   include the layout inspector HUD in the report

Interactions and assertions:
  --click LABEL|SELECTOR|at:X,Y  click a label, selector (role/name/action/binding/id), or coordinates
  --drag X1,Y1->X2,Y2[@N]    dispatch Down -> N x Move -> Up drag (optional @steps)
  --drag-steps N             default move steps for --drag without @N (1..=500)
  --drag-canvas TARGET:DX,DY[@N]  drag on a Canvas by a relative delta
  --drag-widget LABEL:DX,DY[@N]   drag a widget by a relative delta
  --drag-modifiers LIST      hold modifiers (`shift,alt,ctrl,meta`) for the preceding drag
  --drag-modifiers-at F=LIST switch modifiers at drag fraction F (0.0..=1.0, repeatable;
                             for example `0.5=shift` or `0.75=`)
  --shift / --alt            shorthand: hold Shift / Alt for the preceding --scrub or drag
  --pointer X,Y              move the pointer to coordinates
  --scroll X,Y,DX,DY         dispatch a wheel scroll event
  --tab next|previous        dispatch a Tab or Shift+Tab press
  --app-message TEXT         inject an app message
  --canvas-image NAME=PATH   bind an image file to a named Canvas slot
  --scenario PATH            execute a JSON step scenario in order (steps support
                             `modifiers`/`modifiers_at` on drag and pointer, phase-level
                             `canvas_pointer` steps, and `assert_snap_stable`)
  --scenario-dir DIR         save per-step PNGs and scenario_report.json
  --action NAME              dispatch a named action
  --type FIELD|SELECTOR=TEXT type into a field matched by placeholder or selector
  --key-press FIELD=KEY      press a key with modifiers (e.g. Notes=Primary+A)
  --assert-text TEXT|LABEL=TEXT / --assert-text-contains SUBSTRING|LABEL=SUBSTRING
                             match painted node label or accessibility name
  --assert-bounds LABEL=RECT / --assert-width-range LABEL=MIN,MAX / --assert-height-range LABEL=MIN,MAX
  --assert-region-color X,Y,W,H=#HEX[,TOL[,MIN_RATIO]]  verify region pixel color
  --assert-region-diff X,Y,W,H=MIN_RATIO  require local region change vs pre-gesture frame
                             (host app probe: `measure --app-bin`)
  --assert-region-diff-during X,Y,W,H=MIN_RATIO  require the region change during a drag step
                             (host app probe)
  --assert-no-jump MAX_PX    fail when any drag step moves more than MAX_PX
                             (host app probe; prefers host-reported target position)
  --assert-snap-stable N     advance N frames after the gesture and require them to stay
                             pixel-identical (host app probe)
  --assert-undo-coalesced N  require the gesture to add exactly N undo entries
                             (host app probe)
  --assert-undo-label PREFIX require the last undo action label to start with PREFIX
                             (host app probe)
  --assert-undo-unchanged    require the gesture to leave undo history unchanged
                             (host app probe)
  --assert-focused LABEL     expect a labeled node to hold focus
  --probe-focus-order        probe forward Tab and reverse Shift+Tab focus order
  --expect-focus-order LIST  assert comma-separated Tab focus order (and reverse order)
  --expect-reverse-focus-order LIST  assert comma-separated Shift+Tab focus order
  --assert-enabled LABEL[=true|false]
  --assert-visible LABEL[=true|false]
  --assert-focusable LABEL[=true|false]
  --assert-state NAME=VALUE  expect a bound state value
  --assert-centered[-x|-y]   centered within viewport (also --assert-centered-x and --assert-centered-y)
  --assert-aligned-x|--assert-aligned-y / --assert-gap-x|--assert-gap-y
  --assert-visual-aligned-x|--assert-visual-aligned-y  pixel-aligned pair check
  --assert-visual-center / --assert-visual-center-in-layout  visual centering check
  --assert-ink-centered / --assert-ink-centered-in-layout      ink centering check
  --assert-visual-changed / --min-changed-ratio R  require a visible change vs the previous frame
  --assert-no-overflow LABEL / --assert-no-clip LABEL / --assert-no-overlap FIRST::SECOND
                             (e.g. --assert-no-overlap Left::Right)
  --assert-stationary|--assert-motion|--assert-settled
  --track LABEL               record a label's state across interactions
  --assert-window-title TEXT --assert-cursor LABEL
  --assert-escape-delivery   verify Escape reaches the focused field
  --ime-preedit FIELD=TEXT   set IME pre-edit text
  --assert-ime-allowed true|false / --assert-ime-purpose normal|password
  --assert-ime-cursor-area X,Y,W,H / --assert-ime-in-canvas ID|*

Quality audits (results are also recorded in the JSON report):
  --assert-no-missing-glyphs    fail on `.notdef` / tofu glyphs
  --max-missing-glyphs N        allow up to N missing glyphs
  --max-low-contrast-texts N    allow up to N texts below the contrast floor
  --min-contrast-ratio R        WCAG contrast floor (default 4.5)
  --dump-a11y                   include the accessibility audit in the report
  --assert-a11y-complete        fail on unlabeled interactive controls
  --sweep-scroll [all|SEL]      scroll all or selected ScrollView/VirtualList containers
  --assert-scroll-isolated      fail if nested scroll leaks to outer or stalls before end
  --sweep-scroll-dir DIR        save a PNG for each scroll sweep step with offset/viewport/scale
  --assert-no-jitter            fail when a re-measure moves layout bounds
  --assert-touch-targets        fail on interactive controls below 44dp
  --min-touch-target PX         minimum interactive touch target size in logical px
  --assert-pixel-snapped        fail if hairlines, icons, or text bounds miss physical pixels
  --sweep-focus                 audit Tab/Shift+Tab traversal, focus ring visibility, and modal restore
  --hover LABEL|at:X,Y          move pointer over target and measure hover delta, tooltip, and jitter
  --scrub TARGET=DX             scrub a DragValue control by DX px (supports --shift / --alt)
  --gpu                         probe the headless wgpu + Vello render path
  --probe-ime                   verify IME cursor bounds & Commit/Backspace/Delete round-trip
  --ime-field LABEL             target a specific editable TextField/TextArea for --probe-ime
  --probe-render-parity         compare CPU raster vs GPU vector glyph PNG output per text/emoji node
  --probe-production            run full production gate (glyphs, jitter, a11y, render parity, IME & scroll)
  --bench-frames N              measure N consecutive frames (p50/p95/max ms)
  --bench-interaction           benchmark active interactions (--action/--drag/--sweep-scroll)
  --max-p95-ms MS               fail if --bench-frames/--bench-interaction/--sweep-scroll p95 exceeds MS
  --max-gpu-p95-ms MS           fail if --bench-frames gpu_render_p95_ms exceeds MS
  --probe-motion                step 16.67ms frames and audit 1st-frame motion/settle/teleport
  --probe-motion-frames N       step N frames (2..=120) for --probe-motion
  --probe-motion-out-dir DIR    save per-frame PNGs for --probe-motion into DIR
  --probe-microinteractions     audit hover feedback and layout jitter on interactive controls
  --assert-media-ink            fail if rendered media/SVG regions contain no visible ink
  --assert-no-scroll-dead-space fail if scroll containers leave excessive unreachable dead space
  --assert-selection-contrast   fail if selection or IME underline contrast falls below WCAG floor
  --assert-no-ellipsis          fail if visible text labels are truncated with ellipsis
  --assert-no-unexpected-multiline fail if single-line labels unexpectedly wrap across lines
  --max-unexpected-multiline N  allow up to N unexpectedly wrapped labels
  --audit-modal-occlusion       audit whether modal backdrops occlude or block expected controls
  --annotate PATH               save a PNG overlaying measured node bounding boxes
  --snapshot-state STATE[:LBL]  capture snapshot in hover, focus, or disabled state

Budgets:
  --max-click-dispatch-ms MS --max-headless-frame-ms MS
  --max-overflows N --max-clipped-text-pixels N --max-changed-ratio R
  --sample-ms MS --theme light|dark|both --system-theme dark|light --window-focused true|false
  --change-scale F --pinch-zoom F --drop-file PATH --ink-center-tolerance PX
  --center-tolerance PX --bounds-tolerance PX --alignment-tolerance PX
  --gap-tolerance PX --overlap-tolerance PX --stationary-tolerance PX
  --motion-tolerance PX --settled-tolerance PX --visual-center-tolerance PX"
        .to_owned()
}

#[cfg(test)]
mod main_thread_tests {
    use super::super::runs_native_window;

    #[test]
    fn measure_help_documents_every_quality_audit_flag() {
        let help = super::measure_usage();
        let source = include_str!("measure/quality_audits_flags.rs");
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
            include_str!("measure/args_parse.rs"),
            include_str!("measure/args_parse/interactions.rs"),
            include_str!("measure/args_parse/layout_assertions.rs"),
            include_str!("measure/args.rs"),
            include_str!("measure/ime_flags.rs"),
            include_str!("measure/quality_audits.rs"),
            include_str!("measure/theme_override.rs"),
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
}

#[cfg(test)]
mod drag_cli_tests {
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
}
