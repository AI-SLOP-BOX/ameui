//! Mobile-first UI primitives and gesture recognizers (`REQ-684`):
//! - [`LongPressRecognizer`] (configurable hold duration, default 500ms, move-threshold cancel)
//! - [`DrawerState`] & [`drawer_view`] (start/end anchor, swipe-to-open/close, scrim tap dismiss)
//! - [`BottomNavItem`] & [`bottom_navigation_view`] (3–5 tabs, badges, >=44x44dp touch targets)
//! - [`BottomSheetState`] & [`bottom_sheet_view`] (detent sizing, swipe-down dismiss, scrim)
//! - [`SwipeActionsState`] & [`swipe_actions_view`] (leading/trailing reveal, threshold commit)

use std::time::{Duration, Instant};

use crate::view::{ButtonView, View};

/// Minimum recommended mobile touch target size in logical pixels (44x44dp).
pub const MIN_TOUCH_TARGET_DP: u32 = 44;

/// Configuration for [`LongPressRecognizer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LongPressConfig {
    pub duration: Duration,
    pub move_tolerance_dp: f32,
}

impl Default for LongPressConfig {
    fn default() -> Self {
        Self {
            duration: Duration::from_millis(500),
            move_tolerance_dp: 12.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum LongPressPhase {
    Idle,
    Pressing {
        start_x: f64,
        start_y: f64,
        since: Instant,
    },
    Triggered,
    Cancelled,
}

/// Pure, deterministic recognizer for mobile long-press gestures.
#[derive(Debug, Clone)]
pub struct LongPressRecognizer {
    config: LongPressConfig,
    phase: LongPressPhase,
}

impl Default for LongPressRecognizer {
    fn default() -> Self {
        Self::new(LongPressConfig::default())
    }
}

impl LongPressRecognizer {
    pub fn new(config: LongPressConfig) -> Self {
        Self {
            config,
            phase: LongPressPhase::Idle,
        }
    }

    pub fn on_down(&mut self, x: f64, y: f64, now: Instant) {
        if !x.is_finite() || !y.is_finite() {
            self.phase = LongPressPhase::Cancelled;
            return;
        }
        self.phase = LongPressPhase::Pressing {
            start_x: x,
            start_y: y,
            since: now,
        };
    }

    /// Cancels the pending press if pointer movement exceeds `move_tolerance_dp`.
    pub fn on_move(&mut self, x: f64, y: f64) {
        if let LongPressPhase::Pressing {
            start_x, start_y, ..
        } = self.phase
        {
            let dx = x - start_x;
            let dy = y - start_y;
            let tol = f64::from(self.config.move_tolerance_dp.max(0.0));
            if !dx.is_finite() || !dy.is_finite() || (dx * dx + dy * dy) > tol * tol {
                self.phase = LongPressPhase::Cancelled;
            }
        }
    }

    pub fn on_up(&mut self) {
        self.phase = LongPressPhase::Idle;
    }

    /// Returns `true` once when the hold duration has elapsed without cancelling.
    pub fn poll(&mut self, now: Instant) -> bool {
        if let LongPressPhase::Pressing { since, .. } = self.phase
            && now.saturating_duration_since(since) >= self.config.duration
        {
            self.phase = LongPressPhase::Triggered;
            return true;
        }
        false
    }

    pub fn is_triggered(&self) -> bool {
        self.phase == LongPressPhase::Triggered
    }

    pub fn is_cancelled(&self) -> bool {
        self.phase == LongPressPhase::Cancelled
    }
}

/// Edge where a [`DrawerState`] is anchored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DrawerAnchor {
    #[default]
    Start,
    End,
}

/// Default swipe fling velocity threshold in dp/s.
pub const SWIPE_FLING_VELOCITY_DP_PER_SEC: f32 = 360.0;

/// Soft rubber-band resistance outside `0.0..=limit`.
pub fn rubber_band_clamp(value: f32, min: f32, max: f32, resistance: f32) -> f32 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max < min {
        return 0.0;
    }
    let k = if resistance.is_finite() && resistance > 0.0 {
        resistance
    } else {
        0.35
    };
    if value < min {
        let over = min - value;
        min - over * k / (1.0 + over * k / (max - min).max(1.0))
    } else if value > max {
        let over = value - max;
        max + over * k / (1.0 + over * k / (max - min).max(1.0))
    } else {
        value
    }
}

/// Semi-implicit Euler step for critically-damped-style spring settle animations.
pub fn swipe_spring_step(
    pos: f32,
    vel: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
    dt_secs: f32,
) -> (f32, f32) {
    if !pos.is_finite()
        || !vel.is_finite()
        || !target.is_finite()
        || !stiffness.is_finite()
        || !damping.is_finite()
        || !dt_secs.is_finite()
        || dt_secs <= 0.0
    {
        return (target, 0.0);
    }
    let dt = dt_secs.min(0.05);
    let accel = -stiffness * (pos - target) - damping * vel;
    let next_vel = vel + accel * dt;
    let next_pos = pos + next_vel * dt;
    if (next_pos - target).abs() < 0.1 && next_vel.abs() < 1.0 {
        (target, 0.0)
    } else {
        (next_pos, next_vel)
    }
}

/// Interactive state for a mobile navigation drawer with swipe open/close.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawerState {
    pub anchor: DrawerAnchor,
    pub width_dp: f32,
    pub open: bool,
    pub drag_offset_dp: Option<f32>,
}

