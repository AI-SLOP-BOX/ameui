use super::*;

fn tree_with_shared(key: &str) -> crate::view::ViewTree {
    let source = format!(
        r#"
app HeroBridge {{
  window {{ title: "hero" size: 400, 300 min_size: 240, 160 }}
  view {{
    Card {{ Text("hero") }}.shared_element("{key}")
  }}
}}
"#
    );
    let runtime = crate::lang::compile("hero_bridge.ame", &source).expect("compiles");
    runtime.view_tree().expect("lowers")
}

#[test]
fn marker_key_becomes_a_pinnable_hero_match_and_flight() {
    let source = tree_with_shared("hero_a");
    let destination = tree_with_shared("hero_a");
    let matches = hero_matches_between_trees(&source, &destination, |_, key, is_destination| {
        let rect = HeroRect::new(0.0, 0.0, 50.0, 50.0);
        let snapshot = if is_destination {
            HeroSnapshot::destination(
                HeroRect::new(100.0, 100.0, 80.0, 80.0),
                4.0,
                HeroColor::WHITE,
                HeroLayer::Scene(2),
                1,
            )
        } else {
            HeroSnapshot::source(
                rect,
                4.0,
                HeroColor::WHITE,
                HeroLayer::Scene(1),
                0,
            )
        };
        assert_eq!(key, "hero_a");
        Some(snapshot)
    });
    assert_eq!(matches.paired.len(), 1);
    assert!(matches.source_only.is_empty() && matches.destination_only.is_empty());
    let flights = hero_flights(matches, 100);
    assert_eq!(flights.len(), 1);
    let frames = hero_frames(&flights);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].clip, HeroLayer::Flight);
    assert_eq!(frames[0].owner, HeroOwner::Flight);
    assert_eq!(frames[0].rect, HeroRect::new(0.0, 0.0, 50.0, 50.0));
}

#[test]
fn missing_measurements_leave_an_empty_scene() {
    let tree = tree_with_shared("hero_b");
    let scene = hero_scene_from_tree(&tree, |_, _| None);
    assert!(match_heroes(&scene, &HeroScene::new()).paired.is_empty());
}

fn source_scene(x: f32) -> HeroScene {
    let mut scene = HeroScene::new();
    scene.insert(
        HeroId::new("pin"),
        HeroSnapshot::source(
            HeroRect::new(x, 10.0, 40.0, 30.0),
            2.0,
            HeroColor::WHITE,
            HeroLayer::Scene(1),
            0,
        ),
    );
    scene
}

fn destination_scene(x: f32) -> HeroScene {
    let mut scene = HeroScene::new();
    scene.insert(
        HeroId::new("pin"),
        HeroSnapshot::destination(
            HeroRect::new(x, 20.0, 60.0, 70.0),
            6.0,
            HeroColor::WHITE,
            HeroLayer::Scene(2),
            1,
        ),
    );
    scene
}

#[test]
fn driver_decides_one_flight_for_a_newly_matched_id() {
    let flights = driver_decides_flights(&source_scene(0.0), &destination_scene(100.0), 120);
    assert_eq!(flights.len(), 1);
    assert_eq!(flights[0].id(), &HeroId::new("pin"));
    let frame = flights[0].frame();
    assert_eq!(frame.rect, HeroRect::new(0.0, 10.0, 40.0, 30.0));
    assert_eq!(frame.clip, HeroLayer::Flight);
    assert_eq!(frame.owner, HeroOwner::Flight);
}

#[test]
fn driver_decides_nothing_for_unmarked_or_one_sided_scenes() {
    let empty = HeroScene::new();
    assert!(driver_decides_flights(&empty, &empty, 120).is_empty());
    assert!(driver_decides_flights(&source_scene(0.0), &empty, 120).is_empty());
    assert!(driver_decides_flights(&empty, &destination_scene(100.0), 120).is_empty());
    // A key only on one side is a one-sided id, never a flight.
    let mut other = HeroScene::new();
    other.insert(
        HeroId::new("other"),
        HeroSnapshot::source(
            HeroRect::new(0.0, 0.0, 1.0, 1.0),
            0.0,
            HeroColor::WHITE,
            HeroLayer::Scene(1),
            0,
        ),
    );
    assert!(driver_decides_flights(&source_scene(0.0), &other, 120).is_empty());
}

#[test]
fn node_bridge_finds_the_same_marker_as_the_tree_bridge() {
    let tree = tree_with_shared("hero_node");
    let from_tree = hero_scene_from_tree(&tree, |_, _| {
        Some(HeroSnapshot::source(
            HeroRect::new(0.0, 0.0, 5.0, 5.0),
            0.0,
            HeroColor::WHITE,
            HeroLayer::Scene(0),
            0,
        ))
    });
    let from_node = hero_scene_from_node(&tree.root, |_, _| {
        Some(HeroSnapshot::source(
            HeroRect::new(0.0, 0.0, 5.0, 5.0),
            0.0,
            HeroColor::WHITE,
            HeroLayer::Scene(0),
            0,
        ))
    });
    assert!(!from_node.is_empty());
    assert_eq!(
        from_node.get(&HeroId::new("hero_node")).is_some(),
        from_tree.get(&HeroId::new("hero_node")).is_some()
    );
}
