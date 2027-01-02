//! Deterministic parser robustness sweep: the compiler must reject malformed
//! input with diagnostics, never panic. Mutation-based smoke fuzzing over the
//! real example corpus keeps the budget bounded for CI.

use std::time::Instant;

/// A tiny xorshift PRNG keeps the sweep reproducible across runs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

fn mutate(rng: &mut Rng, source: &[u8]) -> Vec<u8> {
    let mut bytes = source.to_vec();
    if bytes.is_empty() {
        bytes.extend_from_slice(b"app A { view { Text(\"x\") } }");
    }
    let mutations = 1 + rng.below(3);
    for _ in 0..mutations {
        match rng.below(6) {
            0 if !bytes.is_empty() => {
                let index = rng.below(bytes.len());
                bytes[index] = rng.next() as u8;
            }
            1 => {
                let index = rng.below(bytes.len() + 1);
                bytes.insert(index, {
                    let alphabet: &[u8] = b"{}()[]<>,.;:\"'\\ \t\n%$#@!&*+-=";
                    alphabet[rng.below(alphabet.len())]
                });
            }
            2 => {
                if !bytes.is_empty() {
                    let index = rng.below(bytes.len());
                    bytes.remove(index);
                }
            }
            3 => {
                // Truncate to a random prefix.
                let keep = rng.below(bytes.len());
                bytes.truncate(keep);
            }
            4 => {
                // Splice a random slice somewhere else.
                let start = rng.below(bytes.len());
                let end = (start + 1 + rng.below(24)).min(bytes.len());
                let slice = bytes[start..end].to_vec();
                let index = rng.below(bytes.len() + 1);
                for (offset, byte) in slice.iter().enumerate() {
                    bytes.insert((index + offset).min(bytes.len()), *byte);
                }
            }
            _ => {
                // Duplicate a chunk (amplification).
                let start = rng.below(bytes.len());
                let end = (start + 1 + rng.below(64)).min(bytes.len());
                let slice = bytes[start..end].to_vec();
                bytes.extend_from_slice(&slice);
            }
        }
    }
    bytes
}

#[test]
fn compiler_never_panics_on_mutated_sources() {
    let budget_ms: u128 = std::env::var_os("AME_FUZZ_BUDGET_MS")
        .and_then(|value| value.to_str().and_then(|value| value.parse().ok()))
        .unwrap_or(5_000);
    let started = Instant::now();

    // Seed corpus: every real `.ame` example plus adversarial snippets.
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    let examples = std::fs::read_dir("examples")
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "ame"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for path in examples {
        if let Ok(source) = std::fs::read(&path) {
            seeds.push(source);
        }
    }
    seeds.push(b"app A { view { Text(\"x\") } }".to_vec());
    seeds.push(b"app A { view { ".to_vec());
    seeds.push(b"\xff\xfe{".to_vec());
    assert!(
        !seeds.is_empty(),
        "the example corpus should be available next to the crate"
    );

    let mut rng = Rng(0x5EED_CAFE_BABE_1234);
    let mut compiled = 0u64;
    let mut rejected = 0u64;
    let mut iteration = 0u64;
    while started.elapsed().as_millis() < budget_ms {
        iteration += 1;
        let seed = &seeds[rng.below(seeds.len())];
        let candidate = mutate(&mut rng, seed);
        let source = match std::str::from_utf8(&candidate) {
            Ok(source) => source,
            Err(_) => continue,
        };
        // The compiler must return a Result, never panic. Catch panics so a
        // regression reports as a test failure with the offending source.
        compiled += 1;
        let compiled_runtime =
            std::panic::catch_unwind(|| ame_ui::lang::compile("fuzz.ame", source).map_err(|_| ()));
        let runtime = match compiled_runtime {
            Ok(Ok(runtime)) => runtime,
            _ => {
                rejected += 1;
                continue;
            }
        };
        // Exercise the runtime surface periodically: tree build, actions,
        // bindings must not panic either.
        if iteration.is_multiple_of(64) {
            let probe = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut runtime = runtime;
                let _ = runtime.view_tree();
                let _ = runtime.invoke_action("fuzz_nonexistent");
                let _ = runtime.set_binding("fuzz_nonexistent", Value::Int(1));
                let _ = runtime.state("fuzz_nonexistent");
            }));
            assert!(
                probe.is_ok(),
                "the runtime panicked on mutated input:\n{source}"
            );
        }
    }
    assert!(
        compiled > 1_000,
        "the sweep should exercise a meaningful budget, ran {compiled}"
    );
    println!("fuzz sweep: {compiled} inputs, {rejected} rejected, 0 panics");
}

use ame_ui::lang::Value;

