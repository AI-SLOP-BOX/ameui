use super::flight::{HeroFlight, HeroFrame};
use super::types::{HeroId, HeroMatches, HeroOwner, HeroScene, HeroSnapshot, match_heroes};

/// Register every `.shared_element("key")` marker of a built tree into a hero
/// scene. The host supplies measured snapshots (rect/radius/colour/clip/z) via
/// `measure`; the stable id comes from the marker's accessibility name. A
/// duplicate key inside one tree displaces the earlier snapshot, which is the
/// existing conflict rule of [`HeroScene::insert`].
pub fn hero_scene_from_tree<F>(tree: &crate::view::ViewTree, measure: F) -> HeroScene
where
    F: FnMut(&crate::view::ViewNode, &str) -> Option<HeroSnapshot>,
{
    hero_scene_from_node(&tree.root, measure)
}

/// Same bridge as [`hero_scene_from_tree`] for a subtree root. The renderer's
/// paint walk owns a `&ViewNode` (not the whole tree), so this is the entry it
/// uses to publish markers each frame. Duplicate keys displace earlier
/// snapshots exactly as in the tree-level form.
pub fn hero_scene_from_node<F>(root: &crate::view::ViewNode, mut measure: F) -> HeroScene
where
    F: FnMut(&crate::view::ViewNode, &str) -> Option<HeroSnapshot>,
{
    fn markers<'a>(
        node: &'a crate::view::ViewNode,
        out: &mut Vec<(&'a crate::view::ViewNode, String)>,
    ) {
        if let Some(marker) = node
            .modifiers
            .as_deref()
            .and_then(|m| m.shared_element.as_ref())
            && !marker.key.is_empty()
        {
            out.push((node, marker.key.clone()));
        } else if let crate::view::ViewKind::Cursor { name } = &node.kind
            && name == crate::dsl_runtime_parity::SHARED_ELEMENT_MARKER
            && let Some(key) = node
                .accessibility
                .as_ref()
                .and_then(|properties| properties.name.as_deref())
                .and_then(crate::dsl_runtime_parity::parse_shared_element_detail)
        {
            out.push((node, key));
        }
        for child in &node.children {
            markers(child, out);
        }
    }

    let mut found = Vec::new();
    markers(root, &mut found);
    let mut scene = HeroScene::new();
    for (node, key) in found {
        if let Some(snapshot) = measure(node, &key) {
            scene.insert(HeroId::new(key), snapshot);
        }
    }
    scene
}

/// Match two built trees by their shared-element ids. `is_destination` lets a
/// single host measurer tag endpoint ownership without duplicating logic.
pub fn hero_matches_between_trees<F>(
    source: &crate::view::ViewTree,
    destination: &crate::view::ViewTree,
    mut measure: F,
) -> HeroMatches
where
    F: FnMut(&crate::view::ViewNode, &str, bool) -> Option<HeroSnapshot>,
{
    let src = hero_scene_from_tree(source, |node, key| measure(node, key, false));
    let dst = hero_scene_from_tree(destination, |node, key| measure(node, key, true));
    match_heroes(&src, &dst)
}

/// Start one flight per matched pair. Unmatched ids stay in place (they are
/// still reported in [`HeroMatches`] for hosts that need a one-sided fade).
pub fn hero_flights(matches: HeroMatches, duration_ms: u64) -> Vec<HeroFlight> {
    matches
        .paired
        .into_iter()
        .filter_map(|(id, source, destination)| {
            HeroFlight::begin(id, source, destination, duration_ms).ok()
        })
        .collect()
}

/// Pure decision step for the renderer's per-frame auto-driver.
///
/// `previous` is the scene captured on the last painted frame and `next` the
/// scene captured now; both are built by the same source-tagged measurer. The
/// previous frame is retagged as the source and the current one as the
/// destination, then matched by shared id. Every newly matching id yields one
/// flight; absent markers or an empty side yield none, so an unmarked tree is
/// a strict no-op. No clock, renderer or tree access happens here — hosts and
/// pins can call this directly with two plain scenes.
pub fn driver_decides_flights(
    previous: &HeroScene,
    next: &HeroScene,
    duration_ms: u64,
) -> Vec<HeroFlight> {
    if previous.is_empty() || next.is_empty() {
        return Vec::new();
    }
    let source = previous.with_owner(HeroOwner::Source);
    let destination = next.with_owner(HeroOwner::Destination);
    hero_flights(match_heroes(&source, &destination), duration_ms)
}

/// Frames for all flights, in matched order. Pure: no clock is consulted.
pub fn hero_frames(flights: &[HeroFlight]) -> Vec<HeroFrame> {
    flights.iter().map(HeroFlight::frame).collect()
}

/// Public one-line bridge for the host's flight-layer draw pass:
/// `ame_ui::hero_transition::paint_flight_frames(&mut scene, &frames);`
/// The frames come from [`hero_frames`] after `HeroFlight::update(dt_ms)`.
pub fn paint_flight_frames(scene: &mut vello::Scene, frames: &[HeroFrame]) {
    crate::widgets::inspector_helpers::hero_flight::paint_hero_frames(scene, frames);
}

#[cfg(test)]
mod modifier_tests {
    use super::*;
    use crate::hero_transition::types::{HeroColor, HeroLayer, HeroRect};
    use crate::view::{ModifierBag, View};
    use crate::widget_markers::SharedElementMarker;

    #[test]
    fn hero_scene_from_node_reads_modifier_bag_shared_element() {
        let tree = View::Text("Hero".to_owned())
            .with_modifiers(ModifierBag {
                shared_element: Some(SharedElementMarker {
                    key: "card_1".to_owned(),
                }),
                ..Default::default()
            })
            .build()
            .expect("tree builds")
            .tree;

        let scene = hero_scene_from_tree(&tree, |_node, _key| {
            Some(HeroSnapshot::source(
                HeroRect::new(0.0, 0.0, 120.0, 80.0),
                12.0,
                HeroColor::WHITE,
                HeroLayer::Scene(0),
                0,
            ))
        });
        assert!(scene.get(&HeroId::new("card_1")).is_some());
    }
}
