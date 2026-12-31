use std::collections::{HashMap, HashSet, VecDeque};

use eframe::egui::{Pos2, Rect, Vec2};

use crate::model::{
    CfgEdgeKind, CfgGraph, CfgNodeKind, MapEdgeKind, MapGraph, MapNodeKind, NodeId,
};

#[derive(Clone, Debug)]
pub struct NodeLayout {
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct GraphLayout {
    pub nodes: HashMap<NodeId, NodeLayout>,
    pub bounds: Rect,
}

impl GraphLayout {
    pub fn empty() -> Self {
        Self {
            nodes: HashMap::new(),
            bounds: Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 200.0)),
        }
    }
}

pub fn collapsible_regions(cfg: &CfgGraph) -> HashMap<NodeId, Vec<NodeId>> {
    let mut regions = HashMap::new();
    for node in &cfg.nodes {
        match node.kind {
            CfgNodeKind::LoopHeader => {
                let mut exit_targets = HashSet::new();
                let mut enter_targets = Vec::new();
                for e in &cfg.edges {
                    if e.from == node.id {
                        if e.kind == CfgEdgeKind::LoopExit {
                            exit_targets.insert(e.to);
                        } else if e.kind == CfgEdgeKind::LoopEnter {
                            enter_targets.push(e.to);
                        }
                    }
                }
                let mut hidden = Vec::new();
                let mut visited = HashSet::new();
                visited.insert(node.id);
                visited.insert(cfg.exit);
                for ex in &exit_targets {
                    visited.insert(*ex);
                }
                let mut stack = enter_targets;
                while let Some(curr) = stack.pop() {
                    if !visited.insert(curr) {
                        continue;
                    }
                    hidden.push(curr);
                    for e in &cfg.edges {
                        if e.from == curr && !e.kind.is_back_edge() {
                            stack.push(e.to);
                        }
                    }
                }
                if !hidden.is_empty() {
                    regions.insert(node.id, hidden);
                }
            }
            CfgNodeKind::Condition => {
                let mut branch_starts = Vec::new();
                for e in &cfg.edges {
                    if e.from == node.id && matches!(e.kind, CfgEdgeKind::True | CfgEdgeKind::False)
                    {
                        branch_starts.push(e.to);
                    }
                }
                if branch_starts.is_empty() {
                    continue;
                }
                let mut hidden = Vec::new();
                let mut visited = HashSet::new();
                visited.insert(node.id);
                visited.insert(cfg.exit);
                let mut stack = branch_starts;
                while let Some(curr) = stack.pop() {
                    if !visited.insert(curr) {
                        continue;
                    }
                    let only_local_incoming = cfg
                        .edges
                        .iter()
                        .filter(|e| e.to == curr && !e.kind.is_back_edge())
                        .all(|e| visited.contains(&e.from));
                    if only_local_incoming && curr != cfg.exit {
                        hidden.push(curr);
                        for e in &cfg.edges {
                            if e.from == curr && !e.kind.is_back_edge() {
                                stack.push(e.to);
                            }
                        }
                    }
                }
                if !hidden.is_empty() {
                    regions.insert(node.id, hidden);
                }
            }
            _ => {}
        }
    }
    regions
}

#[cfg(test)]
pub fn layout_cfg(cfg: &CfgGraph) -> GraphLayout {
    layout_cfg_with_collapsed(cfg, &HashSet::new()).0
}

