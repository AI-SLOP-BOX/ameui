use std::collections::{HashMap, HashSet};

use super::*;

/// Semantic GUI lint diagnostic reported by `AmeRuntime::check_gui_lints`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuiLintDiagnostic {
    pub code: &'static str,
    pub message: String,
    pub strict_only: bool,
}

impl AmeRuntime {
    /// Inspect the lowered view tree and components for common "compiles/passes
    /// check, broken GUI" traps:
    /// 1. `Select(binding)` static options vs `If(binding == "...")` literal mismatch.
    /// 2. Raw `Select` key displayed via `Caption("{binding}")` / `Text("{binding}")` etc.
    /// 3. When `strict == true`, visible non-i18n literals in `Text`/`Caption`/`Button`/`Badge`
    ///    inside apps that use `{t.*}` localization.
    pub fn check_gui_lints(&self, strict: bool) -> Vec<GuiLintDiagnostic> {
        let mut select_option_ids = self.select_option_ids.clone();
        for component in self.components.values() {
            list_binding::collect_select_option_ids(&component.body, &mut select_option_ids);
        }

        let is_localized_app = strict
            && (!self.translations.is_empty()
                || widget_uses_t_interpolation(&self.view)
                || self
                    .components
                    .values()
                    .any(|component| widget_uses_t_interpolation(&component.body)));

        let mut diagnostics = Vec::new();
        let mut seen = HashSet::new();

        lint_widget_tree(
            &self.view,
            &select_option_ids,
            is_localized_app,
            &mut diagnostics,
            &mut seen,
        );
        for component in self.components.values() {
            lint_widget_tree(
                &component.body,
                &select_option_ids,
                is_localized_app,
                &mut diagnostics,
                &mut seen,
            );
        }

        diagnostics
    }
}