impl Default for DrawerState {
    fn default() -> Self {
        Self {
            anchor: DrawerAnchor::Start,
            width_dp: 280.0,
            open: false,
            drag_offset_dp: None,
        }
    }
}

impl DrawerState {
    pub fn new(anchor: DrawerAnchor, width_dp: f32) -> Self {
        Self {
            anchor,
            width_dp: if width_dp.is_finite() {
                width_dp.clamp(160.0, 420.0)
            } else {
                280.0
            },
            open: false,
            drag_offset_dp: None,
        }
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.drag_offset_dp = None;
    }

    pub fn toggle(&mut self) {
        self.set_open(!self.open);
    }

    pub fn begin_swipe(&mut self) {
        self.drag_offset_dp = Some(if self.open { self.width_dp } else { 0.0 });
    }

    /// Update swipe progress (`delta_x_dp` positive = rightward).
    pub fn update_swipe(&mut self, delta_x_dp: f32) {
        let max_w = if self.width_dp.is_finite() {
            self.width_dp.max(0.0)
        } else {
            280.0
        };
        let base = if self.open { max_w } else { 0.0 };
        let delta = if delta_x_dp.is_finite() {
            delta_x_dp
        } else {
            0.0
        };
        let signed = match self.anchor {
            DrawerAnchor::Start => delta,
            DrawerAnchor::End => -delta,
        };
        self.drag_offset_dp = Some((base + signed).clamp(0.0, max_w));
    }

    /// Commit swipe using a 40% threshold.
    pub fn end_swipe(&mut self) -> bool {
        if let Some(offset) = self.drag_offset_dp.take() {
            self.open = offset >= self.width_dp * 0.4;
        }
        self.open
    }

    /// Update swipe progress with rubber-band overscroll outside `0.0..=width_dp`.
    pub fn update_swipe_rubber_band(&mut self, delta_x_dp: f32, resistance: f32) {
        let max_w = if self.width_dp.is_finite() {
            self.width_dp.max(0.0)
        } else {
            280.0
        };
        let base = if self.open { max_w } else { 0.0 };
        let delta = if delta_x_dp.is_finite() {
            delta_x_dp
        } else {
            0.0
        };
        let signed = match self.anchor {
            DrawerAnchor::Start => delta,
            DrawerAnchor::End => -delta,
        };
        self.drag_offset_dp = Some(rubber_band_clamp(base + signed, 0.0, max_w, resistance));
    }

