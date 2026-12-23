# `.ame` Language Quickstart

A scannable entry point for reading and writing `.ame` UI files before diving
into the full 2,168-line specification in [docs/ame-language.md](ame-language.md).

## Minimal `.ame` app

```ame
app AssertTextProbe {
  window { title: "Assert text probe" size: 480, 320 min_size: 320, 240 }
  theme dark;
  view {
    VStack(spacing: 8) {
      Text("Hello from AmeUI")
    }
  }
}
```

Validate and inspect it headlessly:

```sh
cargo run --bin amec -- check app.ame
cargo run --bin amec -- tree app.ame
cargo run --bin amec -- measure app.ame
```

## Notes on selected widgets & layout (verified in repo docs)

- **`VStack` / `ZStack` / alignment**: `ZStack` children with absolute fill center their content by default; `.align(start)` pins to the top-left, while regular-flow `.align(center)` preserves stretch. `align_items: baseline` aligns mixed-size text (e.g. Japanese + Latin) on one baseline (`ACCEPTANCE.md`, REQ-712).
- **`Markdown(template)`**: inline `**strong**`, `*emphasis*`, `` `code` ``, and `[label](target)` spans in a single wrapping text node. Block syntax and nested markup are not interpreted, and links are styled rather than auto-launched (`docs/ame-language.md:709-713`).
- **`theme` tokens**: `selection`, `focus_ring`, `accent_hover`, `accent_pressed`, and `accent_text` can be overridden from `.ame` (`ACCEPTANCE.md`, REQ-711).
- **Locale formatting**: numeric and date/time values format per locale (e.g. Japanese, German, English) (`ACCEPTANCE.md`, REQ-695).
- **Lazy virtual lists (`lazy: true`)**: rely on a host-pushed window and are skipped by `scripts/check_examples.sh`'s headless `measure` pass.

## Starter examples in `examples/`

- `examples/host_bound_counter.ame` (headless counter)
- `examples/ame_capabilities.ame`
- `examples/ame_keyed_catalog.ame`
- `examples/workspace_catalog.ame`
- `examples/localized_settings.ame`
- `examples/file_drop_zone.ame`
- `examples/overlay_dialog.ame`
- `examples/ame_expressions.ame`
- `examples/raster_studio.ame`
- `examples/slider_style.ame` (passes `--assert-a11y-complete`)
- `examples/table_column_widths.ame` (passes `--sweep-scroll --assert-no-jitter`)

## Next reading

- Full grammar, semantics & compiler pipeline: [docs/ame-language.md](ame-language.md)
- First commands & editor LSP setup: [docs/getting-started.md](getting-started.md)
- `amec` CLI flags & audits: [docs/cli-reference.md](cli-reference.md)
