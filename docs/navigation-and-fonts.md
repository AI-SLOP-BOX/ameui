# Navigation transitions and embedded fonts

## Animated pages

`NavigationStack<Route>` in `src/navigation.rs` owns route history. The view
layer helper `View::navigation_page` in `src/view/` fades a page in or out and
drops inactive pages from pointer input while keeping their layout slot. The
`inactive_offset` argument is kept for API compatibility but is currently
ignored, so pages do not slide.

Keep the outgoing and incoming pages mounted together for the duration of a
transition. `View::keyed_zstack` assigns each child the identity of its key, so
inserting the incoming page does not change the outgoing page's animation or
widget state. Other newly mounted subtrees can use
`.opacity(initial)` followed by `OpacityView::animate(duration_ms, easing)`, or
the `.transition(opacity, duration_ms, easing)` / `.fade_in(duration_ms, easing)`
/ `.fade_out(duration_ms, easing)` helpers, for the same explicit
fade-in/fade-out behavior.

```rust,ignore
let (outgoing_offset, incoming_offset) = history
    .transition_direction()
    .offsets(page_width);
let pages = history.routes().iter().enumerate().map(|(index, route)| {
    let active = index == history.current_index();
    let inactive_offset = if Some(index) == history.transition_from_index() {
        outgoing_offset
    } else {
        incoming_offset
    };
    (
        StableKey::from(
            history
                .entry_identity(index)
                .expect("every history entry has an identity"),
        ),
        build_page(route.clone()).navigation_page(
            active,
            inactive_offset,
            240,
            Easing::EaseOutCubic,
        ),
    )
});
View::keyed_zstack(pages)
```

`NavigationStack` still reports a transition direction, but the built-in
`navigation_page` helper does not currently use it for an offset animation. The
keys must remain unique among simultaneously mounted pages. Apps can prune
routes once they no longer need their page state or transition slot. See
`examples/navigation_stack.rs` for a complete,
interactive example.

When the current route should remain visible but older back pages can be
released, call `history.discard_back_history()`. It removes entries before the
current route, preserves the current route and any forward branch, and resets
the current route index to zero. Use it after an application-level retention
policy decides that old page state is no longer needed.

## Embedded custom fonts

`FontRegistry` in `src/font.rs` validates and owns font bytes. The application
returns the registry's bytes from `App::font_data()` and chooses one registered
family from `App::font_family()`. The runtime installs these fonts before its
first frame; headless `UiTestHarness` follows the same registration path.

```rust,ignore
let mut fonts = FontRegistry::default();
let families = fonts.load_font(include_bytes!("../assets/Brand-Regular.ttf"))?;

impl App for MyApp {
    fn font_family(&self) -> Option<&str> { Some(&self.font_family) }
    fn font_data(&self) -> Vec<&[u8]> { self.fonts.font_data() }
    // ...
}
```

See `examples/embedded_font.rs` for a runnable example that embeds the test
fixture font and uses its family for actual text rendering.