    /// Commit swipe using velocity fling (`dp/s`, positive = rightward) or 40% threshold.
    pub fn end_swipe_with_velocity(&mut self, velocity_x_dp_per_sec: f32) -> bool {
        if let Some(offset) = self.drag_offset_dp.take() {
            let signed_vel = if velocity_x_dp_per_sec.is_finite() {
                match self.anchor {
                    DrawerAnchor::Start => velocity_x_dp_per_sec,
                    DrawerAnchor::End => -velocity_x_dp_per_sec,
                }
            } else {
                0.0
            };
            if signed_vel >= SWIPE_FLING_VELOCITY_DP_PER_SEC {
                self.open = true;
            } else if signed_vel <= -SWIPE_FLING_VELOCITY_DP_PER_SEC {
                self.open = false;
            } else {
                self.open = offset >= self.width_dp * 0.4;
            }
        }
        self.open
    }

    pub fn visible_width_dp(&self) -> f32 {
        let max_w = if self.width_dp.is_finite() {
            self.width_dp.max(0.0)
        } else {
            280.0
        };
        let raw = self
            .drag_offset_dp
            .unwrap_or(if self.open { max_w } else { 0.0 });
        if raw.is_finite() {
            raw.clamp(0.0, max_w)
        } else {
            0.0
        }
    }
}

/// Compose a responsive mobile drawer overlay over `content`.
pub fn drawer_view(
    state: &DrawerState,
    content: View,
    drawer_panel: View,
    mut on_dismiss: impl FnMut() + 'static,
) -> View {
    let visible_w = state.visible_width_dp();
    if visible_w <= 0.5 {
        return content;
    }
    let panel = View::Card(vec![drawer_panel]).frame(Some(visible_w.round() as u32), None);
    let scrim = View::from(
        View::Button(
            ButtonView::new("Close drawer")
                .ghost()
                .action_id("mobile.drawer.scrim")
                .on_press(move |_| on_dismiss()),
        )
        .opacity(0.01),
    )
    .grow(1);

    let overlay = match state.anchor {
        DrawerAnchor::Start => View::HStack(vec![panel, scrim]),
        DrawerAnchor::End => View::HStack(vec![scrim, panel]),
    };
    View::ZStack(vec![content, overlay])
}

/// One tab entry in a mobile [`bottom_navigation_view`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BottomNavItem {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub badge: Option<String>,
}

impl BottomNavItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>, icon: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: icon.into(),
            badge: None,
        }
    }

    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
}

/// Build a mobile bottom navigation bar with >=44dp touch targets and badges.
pub fn bottom_navigation_view<F>(
    items: &[BottomNavItem],
    selected_id: &str,
    mut on_select: F,
) -> View
where
    F: FnMut(String) + 'static,
{
    let shared_cb = std::rc::Rc::new(std::cell::RefCell::new(move |id: String| on_select(id)));
    let tabs = items
        .iter()
        .take(5)
        .map(|item| {
            let is_selected = item.id == selected_id;
            let id = item.id.clone();
            let cb = std::rc::Rc::clone(&shared_cb);
            let mut btn = ButtonView::new(item.label.clone())
                .icon(item.icon.clone())
                .large()
                .action_id(format!("mobile.bottom_nav.{}", item.id))
                .on_press(move |_| {
                    (cb.borrow_mut())(id.clone());
                });
            btn = if is_selected {
                btn.primary()
            } else {
                btn.ghost()
            };
            if let Some(badge) = &item.badge {
                btn = btn.tooltip(format!("{} ({badge})", item.label));
            }
            let button_view =
                View::Button(btn).frame(Some(MIN_TOUCH_TARGET_DP), Some(MIN_TOUCH_TARGET_DP));
            if let Some(badge) = &item.badge {
                View::HStack(vec![
                    button_view,
                    View::Badge(crate::view::BadgeView::new(badge.clone())),
                ])
                .grow(1)
            } else {
                button_view.grow(1)
            }
        })
        .collect::<Vec<_>>();
    View::Card(vec![View::HStack(tabs)])
}

/// Height preset for a [`BottomSheetState`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SheetDetent {
    #[default]
    Half,
    Full,
    Custom(f32),
}

