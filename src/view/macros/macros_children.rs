#[doc(hidden)]
#[macro_export]
macro_rules! __view_children {
    ([$($built:expr,)*] ;) => {
        vec![$($built,)*]
    };
    ([$($built:expr,)*] ; DragSource($payload:expr, action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drag_source(
            $action,
            ($payload).to_string(),
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; DropTarget(action: $action:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::drop_target(
            $action,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; VStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Vertical,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; HStack(spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Stack {
            axis: $crate::view::StackAxis::Horizontal,
            spacing: $spacing,
            children: $crate::view!(@children [] ; $($nested)*),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Grid(columns: $columns:expr, spacing: $spacing:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid(
            $columns,
            $spacing,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; GridSpan(column: $column:expr, row: $row:expr, columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_item(
            Some($column),
            Some($row),
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; GridSpan(columns: $columns:expr, rows: $rows:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::grid_span(
            $columns,
            $rows,
            $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; VirtualList(height: $height:expr, row_height: $row_height:expr, overscan: $overscan:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::virtual_list_static(
            $height,
            $row_height,
            $overscan,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Table(height: $height:expr, row_height: $row_height:expr, columns: $columns:expr, rows: $rows:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::table(
            $height,
            $row_height,
            $columns,
            $rows,
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Text($text:expr) . font_size ($size:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string()).font_size($size)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Text($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Text(($text).to_string())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; SelectableText($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::SelectableText(($text).to_string())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Title($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Title(($text).to_string())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Caption($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Caption(($text).to_string())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Canvas($canvas_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::canvas($canvas_id)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Spacer() $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Spacer),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Align($alignment:ident) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*)).align($crate::view::CrossAlignment::$alignment)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ProgressBar($value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ProgressBar($value)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).on_change($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max).action_id($action_id))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; DragValue($value:expr, $range:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).on_change($($action)*).into()),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; DragValue($value:expr, $range:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::DragValue($value, $range).into()),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Slider($value:expr, $min:expr, $max:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Slider($crate::view::SliderView::new($value, $min, $max))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Select($selected:expr, $options:expr) . on_change ($action:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).on_change($action)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Select($selected:expr, $options:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options).action_id($action_id)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Select($selected:expr, $options:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Select(
            $crate::view::SelectView::new($selected, $options)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Svg($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Svg($source, $width, $height)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Image($source:expr, $width:expr, $height:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::Image($source, $width, $height)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).disabled($disabled).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).action_id($action_id)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . disabled ($disabled:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).disabled($disabled).action_id($action_id)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . disabled ($disabled:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).disabled($disabled).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).disabled($disabled)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).disabled($disabled)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . action_id ($action_id:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).action_id($action_id).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).action_id($action_id)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . action_id ($action_id:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).action_id($action_id)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) . on_toggle ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked).on_toggle($($action)*)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Checkbox($label:expr, $checked:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Checkbox(
            $crate::view::CheckboxView::new($label, $checked)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Switch($label:expr, $checked:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Switch(
            $crate::view::SwitchView::new($label, $checked)
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled).on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . disabled ($disabled:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).disabled($disabled))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . primary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . secondary () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . destructive () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . small () . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small().on_press($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).small())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . secondary () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary().small())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . destructive () . small () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive().small())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . secondary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).secondary())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . destructive () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).destructive())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . primary () $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).primary())),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) . action_id ($action_id:expr) . action_value ($action_value:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*).action_id($action_id).action_value($action_value))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Button($($label:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Button($crate::view::ButtonView::new($($label)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($change:tt)*) . on_submit ($($submit:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($change)*).on_submit($($submit)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_change($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) . on_submit ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder).on_submit($($action)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; TextArea($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::TextArea($crate::view::TextAreaView::new($value, $placeholder))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr,) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::for_each($items, $key, $content)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; HStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::HStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Wrap(item_spacing: $item:expr, line_spacing: $line:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::wrap(
            $item,
            $line,
            $crate::view!(@children [] ; $($nested)*),
        )),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ZStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::ZStack($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Positioned(top: $top:expr, right: $right:expr, bottom: $bottom:expr, left: $left:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Positioned {
            top: $top, right: $right, bottom: $bottom, left: $left,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Center { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Center($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Overlay($base:expr, $foreground:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::overlay($base, $foreground)),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Opacity($opacity:expr, animate: ($duration_ms:expr, $easing:expr)) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).animate($duration_ms, $easing).into()),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Opacity($opacity:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::OpacityView::new($opacity, $crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))).into()),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Card { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Card($crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Grow($weight:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Grow {
            weight: $weight,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; Frame($width:expr, $height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::Frame {
            width: $width,
            height: $height,
animation: None,
            child: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; MaxWidth($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::MaxWidth {
            width: $width,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; LayoutLimits($min_width:expr, $max_width:expr, $min_height:expr, $max_height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::LayoutLimits {
            min_width: $min_width,
            max_width: $max_width,
            min_height: $min_height,
            max_height: $max_height,
            child: Box::new($crate::view::View::frame_content($crate::view!(@children [] ; $($nested)*))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ScrollView($height:expr, follow_bottom: $follow:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, $follow, None, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ScrollView($height:expr, scroll_to: $scroll_to:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::controlled_scroll_view($height, false, Some($scroll_to), $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; ScrollView($height:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::ScrollView($height, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; HorizontalScrollView($width:expr) { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::HorizontalScrollView($width, $crate::view!(@children [] ; $($nested)*))),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } else { $($otherwise:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: Some(Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($otherwise)*)))),
        }),] ; $($rest)*)
    };
    ([$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::state::track_view(|| $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: None,
        }),] ; $($rest)*)
    };
}
