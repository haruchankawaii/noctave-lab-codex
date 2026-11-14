//! Persistent, deterministic force layout for an interactive chord graph.
//!
//! Positions live in world coordinates, independently of viewport pan/zoom.
//! Clicking a different chord changes spring emphasis without rebuilding the
//! picture. Nodes can be dragged; while held, physics never moves that node.

use crate::chord_map::{ChordGraph, ChordId, MapStyle};
use crate::harmony::TonalMode;
use egui::{Pos2, Vec2};
use std::collections::HashMap;

const WORLD_LIMIT: f32 = 470.0;
const SEPARATION: f32 = 75.0;
const MAX_SPEED: f32 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayoutContext {
    root: u8,
    mode: TonalMode,
    style: MapStyle,
    chromatic: bool,
    sevenths: bool,
    borrowed: bool,
    secondary_dominants: bool,
}

impl LayoutContext {
    fn from_graph(graph: &ChordGraph) -> Self {
        let options = graph.options;
        Self {
            root: options.key_root,
            mode: options.mode,
            style: options.style,
            chromatic: options.chromatic,
            sevenths: options.sevenths,
            borrowed: options.borrowed,
            secondary_dominants: options.secondary_dominants,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct GraphLayout {
    positions: HashMap<ChordId, Pos2>,
    velocities: HashMap<ChordId, Vec2>,
    anchors: HashMap<ChordId, Pos2>,
    context: Option<LayoutContext>,
    ids: Vec<ChordId>,
    settling_frames: usize,
    simulation_frames: usize,
    active_selection: Option<ChordId>,
}

impl GraphLayout {
    /// Refresh topology while retaining existing positions if only the current
    /// selection or its optional custom chord changed.
    pub fn sync(&mut self, graph: &ChordGraph) {
        let context = LayoutContext::from_graph(graph);
        if self.context != Some(context) {
            self.reset(graph);
            return;
        }
        let ids: Vec<_> = graph.nodes.iter().map(|node| node.id).collect();
        if self.ids == ids {
            return;
        }
        self.positions.retain(|id, _| ids.contains(id));
        self.velocities.retain(|id, _| ids.contains(id));
        self.anchors.retain(|id, _| ids.contains(id));
        for (index, node) in graph.nodes.iter().enumerate() {
            let anchor = seed_position(graph, index);
            self.positions.entry(node.id).or_insert(anchor);
            self.velocities.entry(node.id).or_insert(Vec2::ZERO);
            self.anchors.entry(node.id).or_insert(anchor);
        }
        self.ids = ids;
        self.settling_frames = 0;
        self.simulation_frames = 0;
    }

    pub fn reset(&mut self, graph: &ChordGraph) {
        self.positions.clear();
        self.velocities.clear();
        self.anchors.clear();
        self.ids.clear();
        self.context = Some(LayoutContext::from_graph(graph));
        for (index, node) in graph.nodes.iter().enumerate() {
            let anchor = seed_position(graph, index);
            self.positions.insert(node.id, anchor);
            self.anchors.insert(node.id, anchor);
            self.velocities.insert(node.id, Vec2::ZERO);
            self.ids.push(node.id);
        }
        self.settling_frames = 0;
        self.simulation_frames = 0;
        self.active_selection = None;
    }

    pub fn position(&self, id: ChordId) -> Option<Pos2> {
        self.positions.get(&id).copied()
    }

    pub fn positions(&self) -> &HashMap<ChordId, Pos2> {
        &self.positions
    }

    /// World extent including the circles' 35-unit radius. Empty layouts have a
    /// usable extent, so fitting a newly opened viewport never divides by zero.
    pub fn bounds(&self) -> egui::Rect {
        if self.positions.is_empty() {
            return egui::Rect::from_center_size(Pos2::ZERO, Vec2::splat(840.0));
        }
        let mut extent = egui::Rect::NOTHING;
        for &position in self.positions.values() {
            extent.extend_with(position);
        }
        extent.expand(35.0)
    }

    /// Dragging changes the node's local anchor as well as its location, so it
    /// remains near the user's chosen position after release rather than snapping
    /// back to a preset circle.
    pub fn set_position(&mut self, id: ChordId, position: Pos2) {
        if !self.positions.contains_key(&id) || !position.x.is_finite() || !position.y.is_finite() {
            return;
        }
        let position = bounded(position);
        self.positions.insert(id, position);
        self.anchors.insert(id, position);
        self.velocities.insert(id, Vec2::ZERO);
        self.settling_frames = 0;
        self.simulation_frames = 0;
    }

    /// Advance at most one bounded simulation step. Returns whether another
    /// animation frame is useful. Invalid delta times do not modify positions.
    pub fn step(
        &mut self,
        graph: &ChordGraph,
        selected: ChordId,
        dt: f32,
        held: Option<ChordId>,
    ) -> bool {
        self.sync(graph);
        if !dt.is_finite() || dt <= 0.0 || self.ids.is_empty() {
            return false;
        }
        let dt = dt.min(1.0 / 30.0);
        if self.active_selection != Some(selected) || held.is_some() {
            self.active_selection = Some(selected);
            self.simulation_frames = 0;
            self.settling_frames = 0;
        }
        if self.simulation_frames >= 200 {
            return false;
        }
        self.simulation_frames += 1;
        let mut forces = vec![Vec2::ZERO; self.ids.len()];
        let points: Vec<_> = self.ids.iter().map(|id| self.positions[id]).collect();
        for a in 0..self.ids.len() {
            for b in a + 1..self.ids.len() {
                let delta = points[a] - points[b];
                let distance = delta.length();
                let direction = if distance > 0.01 {
                    delta / distance
                } else {
                    deterministic_direction(a, b)
                };
                let repulsion = 22_000.0 / (distance * distance + 1_200.0);
                let collision = (SEPARATION - distance).max(0.0) * 18.0;
                let force = direction * (repulsion + collision);
                forces[a] += force;
                forces[b] -= force;
            }
        }
        for (index, &id) in self.ids.iter().enumerate() {
            // Soft anchors preserve a readable spread without fixing chords to
            // rings. A dragged anchor is the user's own layout choice.
            forces[index] += (self.anchors[&id] - points[index]) * 0.9;
            forces[index] -= points[index].to_vec2() * 0.012;
        }
        for edge in &graph.edges {
            let active = edge.from == selected || edge.to == selected;
            // Non-selected connections remain a weak topology hint, not a net
            // of equally strong springs pulling all 48 nodes into one knot.
            let Some(a) = self.ids.iter().position(|&id| id == edge.from) else {
                continue;
            };
            let Some(b) = self.ids.iter().position(|&id| id == edge.to) else {
                continue;
            };
            let delta = points[b] - points[a];
            let distance = delta.length();
            if distance <= 0.01 {
                continue;
            }
            let strength = if active { 0.075 } else { 0.004 };
            let natural_length = if active { 180.0 } else { 245.0 };
            let force = delta / distance * (distance - natural_length) * strength;
            forces[a] += force;
            forces[b] -= force;
        }

        let mut largest_movement = 0.0_f32;
        for (index, &id) in self.ids.iter().enumerate() {
            if held == Some(id) {
                self.velocities.insert(id, Vec2::ZERO);
                continue;
            }
            let mut velocity = (self.velocities[&id] + forces[index] * dt) * (-4.8 * dt).exp();
            let speed = velocity.length();
            if speed > MAX_SPEED {
                velocity *= MAX_SPEED / speed;
            }
            let mut next = bounded(points[index] + velocity * dt);
            if !next.x.is_finite() || !next.y.is_finite() {
                next = self.anchors[&id];
                velocity = Vec2::ZERO;
            }
            largest_movement = largest_movement.max(next.distance(points[index]));
            self.positions.insert(id, next);
            self.velocities.insert(id, velocity);
        }
        self.separate_collisions(held);
        if largest_movement < 0.012 && held.is_none() {
            self.settling_frames += 1;
        } else {
            self.settling_frames = 0;
        }
        (self.settling_frames < 12 && self.simulation_frames < 200) || held.is_some()
    }

    /// Hit-testing uses the actual round node radius in world coordinates.
    pub fn nearest(&self, position: Pos2, radius: f32) -> Option<ChordId> {
        if !position.x.is_finite() || !position.y.is_finite() || !radius.is_finite() || radius < 0.0
        {
            return None;
        }
        self.ids
            .iter()
            .copied()
            .filter_map(|id| {
                let distance = self.positions[&id].distance_sq(position);
                (distance <= radius * radius).then_some((id, distance))
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(id, _)| id)
    }

    fn separate_collisions(&mut self, held: Option<ChordId>) {
        // A projection pass guarantees circles separate even when the user drags
        // directly onto a node. The held node stays under the pointer.
        for _ in 0..4 {
            for a in 0..self.ids.len() {
                for b in a + 1..self.ids.len() {
                    let a_id = self.ids[a];
                    let b_id = self.ids[b];
                    let a_pos = self.positions[&a_id];
                    let b_pos = self.positions[&b_id];
                    let delta = a_pos - b_pos;
                    let distance = delta.length();
                    if distance >= SEPARATION {
                        continue;
                    }
                    let direction = if distance > 0.01 {
                        delta / distance
                    } else {
                        deterministic_direction(a, b)
                    };
                    let shift = direction * (SEPARATION - distance + 0.05);
                    match (held == Some(a_id), held == Some(b_id)) {
                        (true, false) => {
                            self.positions.insert(b_id, bounded(b_pos - shift));
                        }
                        (false, true) => {
                            self.positions.insert(a_id, bounded(a_pos + shift));
                        }
                        (false, false) => {
                            self.positions.insert(a_id, bounded(a_pos + shift * 0.5));
                            self.positions.insert(b_id, bounded(b_pos - shift * 0.5));
                        }
                        (true, true) => {}
                    }
                }
            }
        }
    }
}

fn seed_position(graph: &ChordGraph, index: usize) -> Pos2 {
    let node = &graph.nodes[index];
    if node.id == graph.tonic() {
        return Pos2::ZERO;
    }
    let non_tonic_index = graph.nodes[..index]
        .iter()
        .filter(|node| node.id != graph.tonic())
        .count();
    // A deterministic sunflower distribution starts as a free graph rather than
    // a chord-family wheel. The force solver then responds to actual topology.
    // The home chord stays near the center; adding a custom node does not reshuffle
    // previously present chords because sync retains their world positions.
    let slot = non_tonic_index as f32 + 1.0;
    let angle = -std::f32::consts::FRAC_PI_2 + slot * 2.399_963_1;
    let radius = slot.sqrt() * 62.0;
    Pos2::new(angle.cos() * radius, angle.sin() * radius)
}

fn bounded(position: Pos2) -> Pos2 {
    Pos2::new(
        position.x.clamp(-WORLD_LIMIT, WORLD_LIMIT),
        position.y.clamp(-WORLD_LIMIT, WORLD_LIMIT),
    )
}

fn deterministic_direction(a: usize, b: usize) -> Vec2 {
    let angle = ((a * 37 + b * 17) % 360) as f32 * std::f32::consts::PI / 180.0;
    Vec2::new(angle.cos(), angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord_map::{GraphOptions, build_graph};
    use crate::harmony::ChordQuality;

    #[test]
    fn simulation_is_finite_bounded_and_separates_all_forty_eight_nodes() {
        for &style in MapStyle::ALL {
            let graph = build_graph(GraphOptions {
                style,
                chromatic: true,
                ..Default::default()
            });
            let mut layout = GraphLayout::default();
            layout.sync(&graph);
            for _ in 0..200 {
                layout.step(&graph, graph.tonic(), 1.0 / 60.0, None);
            }
            assert_eq!(layout.positions.len(), 48);
            for point in layout.positions.values() {
                assert!(point.x.is_finite() && point.y.is_finite());
                assert!(point.x.abs() <= WORLD_LIMIT && point.y.abs() <= WORLD_LIMIT);
            }
            for (index, id) in layout.ids.iter().enumerate() {
                for other in &layout.ids[index + 1..] {
                    assert!(
                        layout.positions[id].distance(layout.positions[other]) >= SEPARATION - 0.5
                    );
                }
            }
        }
    }

    #[test]
    fn selection_changes_preserve_position_and_style_changes_reset_context() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            ..Default::default()
        });
        let mut layout = GraphLayout::default();
        layout.sync(&graph);
        let c = graph.tonic();
        let dragged = Pos2::new(450.0, 150.0);
        layout.set_position(c, dragged);
        let changed = build_graph(GraphOptions {
            chromatic: true,
            selected: Some(ChordId::new(1, ChordQuality::Major9)),
            ..Default::default()
        });
        layout.sync(&changed);
        assert_eq!(layout.position(c), Some(dragged));
        assert_eq!(layout.positions.len(), 49);
        layout.sync(&graph);
        assert_eq!(layout.position(c), Some(dragged));
        assert_eq!(layout.positions.len(), 48);
        let math = build_graph(GraphOptions {
            chromatic: true,
            style: MapStyle::JapaneseMathRock,
            ..Default::default()
        });
        layout.sync(&math);
        assert_ne!(layout.position(math.tonic()), Some(dragged));
        assert_eq!(layout.positions.len(), 48);
    }

    #[test]
    fn held_node_stays_fixed_even_when_dragged_onto_another_node() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            ..Default::default()
        });
        let mut layout = GraphLayout::default();
        layout.sync(&graph);
        let held = graph.tonic();
        let other = graph.nodes.iter().find(|node| node.id != held).unwrap().id;
        let position = layout.position(other).unwrap();
        layout.set_position(held, position);
        for _ in 0..80 {
            layout.step(&graph, held, 1.0 / 60.0, Some(held));
        }
        assert_eq!(layout.position(held), Some(position));
        assert!(layout.position(other).unwrap().distance(position) >= SEPARATION - 0.5);
    }

    #[test]
    fn malformed_inputs_do_not_poison_layout_and_hit_testing_is_circular() {
        let graph = build_graph(GraphOptions::default());
        let mut layout = GraphLayout::default();
        layout.sync(&graph);
        let tonic = graph.tonic();
        let position = layout.position(tonic).unwrap();
        layout.set_position(tonic, Pos2::new(f32::NAN, f32::INFINITY));
        assert_eq!(layout.position(tonic), Some(position));
        for dt in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            assert!(!layout.step(&graph, tonic, dt, None));
            assert_eq!(layout.position(tonic), Some(position));
        }
        assert_eq!(layout.nearest(position, 20.0), Some(tonic));
        assert_eq!(layout.nearest(position + Vec2::new(19.0, 19.0), 20.0), None);
        layout.set_position(tonic, Pos2::new(1e20, -1e20));
        assert_eq!(
            layout.position(tonic),
            Some(Pos2::new(WORLD_LIMIT, -WORLD_LIMIT))
        );
    }

    #[test]
    fn simulation_is_deterministic_for_the_same_graph_and_drag_inputs() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            style: MapStyle::Shoegaze,
            ..Default::default()
        });
        let mut a = GraphLayout::default();
        let mut b = GraphLayout::default();
        for turn in 0..90 {
            let selected = graph.nodes[turn % graph.nodes.len()].id;
            a.step(&graph, selected, 1.0 / 60.0, None);
            b.step(&graph, selected, 1.0 / 60.0, None);
        }
        assert_eq!(a.positions, b.positions);
    }

    #[test]
    fn animation_settles_and_bounds_are_usable_for_viewport_fitting() {
        let graph = build_graph(GraphOptions {
            chromatic: true,
            ..Default::default()
        });
        let mut layout = GraphLayout::default();
        assert!(layout.bounds().is_finite());
        for _ in 0..210 {
            layout.step(&graph, graph.tonic(), 1.0 / 60.0, None);
        }
        assert!(!layout.step(&graph, graph.tonic(), 1.0 / 60.0, None));
        let extent = layout.bounds();
        assert!(extent.width() > 0.0 && extent.height() > 0.0 && extent.is_finite());
        assert!(
            layout
                .positions
                .values()
                .all(|&position| extent.contains(position))
        );
        let selected = graph
            .nodes
            .iter()
            .find(|node| node.id != graph.tonic())
            .unwrap()
            .id;
        assert!(layout.step(&graph, selected, 1.0 / 60.0, None));
        assert_eq!(layout.simulation_frames, 1);
    }
}