/// State for a swipe-dismissible mobile bottom sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct BottomSheetState {
    pub open: bool,
    pub detent: SheetDetent,
    pub drag_down_dp: f32,
}

impl Default for BottomSheetState {
    fn default() -> Self {
        Self {
            open: false,
            detent: SheetDetent::Half,
            drag_down_dp: 0.0,
        }
    }
}

impl BottomSheetState {
    pub fn open_with(&mut self, detent: SheetDetent) {
        self.open = true;
        self.detent = detent;
        self.drag_down_dp = 0.0;
    }

    pub fn update_swipe_down(&mut self, delta_y_dp: f32) {
        self.drag_down_dp = delta_y_dp.max(0.0);
    }

    /// Dismisses the sheet if dragged downward past 80dp.
    pub fn end_swipe(&mut self) -> bool {
        if self.drag_down_dp >= 80.0 {
            self.open = false;
        }
        self.drag_down_dp = 0.0;
        self.open
    }

    /// Dismisses the sheet on a fast downward flick (`dp/s`) or past 80dp.
    pub fn end_swipe_with_velocity(&mut self, velocity_y_dp_per_sec: f32) -> bool {
        let fling_dismiss = velocity_y_dp_per_sec.is_finite()
            && velocity_y_dp_per_sec >= SWIPE_FLING_VELOCITY_DP_PER_SEC;
        if fling_dismiss || self.drag_down_dp >= 80.0 {
            self.open = false;
        }
        self.drag_down_dp = 0.0;
        self.open
    }

    pub fn resolved_height_dp(&self, viewport_height: f32) -> f32 {
        let target = match self.detent {
            SheetDetent::Half => viewport_height * 0.5,
            SheetDetent::Full => (viewport_height - 48.0).max(160.0),
            SheetDetent::Custom(h) => h.max(120.0),
        };
        (target - self.drag_down_dp).max(0.0)
    }
}

/// Compose a modal bottom sheet over `content` when `state.open` is true.
pub fn bottom_sheet_view(
    state: &BottomSheetState,
    viewport_height: f32,
    content: View,
    sheet_body: View,
    mut on_dismiss: impl FnMut() + 'static,
) -> View {
    if !state.open {
        return content;
    }
    let sheet_h = state.resolved_height_dp(viewport_height).round() as u32;
    let scrim = View::from(
        View::Button(
            ButtonView::new("Dismiss sheet")
                .ghost()
                .action_id("mobile.bottom_sheet.scrim")
                .on_press(move |_| on_dismiss()),
        )
        .opacity(0.01),
    )
    .grow(1);
    let sheet = View::Card(vec![sheet_body]).frame(None, Some(sheet_h.max(MIN_TOUCH_TARGET_DP)));
    View::ZStack(vec![content, View::VStack(vec![scrim, sheet])])
}

/// State for a swipe-to-reveal row (`SwipeActions`).
#[derive(Debug, Clone, PartialEq)]
pub struct SwipeActionsState {
    pub offset_dp: f32,
    pub max_reveal_dp: f32,
    pub revealed: bool,
}

impl Default for SwipeActionsState {
    fn default() -> Self {
        Self {
            offset_dp: 0.0,
            max_reveal_dp: 96.0,
            revealed: false,
        }
    }
}

impl SwipeActionsState {
    pub fn update_swipe(&mut self, delta_x_dp: f32) {
        let max_r = if self.max_reveal_dp.is_finite() {
            self.max_reveal_dp.max(0.0)
        } else {
            96.0
        };
        let base = if self.revealed { -max_r } else { 0.0 };
        let delta = if delta_x_dp.is_finite() {
            delta_x_dp
        } else {
            0.0
        };
        self.offset_dp = (base + delta).clamp(-max_r, 0.0);
    }

    pub fn end_swipe(&mut self) -> bool {
        self.revealed = self.offset_dp.abs() >= self.max_reveal_dp * 0.45;
        self.offset_dp = if self.revealed {
            -self.max_reveal_dp
        } else {
            0.0
        };
        self.revealed
    }