fn push_unique(
    diagnostics: &mut Vec<GuiLintDiagnostic>,
    seen: &mut HashSet<(&'static str, String)>,
    code: &'static str,
    message: String,
    strict_only: bool,
) {
    if seen.insert((code, message.clone())) {
        diagnostics.push(GuiLintDiagnostic {
            code,
            message,
            strict_only,
        });
    }
}

fn lint_widget_tree(
    root: &Widget,
    select_option_ids: &HashMap<String, Vec<String>>,
    check_non_i18n_literals: bool,
    diagnostics: &mut Vec<GuiLintDiagnostic>,
    seen: &mut HashSet<(&'static str, String)>,
) {
    let mut stack = vec![root];
    while let Some(widget) = stack.pop() {
        if let Widget::If { condition, .. } = widget {
            lint_if_condition(condition, select_option_ids, diagnostics, seen);
        }

        if let Widget::ComponentCall {
            name, arguments, ..
        } = widget
        {
            for (arg_name, expr) in arguments {
                if let Expr::Literal(Value::String(s)) = expr
                    && let Some(placeholder) = single_template_placeholder(s)
                {
                    push_unique(
                        diagnostics,
                        seen,
                        "literal_template_in_component_arg",
                        format!(
                            "component `{name}` argument `{arg_name}` passes literal template `\"{s}\"`; pass `{placeholder}` directly or bind it as an expression so it is not rendered verbatim"
                        ),
                        false,
                    );
                }
            }
        }

        if let Widget::Stack {
            axis: StackAxis::Horizontal,
            children,
            ..
        } = widget
        {
            for child in children {
                if let Widget::If {
                    then_widget,
                    else_widget,
                    ..
                } = child
                {
                    let multi_vertical = |branch: &Widget| {
                        matches!(
                            branch,
                            Widget::Stack {
                                axis: StackAxis::Vertical,
                                children,
                                ..
                            } if children.len() > 1
                        )
                    };
                    if multi_vertical(then_widget)
                        || else_widget.as_deref().is_some_and(multi_vertical)
                    {
                        push_unique(
                            diagnostics,
                            seen,
                            "if_multi_child_in_hstack",
                            "If branch inside HStack contains multiple siblings which stack vertically by default; wrap them in an explicit HStack(...) or VStack(...) to clarify layout direction (#615)".to_owned(),
                            false,
                        );
                    }
                }
            }
        }

        if let Some(template) = visible_text_template(widget) {
            for placeholder in extract_placeholders(template) {
                if select_option_ids.contains_key(placeholder) {
                    push_unique(
                        diagnostics,
                        seen,
                        "raw_select_binding_display",
                        format!(
                            "widget displays raw Select binding `{placeholder}` (`{template}`) instead of a human-readable/localized label"
                        ),
                        false,
                    );
                }
            }

            if check_non_i18n_literals
                && !template.contains("{t.")
                && has_visible_literal_words(template)
            {
                push_unique(
                    diagnostics,
                    seen,
                    "non_i18n_literal_in_localized_app",
                    format!("visible literal `{template}` in localized app should use `{{t.*}}`"),
                    true,
                );
            }
        }

        if let Some(expr) = visible_text_expression(widget) {
            if let Expr::Variable(binding) = expr
                && select_option_ids.contains_key(binding)
            {
                push_unique(
                    diagnostics,
                    seen,
                    "raw_select_binding_display",
                    format!(
                        "widget displays raw Select binding `{binding}` instead of a human-readable/localized label"
                    ),
                    false,
                );
            }
            if check_non_i18n_literals
                && let Expr::Literal(Value::String(literal)) = expr
                && has_visible_literal_words(literal)
            {
                push_unique(
                    diagnostics,
                    seen,
                    "non_i18n_literal_in_localized_app",
                    format!("visible literal `{literal}` in localized app should use `{{t.*}}`"),
                    true,
                );
            }
        }

        for child in parser::validation_children(widget) {
            stack.push(child);
        }
    }
}

fn lint_if_condition(
    expr: &Expr,
    select_option_ids: &HashMap<String, Vec<String>>,
    diagnostics: &mut Vec<GuiLintDiagnostic>,
    seen: &mut HashSet<(&'static str, String)>,
) {
    let mut stack = vec![expr];
    while let Some(current) = stack.pop() {
        match current {
            Expr::Compare {
                op: op @ (CompareOp::Equal | CompareOp::NotEqual),
                left,
                right,
            } => {
                if let Some((binding, literal)) = match (left.as_ref(), right.as_ref()) {
                    (Expr::Variable(b), Expr::Literal(Value::String(s)))
                    | (Expr::Literal(Value::String(s)), Expr::Variable(b)) => Some((b, s)),
                    _ => None,
                } && !(*op == CompareOp::NotEqual && literal.is_empty())
                    && let Some(options) = select_option_ids.get(binding)
                    && !options.is_empty()
                    && !options.contains(literal)
                {
                    push_unique(
                        diagnostics,
                        seen,
                        "select_if_literal_mismatch",
                        format!(
                            "Select(`{binding}`) does not declare option \"{literal}\" (declared options: {}); `If` condition never matches",
                            options.join(", ")
                        ),
                        false,
                    );
                }
                stack.push(left);
                stack.push(right);
            }
            Expr::Compare { left, right, .. }
            | Expr::Logical { left, right, .. }
            | Expr::Arithmetic { left, right, .. }
            | Expr::Coalesce { left, right } => {
                stack.push(left);
                stack.push(right);
            }
            Expr::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                stack.push(condition);
                stack.push(when_true);
                stack.push(when_false);
            }
            Expr::Optionalize(inner)
            | Expr::Negate(inner)
            | Expr::Not(inner)
            | Expr::Length(inner)
            | Expr::Count(inner) => {
                stack.push(inner);
            }
            Expr::Literal(_)
            | Expr::EnumCase { .. }
            | Expr::TypedNull(_)
            | Expr::Variable(_)
            | Expr::Modifier(_) => {}
        }
    }
}

fn visible_text_template(widget: &Widget) -> Option<&str> {
    match widget {
        Widget::Text(s)
        | Widget::SelectableText(s)
        | Widget::TextSecondary(s)
        | Widget::TextAccent(s)
        | Widget::TextSecondarySized(s, _)
        | Widget::TextAccentSized(s, _)
        | Widget::TextSized { template: s, .. }
        | Widget::Caption(s)
        | Widget::Title(s)
        | Widget::Button { label: s, .. }
        | Widget::Badge { template: s, .. } => Some(s.as_str()),
        _ => None,
    }
}

fn visible_text_expression(widget: &Widget) -> Option<&Expr> {
    match widget {
        Widget::TextExpression(expr)
        | Widget::SelectableTextExpression(expr)
        | Widget::TextExpressionSecondary(expr)
        | Widget::TextExpressionAccent(expr)
        | Widget::TextExpressionSecondarySized(expr, _)
        | Widget::TextExpressionAccentSized(expr, _)
        | Widget::TextExpressionSized {
            expression: expr, ..
        } => Some(expr),
        _ => None,
    }
}

fn single_template_placeholder(value: &str) -> Option<&str> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?.trim();
    if inner.is_empty() || inner.contains('{') || inner.contains('}') {
        return None;
    }
    let valid_ident = inner.split('.').all(|segment| {
        let mut chars = segment.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    });
    valid_ident.then_some(inner)
}

fn extract_placeholders(template: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            let ident = after_open[..close].trim();
            if !ident.is_empty() {
                out.push(ident);
            }
            rest = &after_open[close + 1..];
        } else {
            break;
        }
    }
    out
}

