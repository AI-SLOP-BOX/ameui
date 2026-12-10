use super::*;

use std::cell::RefCell;
use std::rc::Rc;

use ame_ui::Breadcrumb;
use ame_ui::event::{ActionValue, AmeEvent};
use ame_ui::view::{BreadcrumbItem, breadcrumb_visible_indices};

fn trail() -> Vec<BreadcrumbItem> {
    vec![
        BreadcrumbItem::new("Home", "/"),
        BreadcrumbItem::new("Long Projects Directory Name", "/projects"),
        BreadcrumbItem::new("Deeply Nested Settings Page", "/settings"),
    ]
}

struct BreadcrumbClickApp {
    #[allow(clippy::type_complexity)]
    recorded: Rc<RefCell<Vec<(String, Option<ActionValue>)>>>,
}

impl App for BreadcrumbClickApp {
    fn view(&mut self) -> View {
        Breadcrumb(trail(), "navigate")
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked {
            action_id, value, ..
        } = event
        {
            self.recorded
                .borrow_mut()
                .push((action_id.clone(), value.clone()));
        }
    }
}

struct BreadcrumbWidthApp(u32);

impl App for BreadcrumbWidthApp {
    fn view(&mut self) -> View {
        Breadcrumb(trail(), "navigate").frame(Some(self.0), Some(72))
    }
}

fn painted_item_labels(harness: &mut UiTestHarness<BreadcrumbWidthApp>) -> Vec<String> {
    let allowed = [
        "Home",
        "Long Projects Directory Name",
        "Deeply Nested Settings Page",
    ];
    harness
        .painted_nodes()
        .expect("paint succeeds")
        .into_iter()
        .map(|node| node.label)
        .filter(|label| allowed.iter().any(|name| label == name))
        .collect()
}

/// PIN (REQ-480, part 1): clicking a navigable breadcrumb item fires the shared
/// action with that item's target as the action value.
#[test]
fn req480_breadcrumb_item_click_fires_action_with_target_value() {
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let app = BreadcrumbClickApp {
        recorded: Rc::clone(&recorded),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 640,
            height: 200,
        },
    )
    .expect("harness builds");

    let button = harness
        .find_button("Long Projects Directory Name")
        .expect("intermediate breadcrumb item is a button");
    assert!(harness.click_button(button).expect("click dispatches"));

    let events = recorded.borrow();
    assert!(
        events.iter().any(|(id, value)| {
            id == "navigate" && *value == Some(ActionValue::Text("/projects".to_owned()))
        }),
        "breadcrumb click must emit navigate with the item target, got {events:?}"
    );
}

/// PIN (REQ-480, part 2): the pure elision policy keeps the last item and drops
/// earlier ones once the available width can no longer hold the whole trail.
#[test]
fn req480_breadcrumb_visible_indices_policy() {
    let widths = [90.0, 160.0, 170.0];
    assert_eq!(
        breadcrumb_visible_indices(&widths, 600.0),
        vec![0, 1, 2],
        "a wide parent keeps every item"
    );
    let narrow = breadcrumb_visible_indices(&widths, 100.0);
    assert_eq!(
        narrow,
        vec![2],
        "a narrow parent keeps only the current page"
    );
    assert!(narrow.len() < widths.len());
}

/// PIN (REQ-480, part 3): through the real paint path, a 160px-wide panel paints
/// fewer breadcrumb item labels than a 400px panel, while the last item stays.
#[test]
fn req480_breadcrumb_elides_on_narrow_width_in_paint() {
    let mut wide = UiTestHarness::new(
        BreadcrumbWidthApp(400),
        Viewport {
            width: 640,
            height: 200,
        },
    )
    .expect("wide harness builds");
    let wide_labels = painted_item_labels(&mut wide);

    let mut narrow = UiTestHarness::new(
        BreadcrumbWidthApp(160),
        Viewport {
            width: 640,
            height: 200,
        },
    )
    .expect("narrow harness builds");
    let narrow_labels = painted_item_labels(&mut narrow);

    assert_eq!(wide_labels.len(), 3, "wide panel shows the whole trail");
    assert!(
        narrow_labels.len() < wide_labels.len(),
        "narrow panel must paint fewer items: wide={wide_labels:?}, narrow={narrow_labels:?}"
    );
    assert!(
        narrow_labels
            .iter()
            .any(|label| label == "Deeply Nested Settings Page"),
        "the current page is always retained: {narrow_labels:?}"
    );
}