    /// Commits reveal/hide using horizontal velocity (`dp/s`, negative = leftward) or 45% threshold.
    pub fn end_swipe_with_velocity(&mut self, velocity_x_dp_per_sec: f32) -> bool {
        let vel = if velocity_x_dp_per_sec.is_finite() {
            velocity_x_dp_per_sec
        } else {
            0.0
        };
        self.revealed = if vel <= -SWIPE_FLING_VELOCITY_DP_PER_SEC {
            true
        } else if vel >= SWIPE_FLING_VELOCITY_DP_PER_SEC {
            false
        } else {
            self.offset_dp.abs() >= self.max_reveal_dp * 0.45
        };
        self.offset_dp = if self.revealed {
            -self.max_reveal_dp
        } else {
            0.0
        };
        self.revealed
    }
}

/// Compose a row with revealed trailing swipe actions when `state.revealed` is true.
pub fn swipe_actions_view(
    state: &SwipeActionsState,
    row_content: View,
    action_label: &str,
    mut on_action: impl FnMut() + 'static,
) -> View {
    if !state.revealed {
        return row_content;
    }
    let action_btn = View::Button(
        ButtonView::new(action_label)
            .large()
            .destructive()
            .action_id("mobile.swipe_actions.primary")
            .on_press(move |_| on_action()),
    )
    .frame(Some(88), Some(MIN_TOUCH_TARGET_DP));
    View::HStack(vec![row_content.grow(1), action_btn])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Viewport};
    use crate::testing::UiTestHarness;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn long_press_fires_after_500ms_and_cancels_on_movement() {
        let t0 = Instant::now();
        let mut rec = LongPressRecognizer::default();
        rec.on_down(100.0, 100.0, t0);
        assert!(!rec.poll(t0 + Duration::from_millis(300)));
        rec.on_move(104.0, 103.0);
        assert!(!rec.is_cancelled());
        assert!(rec.poll(t0 + Duration::from_millis(500)));
        assert!(rec.is_triggered());

        let mut moved = LongPressRecognizer::default();
        moved.on_down(100.0, 100.0, t0);
        moved.on_move(130.0, 100.0);
        assert!(moved.is_cancelled());
        assert!(!moved.poll(t0 + Duration::from_millis(600)));
    }

    #[test]
    fn drawer_swipe_and_scrim_dismiss_work_in_harness() {
        struct DrawerApp {
            state: Rc<RefCell<DrawerState>>,
        }
        impl App for DrawerApp {
            fn view(&mut self) -> View {
                let s = self.state.borrow().clone();
                let st = Rc::clone(&self.state);
                drawer_view(
                    &s,
                    View::Text("Main Content".into()),
                    View::Text("Navigation".into()),
                    move || st.borrow_mut().set_open(false),
                )
            }
        }
        let state = Rc::new(RefCell::new(DrawerState::new(DrawerAnchor::Start, 260.0)));
        state.borrow_mut().begin_swipe();
        state.borrow_mut().update_swipe(140.0);
        assert!(state.borrow_mut().end_swipe());

        let mut harness = UiTestHarness::new(
            DrawerApp {
                state: Rc::clone(&state),
            },
            Viewport {
                width: 390,
                height: 844,
            },
        )
        .expect("drawer harness builds");
        assert!(
            serde_json::to_string(harness.tree())
                .unwrap()
                .contains("Navigation")
        );
        let scrim_id = harness
            .find_button("Close drawer")
            .expect("scrim button exists");
        harness
            .click_button(scrim_id)
            .expect("scrim dismiss clicks");
        assert!(!state.borrow().open);
    }

    #[test]
    fn bottom_navigation_switches_tabs_with_44dp_targets() {
        struct NavApp {
            selected: Rc<RefCell<String>>,
        }
        impl App for NavApp {
            fn view(&mut self) -> View {
                let sel = self.selected.borrow().clone();
                let target = Rc::clone(&self.selected);
                let items = vec![
                    BottomNavItem::new("home", "Home", "home"),
                    BottomNavItem::new("mixer", "Mixer", "sliders").badge("3"),
                    BottomNavItem::new("files", "Files", "folder"),
                ];
                bottom_navigation_view(&items, &sel, move |id| {
                    *target.borrow_mut() = id;
                })
            }
        }
        let selected = Rc::new(RefCell::new("home".to_owned()));
        let mut harness = UiTestHarness::new(
            NavApp {
                selected: Rc::clone(&selected),
            },
            Viewport {
                width: 390,
                height: 844,
            },
        )
        .expect("bottom nav builds");
        let mixer_id = harness.find_button("Mixer").expect("mixer tab exists");
        let metrics = harness.layout_metrics(mixer_id).expect("mixer metrics");
        assert!(metrics.bounds[2] >= 44.0 && metrics.bounds[3] >= 44.0);
        harness.click_button(mixer_id).expect("click mixer tab");
        assert_eq!(selected.borrow().as_str(), "mixer");
    }

    #[test]
    fn bottom_sheet_and_swipe_actions_handle_gestures_and_actions() {
        let mut sheet = BottomSheetState::default();
        sheet.open_with(SheetDetent::Half);
        sheet.update_swipe_down(100.0);
        assert!(!sheet.end_swipe());

        let mut swipe = SwipeActionsState::default();
        swipe.update_swipe(-60.0);
        assert!(swipe.end_swipe());

        struct SwipeApp {
            swipe: SwipeActionsState,
            deleted: Rc<RefCell<bool>>,
        }
        impl App for SwipeApp {
            fn view(&mut self) -> View {
                let deleted = Rc::clone(&self.deleted);
                swipe_actions_view(
                    &self.swipe,
                    View::Text("Track 1".into()),
                    "Delete",
                    move || {
                        *deleted.borrow_mut() = true;
                    },
                )
            }
        }
        let deleted = Rc::new(RefCell::new(false));
        let mut harness = UiTestHarness::new(
            SwipeApp {
                swipe,
                deleted: Rc::clone(&deleted),
            },
            Viewport {
                width: 390,
                height: 844,
            },
        )
        .expect("swipe row builds");
        let del_id = harness.find_button("Delete").expect("delete button exists");
        harness.click_button(del_id).expect("click swipe delete");
        assert!(*deleted.borrow());
    }

    #[test]
    fn drawer_and_swipe_sanitize_non_finite_and_inverted_inputs() {
        let mut drawer = DrawerState::new(DrawerAnchor::Start, f32::NAN);
        assert!(drawer.width_dp.is_finite());
        drawer.update_swipe(f32::NAN);
        assert!(drawer.visible_width_dp().is_finite());

        let mut swipe = SwipeActionsState {
            max_reveal_dp: -10.0,
            ..Default::default()
        };
        swipe.update_swipe(f32::NAN);
        assert!(swipe.offset_dp.is_finite());
    }

    #[test]
    fn swipe_velocity_fling_rubber_band_and_spring_settle() {
        let mut drawer = DrawerState::new(DrawerAnchor::Start, 280.0);
        drawer.update_swipe(20.0);
        assert!(drawer.end_swipe_with_velocity(500.0));
        drawer.update_swipe_rubber_band(40.0, 0.35);
        assert!(drawer.drag_offset_dp.unwrap() > 280.0);

        let mut sheet = BottomSheetState::default();
        sheet.open_with(SheetDetent::Half);
        sheet.update_swipe_down(15.0);
        assert!(!sheet.end_swipe_with_velocity(450.0));

        let mut swipe = SwipeActionsState::default();
        swipe.update_swipe(-10.0);
        assert!(swipe.end_swipe_with_velocity(-420.0));
        assert!(!swipe.end_swipe_with_velocity(420.0));

        let (mut pos, mut vel) = (100.0, -300.0);
        for _ in 0..120 {
            (pos, vel) = swipe_spring_step(pos, vel, 0.0, 220.0, 28.0, 1.0 / 60.0);
        }
        assert_eq!((pos, vel), (0.0, 0.0));
    }
}
