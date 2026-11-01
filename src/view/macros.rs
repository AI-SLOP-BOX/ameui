//! Declarative view construction macros.

/// Captures cloned handles before evaluating an expression or closure.
///
/// # Example
/// ```rust
/// use ame_ui::clone;
///
/// let a = "hello".to_string();
/// let b = 42;
/// let closure = clone!(a, b => move |extra: i32| {
///     format!("{a} {b} {extra}")
/// });
/// ```
#[macro_export]
macro_rules! clone {
    ($($var:ident),+ $(,)? => $expr:expr) => {{
        $( let $var = $var.clone(); )+
        $expr
    }};
}

/// Builds a view tree from the compact `VStack` / `Text` / `Button` syntax.
///
/// ```ignore
/// let tree = ame_ui::view! {
///     VStack {
///         Text("Hello, Ame!")
///         Button("クリック").on_press(|_| println!("clicked"))
///     }
/// }.build();
/// ```
#[macro_export]
macro_rules! view {
    (ContextMenu($items:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::context_menu(
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
            $items,
        ))
    };
    (DragSource($payload:expr, action: $action:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::drag_source(
            $action,
            ($payload).to_string(),
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (DropTarget(action: $action:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::drop_target(
            $action,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).on_change($($action)*).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . animate ($duration_ms:expr, $easing:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).animate($duration_ms, $easing).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).action_id($action_id).into())
    };
    (SplitPane($axis:expr, $ratio:expr, $first:expr, $second:expr)) => {
        $crate::state::track_view(|| $crate::view::SplitPaneView::new($axis, $ratio, $first, $second).into())
    };
    (HorizontalScrollView($width:expr, id: $id:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::horizontal_scroll_view($width, Some(($id).into()), $crate::view!(@children [] ; $($children)*)))
    };
    (HorizontalScrollView($width:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::HorizontalScrollView($width, $crate::view!(@children [] ; $($children)*)))
    };
    (VStack(spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Vertical,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($children)*),
        })
    };
    (HStack(spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Horizontal,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($children)*),
        })
    };
    (Wrap(item_spacing: $item:expr, line_spacing: $line:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::wrap(
            $item,
            $line,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (ZStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::ZStack($crate::view!(@children [] ; $($children)*)))
    };
    (Positioned(top: $top:expr, right: $right:expr, bottom: $bottom:expr, left: $left:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Positioned {
            top: $top, right: $right, bottom: $bottom, left: $left,
            width: None, height: None,
            animation: None,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (Offset(x: $x:expr, y: $y:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::frame_content(
            $crate::view!(@children [] ; $($children)*)
        ).offset($x, $y))
    };
    (Grid(columns: $columns:expr, spacing: $spacing:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid(
            $columns,
            $spacing,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (GridSpan(column: $column:expr, row: $row:expr, columns: $columns:expr, rows: $rows:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid_item(
            Some($column),
            Some($row),
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (GridSpan(columns: $columns:expr, rows: $rows:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::grid_span(
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)),
        ))
    };
    (VirtualList(height: $height:expr, row_height: $row_height:expr, overscan: $overscan:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::virtual_list_static(
            $height,
            $row_height,
            $overscan,
            $crate::view!(@children [] ; $($children)*),
        ))
    };
    (Table(height: $height:expr, row_height: $row_height:expr, columns: $columns:expr, rows: $rows:expr)) => {
        $crate::state::track_view(|| $crate::view::View::table(
            $height,
            $row_height,
            $columns,
            $rows,
        ))
    };
    (VStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::VStack($crate::view!(@children [] ; $($children)*)))
    };
    (HStack { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::HStack($crate::view!(@children [] ; $($children)*)))
    };
    (Center { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Center($crate::view!(@children [] ; $($children)*)))
    };
    (Overlay($base:expr, $foreground:expr)) => {
        $crate::state::track_view(|| $crate::view::View::overlay($base, $foreground))
    };
    (Opacity($opacity:expr, animate: ($duration_ms:expr, $easing:expr)) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))).animate($duration_ms, $easing).into())
    };
    (Opacity($opacity:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))).into())
    };
    (Card { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Card($crate::view!(@children [] ; $($children)*)))
    };
    (Grow($weight:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Grow {
            weight: $weight,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (Spacer()) => {
        $crate::state::track_view(|| $crate::view::View::Spacer)
    };
    (Align($alignment:ident) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::frame_content($crate::view!(@children [] ; $($children)*)).align($crate::view::CrossAlignment::$alignment))
    };
    (Frame($width:expr, $height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::Frame {
            width: $width,
            height: $height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (MaxWidth($width:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::MaxWidth {
            width: $width,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (LayoutLimits($min_width:expr, $max_width:expr, $min_height:expr, $max_height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::View::LayoutLimits {
            min_width: $min_width,
            max_width: $max_width,
            min_height: $min_height,
            max_height: $max_height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($children)*))),
        })
    };
    (ScrollView($height:expr, follow_bottom: $follow:expr, scroll_to: $scroll_to:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, Some($scroll_to), $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr, follow_bottom: $follow:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, None, $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr, scroll_to: $scroll_to:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, false, Some($scroll_to), $crate::view!(@children [] ; $($children)*)))
    };
    (ScrollView($height:expr) { $($children:tt)* }) => {
        $crate::state::track_view(|| $crate::view::ScrollView($height, $crate::view!(@children [] ; $($children)*)))
    };
    (Canvas($canvas_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::canvas($canvas_id))
    };
    (Text($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()))
    };
    (SelectableText($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::SelectableText(($text).to_string()))
    };
    (Text($text:expr) . font_size ($size:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()).font_size($size))
    };
    (Title($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Title(($text).to_string()))
    };
    (Caption($text:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Caption(($text).to_string()))
    };
    (Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled)
        ))
    };
    (Checkbox($label:expr, $checked:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked)
        ))
    };
    (Switch($checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        ))
    };
    (Switch($checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).action_id($action_id)
        ))
    };
    (Switch($checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).on_toggle($($action)*)
        ))
    };
    (Switch($checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).action_id($action_id).on_toggle($($action)*)
        ))
    };
    (Switch($checked:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).action_id($action_id)
        ))
    };
    (Switch($checked:expr) . disabled ($disabled:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled)
        ))
    };
    (Switch($checked:expr) . on_toggle ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).on_toggle($($action)*)
        ))
    };
    (Switch($checked:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked)
        ))
    };
    (Divider($thickness:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Divider(
            $crate::view::DividerView::new($thickness)
        ))
    };
    (DividerVertical($thickness:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Divider(
            $crate::view::DividerView::vertical($thickness)
        ))
    };
    (ProgressBar($value:expr)) => {
        $crate::state::track_view(|| $crate::view::ProgressBar($value))
    };
    (Spinner($size:expr)) => {
        $crate::state::track_view(|| $crate::view::Spinner($size))
    };
    (Slider($value:expr, $min:expr, $max:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).on_change($($action)*)))
    };
    (Slider($value:expr, $min:expr, $max:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).action_id($action_id)))
    };
    (DragValue($value:expr, $range:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::DragValue($value, $range).on_change($($action)*).into())
    };
    (DragValue($value:expr, $range:expr)) => {
        $crate::state::track_view(|| $crate::view::DragValue($value, $range).into())
    };
    (Slider($value:expr, $min:expr, $max:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max)))
    };
    (Select($selected:expr, $options:expr) . on_change ($action:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).on_change($action)
        ))
    };
    (Select($selected:expr, $options:expr) . action_id ($action_id:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).action_id($action_id)
        ))
    };
    (Select($selected:expr, $options:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options)
        ))
    };
    (Svg($source:expr, $width:expr, $height:expr)) => {
        $crate::state::track_view(|| $crate::view::Svg($source, $width, $height))
    };
    (Image($source:expr, $width:expr, $height:expr)) => {
        $crate::state::track_view(|| $crate::view::Image($source, $width, $height))
    };
    (Button($($label:tt)*) . disabled ($disabled:expr) . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled).on_press($($action)*)))
    };
    (Button($($label:tt)*) . disabled ($disabled:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled)))
    };
    (Button($($label:tt)*) . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*)))
    };
    (Button($($label:tt)*) . primary () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary().on_press($($action)*)))
    };
    (Button($($label:tt)*) . secondary () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().on_press($($action)*)))
    };
    (Button($($label:tt)*) . secondary () . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . destructive () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().on_press($($action)*)))
    };
    (Button($($label:tt)*) . destructive () . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . small () . on_press ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small().on_press($($action)*)))
    };
    (Button($($label:tt)*) . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small()))
    };
    (Button($($label:tt)*) . secondary () . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small()))
    };
    (Button($($label:tt)*) . destructive () . small ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small()))
    };
    (Button($($label:tt)*) . secondary ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary()))
    };
    (Button($($label:tt)*) . destructive ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive()))
    };
    (Button($($label:tt)*) . primary ()) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary()))
    };
    (Button($($label:tt)*) . action_id ($action_id:expr) . action_value ($action_value:expr)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).action_id($action_id).action_value($action_value)))
    };
    (Button($($label:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_submit ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_submit($($action)*)))
    };
    (TextField($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*)))
    };
    (TextField($value:expr, $placeholder:expr)) => {
        $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_change ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($action)*)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_submit ($($action:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_submit($($action)*)))
    };
    (TextArea($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*)))
    };
    (TextArea($value:expr, $placeholder:expr)) => {
        $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder)))
    };
    (@children [$($built:expr,)*] ;) => {
        vec![$($built,)*]
    };
    (@children [$($built:expr,)*] ; DragSource($payload:expr, action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drag_source(
            $action,
            ($payload).to_string(),
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DropTarget(action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drop_target(
            $action,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Vertical,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Horizontal,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Grid(columns: $columns:expr, spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid(
            $columns,
            $spacing,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; GridSpan(column: $column:expr, row: $row:expr, columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_item(
            Some($column),
            Some($row),
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; GridSpan(columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_span(
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VirtualList(height: $height:expr, row_height: $row_height:expr, overscan: $overscan:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::virtual_list_static(
            $height,
            $row_height,
            $overscan,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Table(height: $height:expr, row_height: $row_height:expr, columns: $columns:expr, rows: $rows:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::table(
            $height,
            $row_height,
            $columns,
            $rows,
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Text($text:expr) . font_size ($size:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()).font_size($size)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Text($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; SelectableText($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::SelectableText(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Title($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Title(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Caption($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Caption(($text).to_string())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Canvas($canvas_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::canvas($canvas_id)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Spacer() $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Spacer),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Align($alignment:ident) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*)).align($crate::view::CrossAlignment::$alignment)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ProgressBar($value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ProgressBar($value)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Spinner($size:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Spinner($size)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).action_id($action_id))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DragValue($value:expr, $range:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).on_change($($action)*).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DragValue($value:expr, $range:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) . on_change ($action:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).on_change($action)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Select($selected:expr, $options:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Svg($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Svg($source, $width, $height)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Image($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Image($source, $width, $height)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).action_id($action_id)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).disabled($disabled)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Switch($checked:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($checked)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Divider($thickness:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Divider(
            $crate::view::DividerView::new($thickness)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; DividerVertical($thickness:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Divider(
            $crate::view::DividerView::vertical($thickness)
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled).on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . primary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small().on_press($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . secondary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . destructive () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . primary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary())),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . action_id ($action_id:expr) . action_value ($action_value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).action_id($action_id).action_value($action_value))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr,) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::HStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Wrap(item_spacing: $item:expr, line_spacing: $line:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::wrap(
            $item,
            $line,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ZStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::ZStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Positioned(top: $top:expr, right: $right:expr, bottom: $bottom:expr, left: $left:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Positioned {
            top: $top, right: $right, bottom: $bottom, left: $left,
            width: None, height: None,
            animation: None,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Offset(x: $x:expr, y: $y:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(||
            $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*)).offset($x, $y)
        ),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Center { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Center($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Overlay($base:expr, $foreground:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::overlay($base, $foreground)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Opacity($opacity:expr, animate: ($duration_ms:expr, $easing:expr)) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).animate($duration_ms, $easing).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Opacity($opacity:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).into()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Card { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Card($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Grow($weight:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Grow {
            weight: $weight,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Frame($width:expr, $height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Frame {
            width: $width,
            height: $height,
            child: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; MaxWidth($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::MaxWidth {
            width: $width,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; LayoutLimits($min_width:expr, $max_width:expr, $min_height:expr, $max_height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::LayoutLimits {
            min_width: $min_width,
            max_width: $max_width,
            min_height: $min_height,
            max_height: $max_height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, None, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, false, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ScrollView($height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ScrollView($height, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HorizontalScrollView($width:expr, id: $id:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::horizontal_scroll_view($width, Some(($id).into()), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; HorizontalScrollView($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::HorizontalScrollView($width, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } else { $($otherwise:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: Some(Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($otherwise)*)))),
        }),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: None,
        }),] ; $($rest)*)
    };
}
