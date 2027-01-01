use super::*;

#[test]
fn synthetic_ids_decode_back_to_view_and_row() {
    let view = ViewId(42);
    assert_eq!(
        decode_synthetic_accessibility_target(select_option_accesskit_id(view, 3)),
        Some(SyntheticAccessibilityTarget::SelectOption {
            view_id: view,
            option_index: 3,
        })
    );
    assert_eq!(
        decode_synthetic_accessibility_target(palette_query_accesskit_id(view)),
        Some(SyntheticAccessibilityTarget::PaletteQuery { view_id: view })
    );
    assert_eq!(
        decode_synthetic_accessibility_target(palette_command_accesskit_id(view, 2)),
        Some(SyntheticAccessibilityTarget::PaletteCommand {
            view_id: view,
            row_index: 2,
        })
    );
    assert_eq!(
        decode_synthetic_accessibility_target(accesskit::NodeId(1)),
        None
    );
}
