use std::collections::{HashMap, HashSet, VecDeque};

use eframe::egui::{Pos2, Rect, Vec2};

use crate::model::{CfgEdgeKind, CfgGraph, CfgNodeKind, MapEdgeKind, MapGraph, NodeId};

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

    let h_gap = 40.0_f32;
    let v_gap = 40.0_f32;
    let mut nodes = HashMap::new();
    let mut y = 24.0_f32;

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
        let row_height: f32 = sizes.iter().map(|s| s.y).fold(36.0_f32, f32::max);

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

    let padding = 44.0;
    let bounds = if min_x.is_finite() {
        Rect::from_min_max(
            Pos2::new(min_x - padding, min_y - padding),
            Pos2::new(max_x + padding + 36.0, max_y + padding),
        )
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(300.0, 200.0))
    };

    (GraphLayout { nodes, bounds }, hidden)
}

fn cfg_node_size(kind: &CfgNodeKind, label: &str) -> Vec2 {
    // Keep in sync with the card renderer in main.rs (Cascadia Mono ~0.6em advance).
    let char_w = 7.15_f32;
    let text_w = (label.chars().count() as f32) * char_w;
    match kind {
        CfgNodeKind::Start | CfgNodeKind::Exit => {
            Vec2::new((text_w + 62.0).clamp(132.0, 260.0), 36.0)
        }
        CfgNodeKind::Condition | CfgNodeKind::LoopHeader => {
            Vec2::new((text_w + 54.0).clamp(188.0, 336.0), 52.0)
        }
        _ => Vec2::new((text_w + 54.0).clamp(164.0, 336.0), 48.0),
    }
}

pub fn layout_map(map: &MapGraph) -> GraphLayout {
    if map.nodes.is_empty() {
        return GraphLayout::empty();
    }

    // Build structural children map
    let mut children: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    let mut has_parent: HashMap<NodeId, bool> = HashMap::new();
    for edge in &map.edges {
        if edge.kind == MapEdgeKind::Contains {
            children.entry(edge.from).or_default().push(edge.to);
            has_parent.insert(edge.to, true);
        }
    }

    let roots: Vec<NodeId> = map
        .nodes
        .iter()
        .filter(|n| !has_parent.get(&n.id).copied().unwrap_or(false))
        .map(|n| n.id)
        .collect();

    let mut nodes = HashMap::new();
    let mut next_y = 20.0_f32;
    let col_step = 244.0_f32;
    let row_step = 62.0_f32;

    fn place(
        id: NodeId,
        depth: usize,
        map: &MapGraph,
        children: &HashMap<NodeId, Vec<NodeId>>,
        nodes: &mut HashMap<NodeId, NodeLayout>,
        next_y: &mut f32,
        col_step: f32,
        row_step: f32,
    ) -> f32 {
        let label = &map.nodes[id].label;
        let width = ((label.chars().count() as f32) * 7.15 + 56.0).clamp(156.0, 300.0);
        let height = 48.0_f32;
        let x = depth as f32 * col_step;

        let cy = if let Some(kids) = children.get(&id) {
            if kids.is_empty() {
                let y = *next_y;
                *next_y += row_step;
                y
            } else {
                let mut first = f32::INFINITY;
                let mut last = f32::NEG_INFINITY;
                for &kid in kids {
                    let ky = place(
                        kid,
                        depth + 1,
                        map,
                        children,
                        nodes,
                        next_y,
                        col_step,
                        row_step,
                    );
                    first = first.min(ky);
                    last = last.max(ky);
                }
                (first + last) * 0.5
            }
        } else {
            let y = *next_y;
            *next_y += row_step;
            y
        };

        let rect = Rect::from_center_size(Pos2::new(x + width * 0.5, cy), Vec2::new(width, height));
        nodes.insert(id, NodeLayout { rect });
        cy
    }

    for root in roots {
        place(
            root,
            0,
            map,
            &children,
            &mut nodes,
            &mut next_y,
            col_step,
            row_step,
        );
        next_y += 24.0;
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

    let pad = 40.0;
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
    }
}