fn has_visible_literal_words(template: &str) -> bool {
    let mut outside = String::with_capacity(template.len());
    let mut depth = 0usize;
    for ch in template.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => outside.push(ch),
            _ => {}
        }
    }
    outside.chars().any(|ch| ch.is_alphabetic())
}

fn widget_uses_t_interpolation(root: &Widget) -> bool {
    let mut stack = vec![root];
    while let Some(widget) = stack.pop() {
        if let Some(tmpl) = visible_text_template(widget)
            && tmpl.contains("{t.")
        {
            return true;
        }
        for child in parser::validation_children(widget) {
            stack.push(child);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::lang::compile;

    #[test]
    fn flags_select_if_mismatch_and_raw_select_binding_display() {
        let source = r#"
app SelectIfMismatchProbe {
  window { title: "Select mismatch probe" size: 640, 480 min_size: 320, 240 }
  action change_fill;
  bind locked: Bool = false;
  bind fill_type: String = "solid";
  view {
    VStack(spacing: 8) {
      If(locked) {
        Caption("{fill_type}")
      } else {
        Select(fill_type, action: change_fill) {
          Option("solid", "Solid")
          Option("radial", "Radial")
        }
      }
      If(fill_type == "circle") {
        Caption("Radius: 100px")
      }
    }
  }
}
"#;
        let runtime = compile("probe.ame", source).expect("probe must compile");
        let lints = runtime.check_gui_lints(false);
        let codes: Vec<&str> = lints.iter().map(|l| l.code).collect();
        assert!(
            codes.contains(&"select_if_literal_mismatch"),
            "expected select_if_literal_mismatch, got {codes:?}"
        );
        assert!(
            codes.contains(&"raw_select_binding_display"),
            "expected raw_select_binding_display, got {codes:?}"
        );
    }

    #[test]
    fn allows_valid_select_if_and_strict_i18n_checks() {
        let source = r#"
app LocalizedApp {
  window { title: "{t.title}" size: 640, 480 min_size: 320, 240 }
  action change_fill;
  bind fill_type: String = "solid";
  bind count: Int = 3;
  translations(locale: "en", fallback: "en") {
    locale "en" {
      title: "App"
      solid: "Solid"
      radial: "Radial"
      save: "Save"
    }
  }
  view {
    VStack(spacing: 8) {
      Select(fill_type, action: change_fill) {
        Option("solid", "{t.solid}")
        Option("radial", "{t.radial}")
      }
      If(fill_type == "radial") {
        Caption("{count}")
      }
      Button("{t.save}", action: change_fill)
      Text("Hardcoded English")
    }
  }
}
"#;
        let runtime = compile("localized.ame", source).expect("localized app must compile");
        assert!(
            runtime.check_gui_lints(false).is_empty(),
            "non-strict mode should pass valid Select/If"
        );
        let strict_lints = runtime.check_gui_lints(true);
        assert_eq!(
            strict_lints.len(),
            1,
            "expected 1 strict i18n lint: {strict_lints:?}"
        );
        assert_eq!(strict_lints[0].code, "non_i18n_literal_in_localized_app");
        assert!(strict_lints[0].message.contains("Hardcoded English"));
    }

    #[test]
    fn if_multi_child_in_hstack_emits_lint_hint() {
        let src_warn = r#"
app HStackIfWarn {
  window { title: "Warn" size: 400, 200 min_size: 200, 100 }
  state show: Bool = true;
  action noop;
  view {
    HStack(spacing: 8) {
      If(show) {
        Button("One", action: noop)
        Button("Two", action: noop)
      }
    }
  }
}
"#;
        let prog_warn = compile("hstack_if_warn.ame", src_warn).unwrap();
        let diags_warn = prog_warn.check_gui_lints(false);
        assert!(
            diags_warn
                .iter()
                .any(|d| d.code == "if_multi_child_in_hstack"),
            "expected if_multi_child_in_hstack lint: {diags_warn:?}"
        );

        let src_ok = r#"
app HStackIfOk {
  window { title: "Ok" size: 400, 200 min_size: 200, 100 }
  state show: Bool = true;
  action noop;
  view {
    HStack(spacing: 8) {
      If(show) {
        HStack(spacing: 8) {
          Button("One", action: noop)
          Button("Two", action: noop)
        }
      }
    }
  }
}
"#;
        let prog_ok = compile("hstack_if_ok.ame", src_ok).unwrap();
        let diags_ok = prog_ok.check_gui_lints(false);
        assert!(
            !diags_ok
                .iter()
                .any(|d| d.code == "if_multi_child_in_hstack"),
            "explicit HStack inside If must not warn: {diags_ok:?}"
        );
    }

    #[test]
    fn select_if_non_empty_guard_does_not_trigger_literal_mismatch() {
        let source = r#"
app SelectNonEmptyLintRepro {
  theme dark;
  window { title: "Select NonEmpty" size: 400, 240 min_size: 200, 120 }
  action locale_changed;
  bind ui_locale: String = "ja";
  view {
    VStack(spacing: 8) {
      Select(ui_locale, action: locale_changed) {
        Option("ja", "日本語")
        Option("en", "English")
      }
      If(ui_locale != "") {
        Text("Localized content")
      }
    }
  }
}
"#;
        let program = crate::lang::compile("select_non_empty.ame", source).unwrap();
        let diags = program.check_gui_lints(false);
        assert!(
            !diags.iter().any(|d| d.code == "select_if_literal_mismatch"),
            "unexpected select_if_literal_mismatch: {diags:?}"
        );
    }

    #[test]
    fn flags_literal_template_string_in_component_argument() {
        let source = r#"
app ComponentLiteralTemplateProbe {
  component BadgeCard(label: String) {
    Text(label)
  }
  window { title: "Template Arg Probe" size: 400, 240 min_size: 200, 120 }
  state user_name: String = "Ada";
  view {
    VStack(spacing: 8) {
      BadgeCard(label: "{user_name}")
      BadgeCard(label: user_name)
    }
  }
}
"#;
        let program = compile("component_literal_template.ame", source).unwrap();
        let diags = program.check_gui_lints(false);
        let hits: Vec<_> = diags
            .iter()
            .filter(|d| d.code == "literal_template_in_component_arg")
            .collect();
        assert_eq!(hits.len(), 1, "expected 1 literal template lint: {diags:?}");
        assert!(hits[0].message.contains("BadgeCard"));
        assert!(hits[0].message.contains("user_name"));
    }

    #[test]
    fn single_template_placeholder_parses_idents_and_ignores_plain_text() {
        assert_eq!(super::single_template_placeholder("{foo}"), Some("foo"));
        assert_eq!(
            super::single_template_placeholder("{item.title}"),
            Some("item.title")
        );
        assert_eq!(super::single_template_placeholder("plain"), None);
        assert_eq!(super::single_template_placeholder("{a} {b}"), None);
        assert_eq!(super::single_template_placeholder("{}"), None);
        assert_eq!(super::single_template_placeholder("{123}"), None);
    }
}
