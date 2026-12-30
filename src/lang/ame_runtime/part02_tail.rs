use super::*;

pub(crate) fn apply_leaf_value_to_view_node(
    node: &mut crate::view::ViewNode,
    target_id: crate::view::ViewId,
    target: crate::retained_tree::LeafPropTarget,
    value: &Value,
) -> bool {
    if node.id == target_id {
        return match (&mut node.kind, target) {
            (
                crate::view::ViewKind::Text(text) | crate::view::ViewKind::SelectableText(text),
                crate::retained_tree::LeafPropTarget::TextContent,
            ) => {
                *text = match value {
                    Value::String(s) => s.clone(),
                    Value::Int(i) => i.to_string(),
                    Value::Float(f) => f.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => return false,
                };
                true
            }
            (
                crate::view::ViewKind::Slider {
                    value: v, min, max, ..
                },
                crate::retained_tree::LeafPropTarget::SliderValue,
            ) => {
                let next = match value {
                    Value::Float(f) => *f as f32,
                    Value::Int(i) => *i as f32,
                    _ => return false,
                };
                if !next.is_finite() {
                    return false;
                }
                *v = next.clamp(*min, *max);
                true
            }
            (
                crate::view::ViewKind::ProgressBar { value: v },
                crate::retained_tree::LeafPropTarget::ProgressBarValue,
            ) => {
                let next = match value {
                    Value::Int(i) => (*i).clamp(0, 100) as u8,
                    Value::Float(f) if f.is_finite() => f.round().clamp(0.0, 100.0) as u8,
                    _ => return false,
                };
                *v = next;
                true
            }
            (
                crate::view::ViewKind::Button { disabled, .. },
                crate::retained_tree::LeafPropTarget::ButtonDisabled,
            ) => {
                if let Value::Bool(b) = value {
                    *disabled = *b;
                    true
                } else {
                    false
                }
            }
            (
                crate::view::ViewKind::Button { tone, .. },
                crate::retained_tree::LeafPropTarget::ButtonTone,
            ) => {
                if let Value::String(s) = value {
                    *tone = match s.as_str() {
                        "primary" => crate::view::ButtonTone::Primary,
                        "secondary" | "outline" => crate::view::ButtonTone::Secondary,
                        "destructive" | "danger" => crate::view::ButtonTone::Destructive,
                        "ghost" => crate::view::ButtonTone::Ghost,
                        "overlay" => crate::view::ButtonTone::Overlay,
                        _ => return false,
                    };
                    true
                } else {
                    false
                }
            }
            (
                crate::view::ViewKind::Opacity { opacity, .. },
                crate::retained_tree::LeafPropTarget::Opacity,
            ) => {
                let next = match value {
                    Value::Float(f) => *f as f32,
                    Value::Int(i) => *i as f32,
                    _ => return false,
                };
                if !next.is_finite() {
                    return false;
                }
                *opacity = next.clamp(0.0, 1.0);
                true
            }
            _ => false,
        };
    }
    for child in &mut node.children {
        if apply_leaf_value_to_view_node(child, target_id, target, value) {
            return true;
        }
    }
    false
}