pub fn layout_cfg_with_collapsed(
    cfg: &CfgGraph,
    collapsed: &HashSet<NodeId>,
) -> (GraphLayout, HashSet<NodeId>) {
    if cfg.nodes.is_empty() {
        return (GraphLayout::empty(), HashSet::new());
    }

    let regions = collapsible_regions(cfg);
    let mut hidden: HashSet<NodeId> = HashSet::new();
    for header in collapsed {
        if let Some(members) = regions.get(header) {
            for &m in members {
                hidden.insert(m);
            }
        }
    }

    let mut layer: HashMap<NodeId, usize> = HashMap::new();
    let mut queue = VecDeque::new();
    layer.insert(cfg.entry, 0);
    queue.push_back(cfg.entry);

    while let Some(u) = queue.pop_front() {
        let u_layer = layer[&u];
        for edge in &cfg.edges {
            if edge.from != u || edge.kind.is_back_edge() || hidden.contains(&edge.to) {
                continue;
            }
            let next_layer = u_layer + 1;
            let entry = layer.entry(edge.to).or_insert(next_layer);
            if next_layer > *entry && next_layer <= cfg.nodes.len() {
                *entry = next_layer;
                queue.push_back(edge.to);
            } else if *entry == next_layer && !queue.contains(&edge.to) {
                queue.push_back(edge.to);
            }
        }
    }

    let mut max_layer = layer.values().copied().max().unwrap_or(0);
    if max_layer > 0 && !hidden.contains(&cfg.exit) {
        layer.insert(
            cfg.exit,
            max_layer.max(layer.get(&cfg.exit).copied().unwrap_or(0)),
        );
        max_layer = layer.values().copied().max().unwrap_or(0);
    }

    for node in &cfg.nodes {
        if hidden.contains(&node.id) {
            continue;
        }
        if !layer.contains_key(&node.id) {
            max_layer += 1;
            layer.insert(node.id, max_layer);
        }
    }

    let mut rows: Vec<Vec<NodeId>> = vec![Vec::new(); max_layer + 1];
    for node in &cfg.nodes {
        if hidden.contains(&node.id) {
            continue;
        }
        let r = layer[&node.id];
        rows[r].push(node.id);
    }

    let h_gap = 32.0_f32;
    let v_gap = 32.0_f32;
    let mut nodes = HashMap::new();
    let mut y = 32.0_f32;

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for row in rows {
        if row.is_empty() {
            continue;
        }
        let sizes: Vec<Vec2> = row
            .iter()
            .map(|&id| cfg_node_size(&cfg.nodes[id].kind, &cfg.nodes[id].label))
            .collect();
        let row_width: f32 =
            sizes.iter().map(|s| s.x).sum::<f32>() + h_gap * (row.len().saturating_sub(1) as f32);
        let row_height: f32 = sizes.iter().map(|s| s.y).fold(NODE_H, f32::max);

        let mut x = -row_width * 0.5;
        for (i, &id) in row.iter().enumerate() {
            let size = sizes[i];
            let top = y + (row_height - size.y) * 0.5;
            let rect = Rect::from_min_size(Pos2::new(x, top), size);
            min_x = min_x.min(rect.min.x);
            max_x = max_x.max(rect.max.x);
            min_y = min_y.min(rect.min.y);
            max_y = max_y.max(rect.max.y);
            nodes.insert(id, NodeLayout { rect });
            x += size.x + h_gap;
        }
        y += row_height + v_gap;
    }

    let padding = 32.0;
    let bounds = if min_x.is_finite() {
        Rect::from_min_max(
            Pos2::new(min_x - padding, min_y - padding),
            Pos2::new(max_x + padding, max_y + padding),
        )
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 200.0))
    };

    (GraphLayout { nodes, bounds }, hidden)
}

/// Single-line node height, shared by CFG and map layouts (4 x 8px grid).
const NODE_H: f32 = 32.0;

/// Keep in sync with the flat renderer in ui.rs:
/// JetBrains Mono 12px advance (0.6em = 7.2px) plus a little slack for glyph
/// rounding at zoomed-out sizes, rounded to the 8px grid in `node_width`.
const NODE_CHAR_W: f32 = 7.6;
const NODE_PAD_X: f32 = 16.0;

fn round_up_8(value: f32) -> f32 {
    (value / 8.0).ceil() * 8.0
}

fn node_width(prefix: &str, label: &str) -> f32 {
    let chars = prefix.chars().count() + 1 + label.chars().count();
    round_up_8((chars as f32 * NODE_CHAR_W + NODE_PAD_X).clamp(112.0, 288.0))
}

fn cfg_node_size(kind: &CfgNodeKind, label: &str) -> Vec2 {
    let prefix = crate::ui::cfg_prefix(*kind);
    Vec2::new(node_width(prefix, label), NODE_H)
}

