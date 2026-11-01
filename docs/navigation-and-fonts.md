# Navigation transitions and embedded fonts

## Animated pages

`NavigationStack<Route>` in `src/navigation.rs` owns route history. The view
layer helper `View::navigation_page` in `src/view.rs` animates a page's offset
and opacity together and disables input while the page is inactive.

Keep the outgoing and incoming pages mounted together for the duration of a
transition. `View::keyed_zstack` assigns each child the identity of its key, so
inserting the incoming page does not change the outgoing page's animation or
widget state. `navigation_page` gives a newly mounted active page its explicit
offscreen starting offset, so the transition does not depend on rendering an
inactive frame first. It also fades incoming pages from zero opacity. Use the
logical page width as the offset. Other newly mounted subtrees can use
`View::animated_opacity_from(initial, target, duration_ms, easing)` for the same
explicit fade-in/fade-out behavior.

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

Forward navigation exits left and enters from the right; back navigation
reverses both directions. The keys must remain unique among simultaneously
mounted pages. Apps can prune routes once they no longer need their page state
or transition slot. See `examples/navigation_stack.rs` for a complete,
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