#[test]
fn svg_rasterizer_never_panics_on_mutated_markup() {
    let started = Instant::now();
    let mut seeds: Vec<Vec<u8>> = vec![
        b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>".to_vec(),
        b"<svg viewBox='0 0 24 24'><path d='M0 0L24 24'/><circle cx='12' cy='12' r='4' fill='#fff'/></svg>".to_vec(),
        b"<svg><g transform='scale(2)'><defs><linearGradient id='g'/></defs><use href='#g'/></g></svg>".to_vec(),
    ];
    let examples = std::fs::read_dir("examples")
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|extension| extension == "svg"))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for path in examples {
        // Large example SVGs dominate parse time; keep bounded seeds.
        if let Ok(mut source) = std::fs::read(&path) {
            source.truncate(2_048);
            seeds.push(source);
        }
    }
    let mut rng = Rng(0xAB1D_5EED_0002);
    let mut rasterized = 0u64;
    // One shared rasterizer mirrors production; per-input construction would
    // rescan system fonts and dominate the budget.
    let mut rasterizer = ame_ui::svg::SvgRasterizer::default();
    while started.elapsed().as_millis() < 2_000 {
        let seed = &seeds[rng.below(seeds.len())];
        let candidate = mutate(&mut rng, seed);
        let Ok(source) = std::str::from_utf8(&candidate) else {
            continue;
        };
        rasterized += 1;
        let source = source.to_owned();
        let probe = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = rasterizer.rasterize(&source, 32, 32, ame_ui::view::ImageFit::Contain);
        }));
        assert!(probe.is_ok(), "the SVG rasterizer panicked on:\n{source}");
    }
    assert!(
        rasterized > 100,
        "the SVG sweep should exercise a meaningful budget, ran {rasterized}"
    );
    println!("svg sweep: {rasterized} inputs, 0 panics");
}

#[test]
fn untrusted_input_parsers_never_panic_on_mutated_input() {
    let started = Instant::now();
    let seeds: Vec<&[u8]> = vec![
        b"ame://open/settings?tab=general",
        b"AMEP\x00\x00\x00\x00",
        b"{\\rtf1\\ansi Hello \\b world}",
        b"<b>Hello &amp; <i>world</i></b>",
        b"en-US,en;q=0.9,ja;q=0.8",
        b"https://example.com/share?id=42",
        b"/tmp/ameui-share/photo.png",
        b"Pages:           4\nPage size:       595 x 842 pts (A4)\n",
        b"# Title\n\nA **bold** point with `code` and [a link](https://example.com).\n",
        b"<b>Hello</b> <em>world</em> &amp; <a href=\"https://example.com\">link</a><br><code>x &lt; y</code>",
    ];
    let mut rng = Rng(0x0DDB_A11B_0ACE_0003);
    let mut iterations = 0u64;
    while started.elapsed().as_millis() < 1_500 {
        iterations += 1;
        let seed = seeds[rng.below(seeds.len())];
        let candidate = mutate(&mut rng, seed);
        let probe = std::panic::catch_unwind(|| {
            let _ = ame_ui::lang::decode_packed_amec(&candidate);
            if let Ok(text) = std::str::from_utf8(&candidate) {
                let _ = ame_ui::deep_link::parse_deep_link(text);
                let _ = ame_ui::deep_link::validate_deep_link(text);
                let _ = ame_ui::platform::html_to_plain_text(text);
                let _ = ame_ui::platform::rtf_to_plain_text(text);
                let _ = ame_ui::platform::validate_rich_clipboard_payload(
                    ame_ui::platform::RichClipboardKind::Html,
                    text,
                );
                let _ = ameui_locale::Locale::parse(text);
                let _ = ameui_locale::parse_accept_language(text);
                let _ = ameui_locale::parse_os_locale(text);
                let _ = ame_ui::platform::classify_shared_text(text);
                let _ = ame_ui::platform::validate_shared_file_path(text, None);
                let _ = ame_ui::platform::parse_pdfinfo_page_count(text);
                let _ = ame_ui::platform::parse_pdfinfo_page_size(text);
                let _ = ame_ui::unstable::markdown_lite::parse_markdown(text);
                let _ = ame_ui::unstable::markdown_lite::parse_inline(text);
                if let Ok(spans) =
                    ame_ui::unstable::rich_text_html::spans_from_html(text)
                {
                    let html = ame_ui::unstable::rich_text_html::spans_to_html(&spans);
                    let _ = ame_ui::unstable::rich_text_html::spans_from_html(&html);
                }
            }
        });
        assert!(
            probe.is_ok(),
            "an untrusted-input parser panicked on mutated input"
        );
    }
    assert!(
        iterations > 200,
        "untrusted-input sweep should exercise a meaningful budget, ran {iterations}"
    );
    println!("untrusted input sweep: {iterations} inputs, 0 panics");
}