fn map_node_width(kind: MapNodeKind, label: &str) -> f32 {
    let prefix = crate::ui::map_prefix(kind, Some(false));
    node_width(prefix, label)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MapSlot {
    TopLeft,
    BottomLeft,
    BottomCenter,
    TopRight,
    BottomRight,
    MidLeft,
    MidRight,
    TopCenter,
    BottomFarLeft,
    BottomFarRight,
}

const SLOT_ORDER: &[MapSlot] = &[
    MapSlot::MidRight,
    MapSlot::BottomFarLeft,
    MapSlot::BottomFarRight,
    MapSlot::TopCenter,
    MapSlot::MidLeft,
    MapSlot::BottomLeft,
    MapSlot::TopLeft,
    MapSlot::TopRight,
    MapSlot::BottomCenter,
    MapSlot::BottomRight,
];

fn preferred_slot(label: &str) -> Option<MapSlot> {
    let l = label.to_lowercase();
    if l.contains("type") {
        Some(MapSlot::TopLeft)
    } else if l.contains("function") {
        Some(MapSlot::TopRight)
    } else if l.contains("local") || l.contains("state") || l.contains("variable") {
        Some(MapSlot::BottomCenter)
    } else if l.contains("context")
        || l.contains("workspace")
        || l.contains("global")
        || l.contains("roblox")
    {
        Some(MapSlot::BottomRight)
    } else if l.contains("require") || l.contains("module") {
        Some(MapSlot::MidLeft)
    } else if l.contains("event") {
        Some(MapSlot::BottomLeft)
    } else {
        None
    }
}

fn map_card_width(label: &str) -> f32 {
    map_node_width(MapNodeKind::Section, label)
}

/// Picks the central hub node: the File node, else the first structural root.
pub fn map_hub_id(map: &MapGraph) -> Option<NodeId> {
    if map.nodes.is_empty() {
        return None;
    }
    if let Some(node) = map.nodes.iter().find(|n| n.kind == MapNodeKind::File) {
        return Some(node.id);
    }
    let mut has_parent = HashSet::new();
    for edge in &map.edges {
        if edge.kind == MapEdgeKind::Contains {
            has_parent.insert(edge.to);
        }
    }
    map.nodes
        .iter()
        .find(|n| !has_parent.contains(&n.id))
        .or_else(|| map.nodes.first())
        .map(|n| n.id)
}

fn collect_descendants(
    id: NodeId,
    children: &HashMap<NodeId, Vec<NodeId>>,
    visited: &mut HashSet<NodeId>,
    out: &mut Vec<NodeId>,
) {
    let mut queue = VecDeque::new();
    queue.push_back(id);
    while let Some(cur) = queue.pop_front() {
        if let Some(kids) = children.get(&cur) {
            for &kid in kids {
                if visited.insert(kid) {
                    out.push(kid);
                    queue.push_back(kid);
                }
            }
        }
    }
}

fn assign_slots(map: &MapGraph, branches: &[NodeId]) -> Vec<MapSlot> {
    let mut used_slots: HashSet<MapSlot> = HashSet::new();
    let mut assignments: Vec<Option<MapSlot>> = vec![None; branches.len()];
    for (i, &branch) in branches.iter().enumerate() {
        let label = &map.nodes[branch].label;
        if let Some(slot) = preferred_slot(label) {
            if used_slots.insert(slot) {
                assignments[i] = Some(slot);
            }
        }
    }
    for slot in assignments.iter_mut() {
        if slot.is_none() {
            if let Some(free) = SLOT_ORDER.iter().copied().find(|s| !used_slots.contains(s)) {
                used_slots.insert(free);
                *slot = Some(free);
            } else if let Some(free) = SLOT_ORDER.iter().copied().find(|s| used_slots.insert(*s)) {
                *slot = Some(free);
            } else {
                *slot = Some(MapSlot::BottomCenter);
            }
        }
    }
    assignments
        .into_iter()
        .map(|s| s.unwrap_or(MapSlot::BottomCenter))
        .collect()
}

fn slot_display_rank(slot: MapSlot) -> u8 {
    match slot {
        MapSlot::TopLeft => 0,
        MapSlot::TopRight => 1,
        MapSlot::MidLeft => 2,
        MapSlot::BottomCenter => 3,
        MapSlot::BottomRight => 4,
        MapSlot::BottomLeft => 5,
        MapSlot::MidRight => 6,
        MapSlot::TopCenter => 7,
        MapSlot::BottomFarLeft => 8,
        MapSlot::BottomFarRight => 9,
    }
}

/// Returns the hub's structural section nodes ordered by their radial display slot,
/// so headers can be numbered consistently ("1. TYPES", "2. FUNCTIONS", ...).
pub fn map_section_order(map: &MapGraph) -> Vec<NodeId> {
    let Some(hub_id) = map_hub_id(map) else {
        return Vec::new();
    };
    let mut seen: HashSet<NodeId> = HashSet::new();
    seen.insert(hub_id);
    let mut branches: Vec<NodeId> = Vec::new();
    for edge in &map.edges {
        if edge.kind == MapEdgeKind::Contains && edge.from == hub_id && seen.insert(edge.to) {
            branches.push(edge.to);
        }
    }
    let slots = assign_slots(map, &branches);
    let mut paired: Vec<(u8, usize, NodeId)> = branches
        .iter()
        .zip(slots.iter())
        .enumerate()
        .map(|(i, (&id, &slot))| (slot_display_rank(slot), i, id))
        .collect();
    paired.sort_by_key(|(rank, order, _)| (*rank, *order));
    paired.into_iter().map(|(_, _, id)| id).collect()
}

/// Finds the point on a node's border along the ray from its center toward another point.
pub fn rect_edge_point(rect: Rect, toward: Pos2) -> Pos2 {
    let center = rect.center();
    let d = toward - center;
    if d.length_sq() < 1e-6 {
        return center;
    }
    let half_w = rect.width() * 0.5;
    let half_h = rect.height() * 0.5;
    let tx = if d.x.abs() > 1e-6 {
        half_w / d.x.abs()
    } else {
        f32::INFINITY
    };
    let ty = if d.y.abs() > 1e-6 {
        half_h / d.y.abs()
    } else {
        f32::INFINITY
    };
    let t = tx.min(ty).min(1.0);
    center + d * t
}

/// Mind-map layout: the root File node sits at the centre and every top-level
/// section branches out radially (top-left, left, bottom, right, bottom-right).
pub fn layout_map(map: &MapGraph) -> GraphLayout {
    let Some(hub_id) = map_hub_id(map) else {
        return GraphLayout::empty();
    };

    // Structural children map.
    let mut children: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    for edge in &map.edges {
        if edge.kind == MapEdgeKind::Contains {
            children.entry(edge.from).or_default().push(edge.to);
        }
    }

    let hub_size = Vec2::new(
        map_node_width(MapNodeKind::File, &map.nodes[hub_id].label),
        NODE_H,
    );
    let hub_rect = Rect::from_center_size(Pos2::ZERO, hub_size);
    let mut nodes: HashMap<NodeId, NodeLayout> = HashMap::new();
    nodes.insert(hub_id, NodeLayout { rect: hub_rect });

    let mut visited: HashSet<NodeId> = HashSet::new();
    visited.insert(hub_id);
    let mut branches: Vec<NodeId> = children.get(&hub_id).cloned().unwrap_or_default();
    branches.retain(|b| visited.insert(*b));

    // Assign a radial slot to each branch.
    let assignments = assign_slots(map, &branches);

    // Ordered occupied regions for collision avoidance (hub first).
    let mut placed_regions: Vec<Rect> = vec![hub_rect.expand(24.0)];
    let mut all_rects: Vec<Rect> = vec![hub_rect];
    let header_h = NODE_H;
    let child_h = NODE_H;
    let header_gap = 16.0_f32;
    let child_gap = 8.0_f32;

    for (i, &branch) in branches.iter().enumerate() {
        let slot = assignments[i];
        let mut child_ids = Vec::new();
        collect_descendants(branch, &children, &mut visited, &mut child_ids);

        let raw_header_w = map_card_width(&format!("1. {}", map.nodes[branch].label));
        let max_child_w = child_ids
            .iter()
            .map(|&id| map_node_width(map.nodes[id].kind, &map.nodes[id].label))
            .fold(0.0_f32, f32::max);
        let header_w = raw_header_w.max(max_child_w + 24.0);
        let header_rect_local = Rect::from_min_size(Pos2::ZERO, Vec2::new(header_w, header_h));

        let centered_children = matches!(slot, MapSlot::BottomCenter | MapSlot::TopCenter);
        let mut child_rects: Vec<(NodeId, Rect)> = Vec::new();
        let mut y = header_h + header_gap;
        for &child_id in &child_ids {
            let cw = map_node_width(map.nodes[child_id].kind, &map.nodes[child_id].label);
            let x = if centered_children {
                (header_w - cw) * 0.5
            } else {
                24.0
            };
            let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cw, child_h));
            child_rects.push((child_id, rect));
            y += child_h + child_gap;
        }
        let group_w = header_w;
        let group_h = if child_rects.is_empty() {
            header_h
        } else {
            y - child_gap
        };

        // Anchor the group around the hub according to its slot.
        let origin = match slot {
            MapSlot::TopLeft => Pos2::new(
                hub_rect.left() - 64.0 - group_w,
                hub_rect.top() - 32.0 - header_h,
            ),
            MapSlot::TopRight => {
                Pos2::new(hub_rect.right() + 64.0, hub_rect.top() - 32.0 - header_h)
            }
            MapSlot::MidLeft => Pos2::new(
                hub_rect.left() - 72.0 - group_w,
                hub_rect.center().y - header_h * 0.5 - 8.0,
            ),
            MapSlot::MidRight => Pos2::new(
                hub_rect.right() + 72.0,
                hub_rect.center().y - header_h * 0.5 - 8.0,
            ),
            MapSlot::BottomCenter => Pos2::new(-group_w * 0.5, hub_rect.bottom() + 56.0),
            MapSlot::BottomLeft => Pos2::new(
                hub_rect.center().x - 120.0 - group_w,
                hub_rect.bottom() + 56.0,
            ),
            MapSlot::BottomRight => {
                Pos2::new(hub_rect.center().x + 120.0, hub_rect.bottom() + 56.0)
            }
            MapSlot::TopCenter => Pos2::new(-group_w * 0.5, hub_rect.top() - 48.0 - group_h),
            MapSlot::BottomFarLeft => Pos2::new(
                hub_rect.center().x - 296.0 - group_w,
                hub_rect.bottom() + 56.0,
            ),
            MapSlot::BottomFarRight => {
                Pos2::new(hub_rect.center().x + 296.0, hub_rect.bottom() + 56.0)
            }
        };

        let shift = match slot {
            MapSlot::TopLeft | MapSlot::MidLeft | MapSlot::BottomLeft => Vec2::new(-56.0, 0.0),
            MapSlot::TopRight | MapSlot::MidRight | MapSlot::BottomRight => Vec2::new(56.0, 0.0),
            MapSlot::BottomFarLeft => Vec2::new(-72.0, 0.0),
            MapSlot::BottomFarRight => Vec2::new(72.0, 0.0),
            MapSlot::TopCenter => Vec2::new(0.0, -56.0),
            MapSlot::BottomCenter => Vec2::new(0.0, 56.0),
        };

        let mut pos = origin;
        for _ in 0..80 {
            let group_rect = Rect::from_min_size(pos, Vec2::new(group_w, group_h));
            let probe = group_rect.expand(16.0);
            if !placed_regions.iter().any(|r| r.intersects(probe)) {
                break;
            }
            pos += if shift == Vec2::ZERO {
                Vec2::new(0.0, 56.0)
            } else {
                shift
            };
        }

        placed_regions.push(Rect::from_min_size(pos, Vec2::new(group_w, group_h)).expand(16.0));
        let header_rect = header_rect_local.translate(pos.to_vec2());
        nodes.insert(branch, NodeLayout { rect: header_rect });
        all_rects.push(header_rect);
        for (child_id, rect) in child_rects {
            let placed = rect.translate(pos.to_vec2());
            nodes.insert(child_id, NodeLayout { rect: placed });
            all_rects.push(placed);
        }
    }

    // Place any remaining orphan nodes in a trailing column so nothing disappears.
    let mut max_right = all_rects
        .iter()
        .map(|r| r.max.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let mut orphan_y = all_rects
        .iter()
        .map(|r| r.min.y)
        .fold(f32::INFINITY, f32::min);
    for node in &map.nodes {
        if nodes.contains_key(&node.id) {
            continue;
        }
        let w = map_node_width(node.kind, &node.label);
        let rect =
            Rect::from_min_size(Pos2::new(max_right + 48.0, orphan_y), Vec2::new(w, child_h));
        nodes.insert(node.id, NodeLayout { rect });
        all_rects.push(rect);
        orphan_y += child_h + child_gap;
        max_right = max_right.max(rect.max.x);
    }

    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for layout in nodes.values() {
        min_x = min_x.min(layout.rect.min.x);
        max_x = max_x.max(layout.rect.max.x);
        min_y = min_y.min(layout.rect.min.y);
        max_y = max_y.max(layout.rect.max.y);
    }
    let pad = 48.0;
    let bounds = if min_x.is_finite() {
        Rect::from_min_max(
            Pos2::new(min_x - pad, min_y - pad),
            Pos2::new(max_x + pad, max_y + pad),
        )
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 200.0))
    };
    GraphLayout { nodes, bounds }
}

