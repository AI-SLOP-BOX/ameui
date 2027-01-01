use super::*;

#[test]
fn dark_and_light_themes_resolve_distinct_interactive_states() {
    for theme in [Theme::dark(), Theme::light()] {
        let rest = theme.interactive_state_style(InteractiveState::Rest);
        let hover = theme.interactive_state_style(InteractiveState::Hover);
        let pressed = theme.interactive_state_style(InteractiveState::Pressed);
        let focused = theme.interactive_state_style(InteractiveState::Focused);
        let disabled = theme.interactive_state_style(InteractiveState::Disabled);

        assert_ne!(rest.background, hover.background);
        assert_ne!(hover.background, pressed.background);
        assert_ne!(rest.border, focused.border);
        assert_ne!(rest.foreground, disabled.foreground);

        assert_eq!(rest.elevation_delta, 0.0);
        assert_eq!(hover.elevation_delta, 1.0);
        assert_eq!(pressed.elevation_delta, -1.0);
        assert_eq!(focused.elevation_delta, 1.0);
        assert_eq!(disabled.elevation_delta, 0.0);

        assert_eq!(pressed.transition_ms, 70);
        assert_eq!(hover.transition_ms, 140);
        assert_eq!(focused.transition_ms, 140);
        assert_eq!(disabled.transition_ms, 0);
    }
}

#[test]
fn all_roles_share_elevation_timing_and_focus_ring() {
    for theme in [Theme::dark(), Theme::light()] {
        for role in [
            InteractiveRole::Primary,
            InteractiveRole::Secondary,
            InteractiveRole::Destructive,
            InteractiveRole::Input,
        ] {
            let rest = theme.interactive_state_style_for(role, InteractiveState::Rest);
            let hover = theme.interactive_state_style_for(role, InteractiveState::Hover);
            let pressed = theme.interactive_state_style_for(role, InteractiveState::Pressed);
            let focused = theme.interactive_state_style_for(role, InteractiveState::Focused);
            let disabled = theme.interactive_state_style_for(role, InteractiveState::Disabled);

            assert_eq!(focused.border, theme.focus_ring);
            assert_eq!(disabled.background, theme.disabled_button);
            assert_eq!(disabled.foreground, theme.disabled_text);
            assert_eq!(disabled.transition_ms, 0);
            assert_eq!(rest.elevation_delta, 0.0);
            assert_eq!(hover.elevation_delta, 1.0);
            assert_eq!(pressed.elevation_delta, -1.0);
            assert_eq!(pressed.transition_ms, 70);
            assert_eq!(hover.transition_ms, 140);
        }
        assert_eq!(
            theme
                .interactive_state_style_for(InteractiveRole::Input, InteractiveState::Rest)
                .border,
            theme.input_border
        );
    }
}

#[test]
fn interactive_state_timing_matches_shared_motion_tokens() {
    let motion = crate::anim_foundation::MotionTokens::shared();
    let theme = Theme::dark();
    assert_eq!(
        theme
            .interactive_state_style(InteractiveState::Pressed)
            .transition_ms,
        motion.fast.duration_ms()
    );
    assert_eq!(
        theme
            .interactive_state_style(InteractiveState::Hover)
            .transition_ms,
        motion.normal.duration_ms()
    );
    assert_eq!(
        theme
            .interactive_state_style(InteractiveState::Focused)
            .transition_ms,
        motion.normal.duration_ms()
    );
}