pub fn find_cfg_node_at_byte(cfg: &CfgGraph, byte_offset: usize) -> Option<NodeId> {
    let mut best: Option<(NodeId, usize)> = None;
    for node in &cfg.nodes {
        if matches!(node.kind, CfgNodeKind::Start | CfgNodeKind::Exit) {
            continue;
        }
        if node.span.contains(byte_offset) {
            let size = node.span.len().max(1);
            if best.map(|(_, s)| size < s).unwrap_or(true) {
                best = Some((node.id, size));
            }
        }
    }
    best.map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::{find_cfg_node_at_byte, layout_cfg, layout_map};
    use crate::analysis::analyze;
    use eframe::egui;

    #[test]
    fn cfg_layout_positions_every_node_without_nan() {
        let source = r#"
local function check(x: number)
    if x > 0 then
        return x
    else
        return -x
    end
end
"#;
        let result = analyze(source);
        let cfg = result.functions.iter().find(|f| f.name == "check").unwrap();
        let layout = layout_cfg(cfg);
        assert_eq!(layout.nodes.len(), cfg.nodes.len());
        for node in layout.nodes.values() {
            assert!(node.rect.is_finite());
        }
        let target = source.find("return x").unwrap() + 1;
        assert!(find_cfg_node_at_byte(cfg, target).is_some());
    }

    #[test]
    fn collapsible_regions_hide_loop_interior() {
        use super::{collapsible_regions, layout_cfg_with_collapsed};
        use std::collections::HashSet;
        let source = r#"
local function run(n: number)
    while n > 0 do
        print(n)
        n = n - 1
    end
    return n
end
"#;
        let result = analyze(source);
        let cfg = result.functions.iter().find(|f| f.name == "run").unwrap();
        let regions = collapsible_regions(cfg);
        assert!(!regions.is_empty(), "expected collapsible loop region");
        let header = *regions.keys().next().unwrap();
        let mut collapsed = HashSet::new();
        collapsed.insert(header);
        let (layout, hidden) = layout_cfg_with_collapsed(cfg, &collapsed);
        assert!(!hidden.is_empty());
        assert!(layout.nodes.len() < cfg.nodes.len());
    }

    #[test]
    fn map_layout_positions_all_map_nodes() {
        let source = "local x = 1\nlocal function f() return x end\n";
        let result = analyze(source);
        let layout = layout_map(&result.map);
        assert_eq!(layout.nodes.len(), result.map.nodes.len());
        assert!(layout.bounds.is_finite());
        let hub_id = super::map_hub_id(&result.map).unwrap();
        let hub = layout.nodes[&hub_id].rect;
        assert!((hub.center().x).abs() < 0.01 && (hub.center().y).abs() < 0.01);
        for rect in layout.nodes.values().map(|n| n.rect) {
            assert!(rect.is_finite());
        }
    }

    #[test]
    fn map_layout_is_radial_mind_map() {
        let source = r#"
type Point = { x: number, y: number }
local SPEED = 10
local function helper(n: number): number
    return n * SPEED
end
local origin = helper(2)
local module = require(script.Parent.Module)
local part = workspace:FindFirstChild("Part")
part.Touched:Connect(function()
    print(origin)
end)
"#;
        let result = analyze(source);
        let map = &result.map;
        let layout = layout_map(map);
        assert_eq!(layout.nodes.len(), map.nodes.len());
        let hub_id = super::map_hub_id(map).unwrap();
        let hub = layout.nodes[&hub_id].rect;

        let order = super::map_section_order(map);
        let labels: Vec<&str> = order
            .iter()
            .map(|id| map.nodes[*id].label.as_str())
            .collect();
        let pos = |label: &str| {
            let id = order
                .iter()
                .copied()
                .find(|id| map.nodes[*id].label == label)
                .unwrap_or_else(|| panic!("missing section {label} in {labels:?}"));
            layout.nodes[&id].rect
        };
        assert_eq!(labels[0], "Types");
        assert_eq!(labels[1], "Functions");

        // Top-left: Types; Top-right: Functions.
        let types = pos("Types");
        assert!(types.right() < hub.left(), "Types should sit left of hub");
        assert!(types.top() < hub.top(), "Types should sit above hub");
        let functions = pos("Functions");
        assert!(
            functions.left() > hub.right(),
            "Functions should sit right of hub"
        );
        assert!(
            functions.top() < hub.top(),
            "Functions should sit above hub"
        );

        // Bottom-centre: Locals; bottom-right: Roblox Context; bottom-left: Events; mid-left: Requires.
        let locals = pos("Locals");
        assert!(locals.top() > hub.bottom(), "Locals should sit below hub");
        assert!(
            locals.center().x.abs() < 140.0,
            "Locals should be bottom-centre"
        );
        let context = pos("Roblox Context");
        assert!(context.left() > hub.right() && context.bottom() > hub.bottom());
        let events = pos("Events");
        assert!(events.center().x < locals.center().x && events.top() > hub.bottom());
        let requires = pos("Requires");
        assert!(requires.right() < hub.left());
        assert!((requires.center().y - hub.center().y).abs() < 220.0);

        // Children stack below their section header and nothing overlaps.
        for &section in &order {
            let header = layout.nodes[&section].rect;
            for edge in &map.edges {
                if edge.kind == crate::model::MapEdgeKind::Contains && edge.from == section {
                    let child = layout.nodes[&edge.to].rect;
                    assert!(
                        child.top() >= header.bottom() - 0.01,
                        "child should sit below its section header"
                    );
                    assert!(child.left() >= header.left() - 0.01);
                }
            }
        }
        let rects: Vec<(crate::model::NodeId, egui::Rect)> = map
            .nodes
            .iter()
            .map(|n| (n.id, layout.nodes[&n.id].rect.shrink(1.0)))
            .collect();
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !rects[i].1.intersects(rects[j].1),
                    "map nodes overlap: {:?} vs {:?}",
                    rects[i],
                    rects[j]
                );
            }
        }
        assert!(layout.bounds.is_finite());
        for rect in layout.nodes.values().map(|n| n.rect) {
            assert!(layout.bounds.contains_rect(rect));
        }
    }

    #[test]
    fn map_edge_point_lands_on_border() {
        let rect =
            egui::Rect::from_min_size(egui::Pos2::new(-50.0, -25.0), egui::Vec2::new(100.0, 50.0));
        let right = super::rect_edge_point(rect, egui::Pos2::new(300.0, 0.0));
        assert!((right.x - 50.0).abs() < 0.01 && right.y.abs() < 0.01);
        let top = super::rect_edge_point(rect, egui::Pos2::new(0.0, -300.0));
        assert!(top.x.abs() < 0.01 && (top.y + 25.0).abs() < 0.01);
        assert_eq!(super::rect_edge_point(rect, rect.center()), rect.center());
    }
}
