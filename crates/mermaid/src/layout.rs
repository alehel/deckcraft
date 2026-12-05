//! Layered flowchart layout (after Sugiyama, Tagawa and Toda, 1981).
//!
//! 1. Break cycles by reversing edges a depth-first search finds going back.
//! 2. Rank nodes by longest path, then pull sources down next to what they feed.
//! 3. Split edges spanning several ranks with dummy vertices (an edge's label is one of them).
//! 4. Order each rank by barycentre sweeps, keeping the order with the fewest crossings. Members
//!    of a subgraph stay together, and sibling subgraphs keep one order across all ranks.
//! 5. Place vertices across the flow by repeated weighted-median passes, each solved exactly
//!    under the minimum separations by isotonic regression (pool adjacent violators).
//! 6. Route each edge through its dummies, clipped to the outlines of the nodes it joins.
//!
//! Everything is computed in "flow space" (cross, main), with main running along the ranks,
//! and turned into page space for the direction at the end.

use std::fmt;

use crate::parse::{Direction, Flowchart, NodeShape};

/// Most vertices (nodes plus edge bends) a layout handles.
const MAX_VERTICES: usize = 20_000;
/// Ordering sweeps.
const SWEEPS: usize = 24;
/// Placement rounds.
const ROUNDS: usize = 8;
/// Room a self-loop takes beside its node.
const LOOP_W: f64 = 24.0;
/// Space around an edge label, so the line stops short of the text.
const LABEL_PAD: f64 = 4.0;
/// Passes pushing other vertices out of subgraph boxes.
const CLEAR_PASSES: usize = 4;

/// Spacing, in points.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutOptions {
    /// Between neighbouring nodes in a rank.
    pub node_gap: f64,
    /// Between ranks.
    pub rank_gap: f64,
    /// Inside a subgraph's box, around its contents.
    pub cluster_pad: f64,
    /// A subgraph title's height.
    pub title_h: f64,
    /// Around a node's label inside its outline.
    pub pad_x: f64,
    pub pad_y: f64,
    /// Smallest node width.
    pub min_w: f64,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions { node_gap: 36.0, rank_gap: 44.0, cluster_pad: 14.0, title_h: 20.0, pad_x: 14.0, pad_y: 9.0, min_w: 48.0 }
    }
}

impl LayoutOptions {
    /// Every length times `s`.
    pub fn scaled(&self, s: f64) -> Self {
        LayoutOptions {
            node_gap: self.node_gap * s,
            rank_gap: self.rank_gap * s,
            cluster_pad: self.cluster_pad * s,
            title_h: self.title_h * s,
            pad_x: self.pad_x * s,
            pad_y: self.pad_y * s,
            min_w: self.min_w * s,
        }
    }
}

/// A box in page space (y down), from its top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl NodeBox {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    fn union(self, o: NodeBox) -> NodeBox {
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = ((self.x + self.w).max(o.x + o.w), (self.y + self.h).max(o.y + o.h));
        NodeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }
}

/// An edge's path: points from its `from` node's outline to its `to` node's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EdgeRoute {
    pub points: Vec<(f64, f64)>,
    /// Where its label goes.
    pub label: Option<NodeBox>,
    pub self_loop: bool,
}

/// A subgraph's box; its title sits in the top `title_h`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClusterBox {
    pub rect: NodeBox,
    pub title_h: f64,
}

/// A laid-out flowchart, in points, with its top-left at (0, 0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    /// One per node, in the flowchart's order.
    pub nodes: Vec<NodeBox>,
    /// One per edge, in the flowchart's order.
    pub edges: Vec<EdgeRoute>,
    /// One per subgraph; `None` for an empty one.
    pub clusters: Vec<Option<ClusterBox>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    TooLarge,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutError::TooLarge => write!(f, "the diagram is too large to lay out: use fewer or shorter edges"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// A rough size for `text` at `size` pt in a sans face: (width, height).
pub fn approx_text_size(text: &str, size: f64) -> (f64, f64) {
    let lines: Vec<&str> = text.split('\n').collect();
    let widest = lines.iter().map(|l| l.chars().map(char_w).sum::<f64>()).fold(0.0, f64::max);
    (widest * size, lines.len().max(1) as f64 * size * 1.2)
}

/// A character's advance as a fraction of the font size.
fn char_w(c: char) -> f64 {
    match c {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.28,
        'f' | 't' | 'r' | ' ' | '(' | ')' | '[' | ']' | '-' => 0.36,
        'm' | 'w' | 'M' | 'W' | '@' => 0.85,
        c if c.is_ascii_uppercase() || c.is_ascii_digit() => 0.64,
        c if c.is_ascii() => 0.54,
        // CJK and other wide scripts.
        c if (c as u32) >= 0x1100 => 1.0,
        _ => 0.6,
    }
}

/// Which side of a cluster carries its title, in flow space.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TitleSide {
    MainMin,
    MainMax,
    CrossMin,
}

/// A vertex: a node, a bend of a long edge, or an edge's label.
#[derive(Clone, Debug, Default)]
struct V {
    /// Size across the flow and along it.
    cross: f64,
    main: f64,
    rank: usize,
    /// Subgraphs, outermost first.
    chain: Vec<usize>,
    dummy: bool,
    /// Extra room on its cross-max side (a self-loop).
    extra: f64,
}

/// One edge as routed through vertices.
struct Path {
    verts: Vec<usize>,
    reversed: bool,
    label: Option<usize>,
}

struct Graph {
    v: Vec<V>,
    /// Segments between adjacent ranks: preds / succs as (vertex, weight).
    preds: Vec<Vec<(usize, f64)>>,
    succs: Vec<Vec<(usize, f64)>>,
    layers: Vec<Vec<usize>>,
    pos: Vec<usize>,
    x: Vec<f64>,
    subgraphs: usize,
}

/// Lay out `fc`. `measure` gives a label's (width, height) in points.
pub fn layout(fc: &Flowchart, measure: &dyn Fn(&str) -> (f64, f64), opt: &LayoutOptions) -> Result<Layout, LayoutError> {
    let n = fc.nodes.len();
    let horizontal = fc.direction.horizontal();
    let has_labels = fc.edges.iter().any(|e| !e.label.is_empty() && e.from != e.to);
    let mut v: Vec<V> = (0..n)
        .map(|k| {
            let node = fc.nodes.get(k);
            let (tw, th) = node.map_or((0.0, 0.0), |nd| measure(&nd.label));
            let (w, h) = node_size(node.map(|nd| nd.shape).unwrap_or_default(), tw, th, opt);
            let (cross, main) = if horizontal { (h, w) } else { (w, h) };
            V { cross, main, chain: fc.chain(k), ..Default::default() }
        })
        .collect();
    // Self-loops take room beside their node; other edges are ranked.
    let mut ranked = vec![];
    for (k, e) in fc.edges.iter().enumerate() {
        if e.from == e.to {
            let lw = if e.label.is_empty() { 0.0 } else { measure(&e.label).0 + 6.0 };
            if let Some(x) = v.get_mut(e.from) {
                x.extra = x.extra.max(LOOP_W + lw);
            }
        } else if e.from < n && e.to < n {
            let len = e.length.max(1) as usize * if has_labels { 2 } else { 1 };
            ranked.push((k, e.from, e.to, len));
        }
    }
    let reversed = break_cycles(n, &ranked);
    let dag: Vec<(usize, usize, usize, usize)> =
        ranked.iter().zip(&reversed).map(|(&(k, a, b, len), &r)| if r { (k, b, a, len) } else { (k, a, b, len) }).collect();
    let ranks = rank(n, &dag);
    for (x, r) in v.iter_mut().zip(&ranks) {
        x.rank = *r;
    }
    let mut g = Graph { v, preds: vec![], succs: vec![], layers: vec![], pos: vec![], x: vec![], subgraphs: fc.subgraphs.len() };
    // Rank span of each subgraph over its nodes: an edge's bends stay inside its ends' subgraphs
    // while they span the bend's rank.
    let mut spans = vec![(usize::MAX, 0usize); fc.subgraphs.len()];
    for x in &g.v {
        for &s in &x.chain {
            if let Some(e) = spans.get_mut(s) {
                *e = (e.0.min(x.rank), e.1.max(x.rank));
            }
        }
    }
    let mut paths: Vec<Option<Path>> = (0..fc.edges.len()).map(|_| None).collect();
    for (&(k, a, b, _), &rev) in dag.iter().zip(&reversed) {
        let label = fc.edges.get(k).map(|e| e.label.as_str()).filter(|l| !l.is_empty()).map(|l| {
            let (w, h) = measure(l);
            (w + 2.0 * LABEL_PAD, h + LABEL_PAD)
        });
        let p = g.split(a, b, rev, label, horizontal, &spans)?;
        if let Some(slot) = paths.get_mut(k) {
            *slot = Some(p);
        }
    }
    g.build_layers();
    g.order();
    let side = match fc.direction {
        Direction::TopDown => TitleSide::MainMin,
        Direction::BottomUp => TitleSide::MainMax,
        Direction::LeftRight | Direction::RightLeft => TitleSide::CrossMin,
    };
    g.place(opt, side);
    g.clear_clusters(opt, side);
    let mains = g.mains(fc, opt, side, has_labels);
    Ok(g.finish(fc, &paths, &mains, measure, opt))
}

/// A node's outline size around a label of `tw` × `th`.
fn node_size(shape: NodeShape, tw: f64, th: f64, o: &LayoutOptions) -> (f64, f64) {
    let (mut w, mut h) = (tw + 2.0 * o.pad_x, th + 2.0 * o.pad_y);
    match shape {
        NodeShape::Rect | NodeShape::Round => {}
        NodeShape::Stadium => w += h * 0.5,
        NodeShape::Subroutine => w += 2.0 * o.pad_x,
        NodeShape::Cylinder => h += 2.0 * o.pad_y,
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let d = tw.hypot(th) + 2.0 * o.pad_y + if shape == NodeShape::DoubleCircle { o.pad_y } else { 0.0 };
            (w, h) = (d, d);
        }
        NodeShape::Diamond => {
            // The label's box fits inside: tw/W + th/H ≤ 1.
            w = tw * 1.6 + 2.0 * o.pad_x;
            h = th * 2.6 + o.pad_y;
        }
        NodeShape::Hexagon => w += h * 0.6,
        NodeShape::Parallelogram | NodeShape::ParallelogramAlt | NodeShape::Trapezoid | NodeShape::TrapezoidAlt => w += h * 0.8,
        NodeShape::Asymmetric => w += h * 0.4,
    }
    let min_w = if matches!(shape, NodeShape::Circle | NodeShape::DoubleCircle) { h } else { o.min_w };
    (w.max(min_w), h)
}

/// Which edges a depth-first search finds going back to a vertex still on its path.
fn break_cycles(n: usize, edges: &[(usize, usize, usize, usize)]) -> Vec<bool> {
    let mut out: Vec<Vec<(usize, usize)>> = vec![vec![]; n];
    for (i, &(_, a, b, _)) in edges.iter().enumerate() {
        if let Some(o) = out.get_mut(a) {
            o.push((b, i));
        }
    }
    let mut state = vec![0u8; n];
    let mut rev = vec![false; edges.len()];
    for root in 0..n {
        if state.get(root) != Some(&0) {
            continue;
        }
        let mut stack = vec![(root, 0usize)];
        if let Some(s) = state.get_mut(root) {
            *s = 1;
        }
        while let Some(&mut (u, ref mut next)) = stack.last_mut() {
            let Some(&(w, ei)) = out.get(u).and_then(|o| o.get(*next)) else {
                if let Some(s) = state.get_mut(u) {
                    *s = 2;
                }
                stack.pop();
                continue;
            };
            *next += 1;
            match state.get(w) {
                Some(0) => {
                    if let Some(s) = state.get_mut(w) {
                        *s = 1;
                    }
                    stack.push((w, 0));
                }
                Some(1) => {
                    if let Some(r) = rev.get_mut(ei) {
                        *r = true;
                    }
                }
                _ => {}
            }
        }
    }
    rev
}

/// Longest-path ranks, then sources pulled down to just above what they feed.
fn rank(n: usize, dag: &[(usize, usize, usize, usize)]) -> Vec<usize> {
    let mut indeg = vec![0usize; n];
    let mut out: Vec<Vec<(usize, usize)>> = vec![vec![]; n];
    let mut has_in = vec![false; n];
    for &(_, a, b, len) in dag {
        if let (Some(o), Some(d)) = (out.get_mut(a), indeg.get_mut(b)) {
            o.push((b, len));
            *d += 1;
        }
        if let Some(h) = has_in.get_mut(b) {
            *h = true;
        }
    }
    let mut topo: Vec<usize> = (0..n).filter(|&k| indeg.get(k) == Some(&0)).collect();
    let mut head = 0;
    let mut r = vec![0usize; n];
    while let Some(&u) = topo.get(head) {
        head += 1;
        let ru = r.get(u).copied().unwrap_or(0);
        for &(w, len) in out.get(u).map(Vec::as_slice).unwrap_or_default() {
            if let Some(rw) = r.get_mut(w) {
                *rw = (*rw).max(ru + len);
            }
            if let Some(d) = indeg.get_mut(w) {
                *d = d.saturating_sub(1);
                if *d == 0 {
                    topo.push(w);
                }
            }
        }
    }
    for &u in topo.iter().rev() {
        if has_in.get(u) == Some(&true) {
            continue;
        }
        let below = out.get(u).and_then(|o| o.iter().map(|&(w, len)| r.get(w).copied().unwrap_or(0).saturating_sub(len)).min());
        if let (Some(b), Some(ru)) = (below, r.get_mut(u)) {
            *ru = (*ru).max(b);
        }
    }
    r
}

fn common_prefix(a: &[usize], b: &[usize]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn weight(a: &V, b: &V) -> f64 {
    match (a.dummy, b.dummy) {
        (true, true) => 8.0,
        (false, false) => 1.0,
        _ => 2.0,
    }
}

impl Graph {
    fn vert(&self, k: usize) -> Option<&V> {
        self.v.get(k)
    }
    fn rank_of(&self, k: usize) -> usize {
        self.vert(k).map_or(0, |x| x.rank)
    }

    /// The vertices of edge a → b (ranked a above b), adding bends and its label.
    fn split(
        &mut self,
        a: usize,
        b: usize,
        reversed: bool,
        label: Option<(f64, f64)>,
        horizontal: bool,
        spans: &[(usize, usize)],
    ) -> Result<Path, LayoutError> {
        let (ra, rb) = (self.rank_of(a), self.rank_of(b));
        let (ca, cb) = (self.vert(a).map(|x| x.chain.clone()).unwrap_or_default(), self.vert(b).map(|x| x.chain.clone()).unwrap_or_default());
        // At rank r, the bend is in the subgraphs of either end that span r.
        let chain_at = |r: usize| -> Vec<usize> {
            let within = |c: &[usize]| c.iter().copied().take_while(|&s| spans.get(s).is_some_and(|e| e.0 <= r && r <= e.1)).collect::<Vec<_>>();
            let (x, y) = (within(&ca), within(&cb));
            if x.len() >= y.len() { x } else { y }
        };
        let mut verts = vec![a];
        let mut label_v = None;
        let mid = ra + rb.saturating_sub(ra) / 2;
        for r in ra + 1..rb {
            if self.v.len() >= MAX_VERTICES {
                return Err(LayoutError::TooLarge);
            }
            let mut d = V { rank: r, chain: chain_at(r), dummy: true, ..Default::default() };
            if let Some((lw, lh)) = label.filter(|_| r == mid && label_v.is_none()) {
                (d.cross, d.main) = if horizontal { (lh, lw) } else { (lw, lh) };
                label_v = Some(self.v.len());
            }
            verts.push(self.v.len());
            self.v.push(d);
        }
        verts.push(b);
        self.link(&verts);
        Ok(Path { verts, reversed, label: label_v })
    }

    fn link(&mut self, verts: &[usize]) {
        let n = self.v.len();
        self.preds.resize(n, vec![]);
        self.succs.resize(n, vec![]);
        for w in verts.windows(2) {
            let [a, b] = [w.first().copied().unwrap_or(0), w.get(1).copied().unwrap_or(0)];
            let wt = match (self.vert(a), self.vert(b)) {
                (Some(x), Some(y)) => weight(x, y),
                _ => 1.0,
            };
            if let Some(s) = self.succs.get_mut(a) {
                s.push((b, wt));
            }
            if let Some(p) = self.preds.get_mut(b) {
                p.push((a, wt));
            }
        }
    }

    /// Initial rank orders: depth-first from each vertex in turn, appending on first visit.
    fn build_layers(&mut self) {
        let n = self.v.len();
        self.preds.resize(n, vec![]);
        self.succs.resize(n, vec![]);
        let ranks = self.v.iter().map(|x| x.rank).max().map_or(0, |r| r + 1);
        self.layers = vec![vec![]; ranks];
        let mut seen = vec![false; n];
        for root in 0..n {
            let mut stack = vec![root];
            while let Some(u) = stack.pop() {
                if seen.get(u) != Some(&false) {
                    continue;
                }
                if let Some(s) = seen.get_mut(u) {
                    *s = true;
                }
                let r = self.rank_of(u);
                if let Some(l) = self.layers.get_mut(r) {
                    l.push(u);
                }
                if let Some(s) = self.succs.get(u) {
                    stack.extend(s.iter().rev().map(|&(w, _)| w));
                }
            }
        }
        self.pos = vec![0; n];
        self.sync_pos();
    }

    fn sync_pos(&mut self) {
        for l in &self.layers {
            for (i, &v) in l.iter().enumerate() {
                if let Some(p) = self.pos.get_mut(v) {
                    *p = i;
                }
            }
        }
    }

    fn relative(&self, v: usize) -> f64 {
        let len = self.layers.get(self.rank_of(v)).map_or(1, Vec::len).max(1) as f64;
        (self.pos.get(v).copied().unwrap_or(0) as f64 + 0.5) / len
    }

    fn order(&mut self) {
        let mut best = self.layers.clone();
        let mut best_c = self.crossings();
        for sweep in 0..SWEEPS {
            if best_c == 0 && self.subgraphs == 0 {
                break;
            }
            let scores = self.cluster_scores();
            let down = sweep % 2 == 0;
            let ranks: Vec<usize> = if down { (1..self.layers.len()).collect() } else { (0..self.layers.len().saturating_sub(1)).rev().collect() };
            for r in ranks {
                self.reorder(r, down, &scores);
            }
            let c = self.crossings();
            if c < best_c || (c == best_c && self.subgraphs > 0) {
                best_c = c;
                best = self.layers.clone();
            }
        }
        self.layers = best;
        self.sync_pos();
    }

    /// Each subgraph's mean relative position over all ranks: one order for siblings everywhere.
    fn cluster_scores(&self) -> Vec<f64> {
        let mut sum = vec![(0.0, 0usize); self.subgraphs];
        for (k, x) in self.v.iter().enumerate() {
            let rel = self.relative(k);
            for &s in &x.chain {
                if let Some(e) = sum.get_mut(s) {
                    e.0 += rel;
                    e.1 += 1;
                }
            }
        }
        sum.into_iter().map(|(s, c)| if c == 0 { 0.5 } else { s / c as f64 }).collect()
    }

    fn reorder(&mut self, r: usize, down: bool, scores: &[f64]) {
        let Some(layer) = self.layers.get(r) else { return };
        let items: Vec<(usize, f64)> = layer
            .iter()
            .map(|&v| {
                let nb = if down { self.preds.get(v) } else { self.succs.get(v) };
                let bary = match nb.filter(|n| !n.is_empty()) {
                    Some(n) => {
                        let (s, w) = n.iter().fold((0.0, 0.0), |(s, w), &(o, wt)| (s + self.relative(o) * wt, w + wt));
                        if w > 0.0 { s / w } else { self.relative(v) }
                    }
                    None => self.relative(v),
                };
                (v, bary)
            })
            .collect();
        let ordered = self.arrange(items, 0, scores);
        if let Some(l) = self.layers.get_mut(r) {
            *l = ordered;
        }
        if let Some(l) = self.layers.get(r) {
            for (i, &v) in l.iter().enumerate() {
                if let Some(p) = self.pos.get_mut(v) {
                    *p = i;
                }
            }
        }
    }

    /// Sort by key, keeping each subgraph's members together (recursively).
    fn arrange(&self, items: Vec<(usize, f64)>, depth: usize, scores: &[f64]) -> Vec<usize> {
        let mut groups: Vec<(f64, Option<usize>, Vec<(usize, f64)>)> = vec![];
        // Subgraph → its index in `groups`, so a wide layer is not searched once per vertex.
        let mut index: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for (v, key) in items {
            match self.vert(v).and_then(|x| x.chain.get(depth)).copied() {
                Some(s) => match index.get(&s).and_then(|&i| groups.get_mut(i)) {
                    Some(g) => g.2.push((v, key)),
                    None => {
                        index.insert(s, groups.len());
                        groups.push((scores.get(s).copied().unwrap_or(key), Some(s), vec![(v, key)]));
                    }
                },
                None => groups.push((key, None, vec![(v, key)])),
            }
        }
        groups.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = vec![];
        for (_, s, members) in groups {
            if s.is_some() && depth < 64 {
                out.extend(self.arrange(members, depth + 1, scores));
            } else {
                out.extend(members.into_iter().map(|m| m.0));
            }
        }
        out
    }

    fn crossings(&mut self) -> usize {
        self.sync_pos();
        let mut total = 0;
        for l in &self.layers {
            let mut segs: Vec<(usize, usize)> = vec![];
            for &a in l {
                for &(b, _) in self.succs.get(a).map(Vec::as_slice).unwrap_or_default() {
                    segs.push((self.pos.get(a).copied().unwrap_or(0), self.pos.get(b).copied().unwrap_or(0)));
                }
            }
            segs.sort_unstable();
            let mut seq: Vec<usize> = segs.into_iter().map(|s| s.1).collect();
            total += inversions(&mut seq);
        }
        total
    }

    /// Minimum distance between centres of `a` and its right neighbour `b`.
    fn sep(&self, a: usize, b: usize, opt: &LayoutOptions, side: TitleSide) -> f64 {
        let (Some(x), Some(y)) = (self.vert(a), self.vert(b)) else { return opt.node_gap };
        let gap = match (x.dummy, y.dummy) {
            (true, true) => opt.node_gap * 0.25,
            (false, false) => opt.node_gap,
            _ => opt.node_gap * 0.5,
        };
        let common = common_prefix(&x.chain, &y.chain);
        let exits = x.chain.len().saturating_sub(common) as f64;
        let enters = y.chain.len().saturating_sub(common) as f64;
        let title = if side == TitleSide::CrossMin { opt.title_h } else { 0.0 };
        (x.cross + y.cross) / 2.0 + gap + x.extra + exits * opt.cluster_pad + enters * (opt.cluster_pad + title)
    }

    fn place(&mut self, opt: &LayoutOptions, side: TitleSide) {
        self.x = vec![0.0; self.v.len()];
        for r in 0..self.layers.len() {
            let Some(l) = self.layers.get(r) else { continue };
            let mut at = 0.0;
            let mut xs = vec![];
            for (i, &v) in l.iter().enumerate() {
                if i > 0 {
                    at += self.sep(l.get(i - 1).copied().unwrap_or(v), v, opt, side);
                }
                xs.push(at);
            }
            let mid = at / 2.0;
            for (&v, x) in l.iter().zip(xs) {
                if let Some(t) = self.x.get_mut(v) {
                    *t = x - mid;
                }
            }
        }
        let n = self.layers.len();
        for round in 0..ROUNDS {
            let both = round + 1 == ROUNDS;
            for r in 1..n {
                self.settle(r, opt, side, true, both);
            }
            for r in (0..n.saturating_sub(1)).rev() {
                self.settle(r, opt, side, false, both);
            }
        }
    }

    /// Move rank `r` towards its neighbours (above when `down`, or both), keeping separations.
    fn settle(&mut self, r: usize, opt: &LayoutOptions, side: TitleSide, down: bool, both: bool) {
        let Some(l) = self.layers.get(r) else { return };
        let mut desired = vec![];
        for &v in l {
            let mut nb: Vec<(usize, f64)> = vec![];
            if down || both {
                nb.extend(self.preds.get(v).into_iter().flatten().copied());
            }
            if !down || both {
                nb.extend(self.succs.get(v).into_iter().flatten().copied());
            }
            let (s, w) = nb.iter().fold((0.0, 0.0), |(s, w), &(o, wt)| (s + self.x.get(o).copied().unwrap_or(0.0) * wt, w + wt));
            desired.push(if w > 0.0 { s / w } else { self.x.get(v).copied().unwrap_or(0.0) });
        }
        let seps: Vec<f64> = l.windows(2).map(|p| self.sep(p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(0), opt, side)).collect();
        let xs = isotonic(&desired, &seps);
        let l = l.clone();
        for (v, x) in l.into_iter().zip(xs) {
            if let Some(t) = self.x.get_mut(v) {
                *t = x;
            }
        }
    }

    /// A subgraph's box spans every rank it does, but ordering only keeps its members together
    /// rank by rank: a vertex of another rank can still land inside the box. Push such vertices
    /// (and the rest of their rank beyond them) out of each subgraph's extent across the flow.
    fn clear_clusters(&mut self, opt: &LayoutOptions, side: TitleSide) {
        for _ in 0..CLEAR_PASSES {
            let mut moved = false;
            for s in 0..self.subgraphs {
                moved |= self.clear_cluster(s, opt, side);
            }
            if !moved {
                return;
            }
        }
    }

    fn clear_cluster(&mut self, s: usize, opt: &LayoutOptions, side: TitleSide) -> bool {
        let inside = |x: &V| x.chain.contains(&s);
        // Extent across the flow (with padding, and the title when it sits across), and rank span.
        let (mut lo, mut hi, mut r0, mut r1) = (f64::INFINITY, f64::NEG_INFINITY, usize::MAX, 0);
        for (k, x) in self.v.iter().enumerate().filter(|(_, x)| inside(x)) {
            let c = self.x.get(k).copied().unwrap_or(0.0);
            let depth = x.chain.len().saturating_sub(x.chain.iter().position(|&t| t == s).unwrap_or(0)) as f64;
            let title = if side == TitleSide::CrossMin { opt.title_h } else { 0.0 };
            lo = lo.min(c - x.cross / 2.0 - depth * (opt.cluster_pad + title));
            hi = hi.max(c + x.cross / 2.0 + x.extra + depth * opt.cluster_pad);
            if !x.dummy {
                (r0, r1) = (r0.min(x.rank), r1.max(x.rank));
            }
        }
        if r0 > r1 || !lo.is_finite() || !hi.is_finite() {
            return false;
        }
        let (mid, gap) = ((lo + hi) / 2.0, opt.node_gap / 2.0);
        let mut moved = false;
        for r in r0..=r1 {
            let Some(layer) = self.layers.get(r).cloned() else { continue };
            let members: Vec<usize> = (0..layer.len()).filter(|&i| layer.get(i).and_then(|&v| self.vert(v)).is_some_and(inside)).collect();
            let is_before = |i: usize, v: usize| match (members.first(), members.last()) {
                (Some(&a), Some(_)) => i < a,
                _ => self.x.get(v).copied().unwrap_or(0.0) < mid,
            };
            let is_after = |i: usize, v: usize| match members.last() {
                Some(&b) => i > b,
                None => self.x.get(v).copied().unwrap_or(0.0) >= mid,
            };
            let outside: Vec<(usize, usize)> =
                layer.iter().copied().enumerate().filter(|&(i, v)| !members.contains(&i) && self.vert(v).is_some_and(|x| !inside(x))).collect();
            // The nearest vertex after the box decides the shift for it and all after it.
            let after = outside.iter().find(|&&(i, v)| is_after(i, v)).map(|&(i, v)| {
                let left = self.x.get(v).copied().unwrap_or(0.0) - self.vert(v).map_or(0.0, |x| x.cross / 2.0);
                (i, hi + gap - left)
            });
            let before = outside.iter().rev().find(|&&(i, v)| is_before(i, v)).map(|&(i, v)| {
                let right = self.x.get(v).copied().unwrap_or(0.0) + self.vert(v).map_or(0.0, |x| x.cross / 2.0 + x.extra);
                (i, right - (lo - gap))
            });
            if let Some((i, d)) = after.filter(|a| a.1 > 1e-6) {
                layer.iter().skip(i).for_each(|&w| self.shift(w, d));
                moved = true;
            }
            if let Some((i, d)) = before.filter(|b| b.1 > 1e-6) {
                layer.iter().take(i + 1).for_each(|&w| self.shift(w, -d));
                moved = true;
            }
        }
        moved
    }

    fn shift(&mut self, v: usize, d: f64) {
        if let Some(x) = self.x.get_mut(v) {
            *x += d;
        }
    }

    /// Each rank's centre along the flow, with room for subgraph titles and padding.
    fn mains(&self, fc: &Flowchart, opt: &LayoutOptions, side: TitleSide, has_labels: bool) -> Vec<f64> {
        let n = self.layers.len();
        // Rank span of each subgraph over its real members.
        let mut span = vec![(usize::MAX, 0usize); fc.subgraphs.len()];
        for x in self.v.iter().filter(|x| !x.dummy) {
            for &s in &x.chain {
                if let Some(e) = span.get_mut(s) {
                    *e = (e.0.min(x.rank), e.1.max(x.rank));
                }
            }
        }
        let (mut before, mut after) = (vec![0.0f64; n], vec![0.0f64; n]);
        let title = |s: TitleSide| if side == s { opt.title_h } else { 0.0 };
        for x in self.v.iter().filter(|x| !x.dummy) {
            let starts = x.chain.iter().filter(|&&s| span.get(s).is_some_and(|e| e.0 == x.rank)).count() as f64;
            let ends = x.chain.iter().filter(|&&s| span.get(s).is_some_and(|e| e.1 == x.rank)).count() as f64;
            if let Some(b) = before.get_mut(x.rank) {
                *b = b.max(starts * (opt.cluster_pad + title(TitleSide::MainMin)));
            }
            if let Some(a) = after.get_mut(x.rank) {
                *a = a.max(ends * (opt.cluster_pad + title(TitleSide::MainMax)));
            }
        }
        let thick: Vec<f64> = self.layers.iter().map(|l| l.iter().filter_map(|&v| self.vert(v)).map(|x| x.main).fold(0.0, f64::max)).collect();
        let gap = if has_labels { opt.rank_gap / 2.0 } else { opt.rank_gap };
        let mut out = Vec::with_capacity(n);
        let mut at = 0.0;
        for r in 0..n {
            let (t, b) = (thick.get(r).copied().unwrap_or(0.0), before.get(r).copied().unwrap_or(0.0));
            if r > 0 {
                at += thick.get(r - 1).copied().unwrap_or(0.0) / 2.0 + after.get(r - 1).copied().unwrap_or(0.0) + gap;
            }
            at += b + t / 2.0;
            out.push(at);
        }
        out
    }

    fn finish(&self, fc: &Flowchart, paths: &[Option<Path>], mains: &[f64], measure: &dyn Fn(&str) -> (f64, f64), opt: &LayoutOptions) -> Layout {
        let dir = fc.direction;
        let to_page = |c: f64, m: f64| match dir {
            Direction::TopDown => (c, m),
            Direction::BottomUp => (c, -m),
            Direction::LeftRight => (m, c),
            Direction::RightLeft => (-m, c),
        };
        let center = |v: usize| -> (f64, f64) {
            let c = self.x.get(v).copied().unwrap_or(0.0);
            let m = mains.get(self.rank_of(v)).copied().unwrap_or(0.0);
            to_page(c, m)
        };
        let page_box = |v: usize| -> NodeBox {
            let (cx, cy) = center(v);
            let (c, m) = self.vert(v).map_or((0.0, 0.0), |x| (x.cross, x.main));
            let (w, h) = if dir.horizontal() { (m, c) } else { (c, m) };
            NodeBox { x: cx - w / 2.0, y: cy - h / 2.0, w, h }
        };
        let nodes: Vec<NodeBox> = (0..fc.nodes.len()).map(page_box).collect();
        let mut edges = vec![];
        for (k, e) in fc.edges.iter().enumerate() {
            if e.from == e.to {
                edges.push(self.self_loop(e.from, &e.label, mains, measure, &to_page));
                continue;
            }
            let Some(Some(p)) = paths.get(k) else {
                edges.push(EdgeRoute::default());
                continue;
            };
            let mut pts: Vec<(f64, f64)> = p.verts.iter().map(|&v| center(v)).collect();
            if p.reversed {
                pts.reverse();
            }
            let shape = |k: usize| fc.nodes.get(k).map(|n| n.shape).unwrap_or_default();
            clip_ends(&mut pts, nodes.get(e.from).copied(), shape(e.from), nodes.get(e.to).copied(), shape(e.to));
            edges.push(EdgeRoute { points: pts, label: p.label.map(page_box), self_loop: false });
        }
        let mut clusters: Vec<Option<ClusterBox>> = vec![None; fc.subgraphs.len()];
        // Innermost first, so a parent's box holds its children's.
        let mut order: Vec<usize> = (0..fc.subgraphs.len()).collect();
        order.sort_by_key(|&s| std::cmp::Reverse(fc.subgraph_chain(s).len()));
        for s in order {
            let mut b: Option<NodeBox> = None;
            for (k, nb) in nodes.iter().enumerate() {
                if fc.nodes.get(k).and_then(|n| n.subgraph) == Some(s) {
                    b = Some(b.map_or(*nb, |x| x.union(*nb)));
                }
            }
            for (c, cb) in clusters.iter().enumerate() {
                if let Some(cb) = cb
                    && fc.subgraphs.get(c).and_then(|g| g.parent) == Some(s)
                {
                    b = Some(b.map_or(cb.rect, |x| x.union(cb.rect)));
                }
            }
            let Some(b) = b else { continue };
            let pad = opt.cluster_pad;
            let mut rect = NodeBox { x: b.x - pad, y: b.y - pad - opt.title_h, w: b.w + 2.0 * pad, h: b.h + 2.0 * pad + opt.title_h };
            let tw = fc.subgraphs.get(s).map_or(0.0, |g| measure(&g.title).0) + 2.0 * pad;
            if tw > rect.w {
                rect.x -= (tw - rect.w) / 2.0;
                rect.w = tw;
            }
            if let Some(slot) = clusters.get_mut(s) {
                *slot = Some(ClusterBox { rect, title_h: opt.title_h });
            }
        }
        normalize(Layout { width: 0.0, height: 0.0, nodes, edges, clusters })
    }

    fn self_loop(
        &self,
        v: usize,
        label: &str,
        mains: &[f64],
        measure: &dyn Fn(&str) -> (f64, f64),
        to_page: &dyn Fn(f64, f64) -> (f64, f64),
    ) -> EdgeRoute {
        let c = self.x.get(v).copied().unwrap_or(0.0);
        let m = mains.get(self.rank_of(v)).copied().unwrap_or(0.0);
        let (cs, ms) = self.vert(v).map_or((0.0, 0.0), |x| (x.cross, x.main));
        let edge = c + cs / 2.0;
        let out = edge + LOOP_W * 0.85;
        let points = vec![to_page(edge, m - ms / 4.0), to_page(out, m - ms / 3.0), to_page(out, m + ms / 3.0), to_page(edge, m + ms / 4.0)];
        let label = (!label.is_empty()).then(|| {
            let (w, h) = measure(label);
            let (x, y) = to_page(out + 4.0 + w / 2.0, m);
            NodeBox { x: x - w / 2.0, y: y - h / 2.0, w, h }
        });
        EdgeRoute { points, label, self_loop: true }
    }
}

/// Shift everything so the top-left is (0, 0) and record the size.
fn normalize(mut l: Layout) -> Layout {
    let mut bb: Option<NodeBox> = None;
    let mut add = |b: NodeBox| bb = Some(bb.map_or(b, |x| x.union(b)));
    l.nodes.iter().for_each(|b| add(*b));
    for e in &l.edges {
        e.points.iter().for_each(|&(x, y)| add(NodeBox { x, y, w: 0.0, h: 0.0 }));
        if let Some(b) = e.label {
            add(b);
        }
    }
    l.clusters.iter().flatten().for_each(|c| add(c.rect));
    let Some(bb) = bb.filter(|b| b.x.is_finite() && b.y.is_finite() && b.w.is_finite() && b.h.is_finite()) else { return Layout::default() };
    let (dx, dy) = (-bb.x, -bb.y);
    let mv = |b: &mut NodeBox| {
        b.x += dx;
        b.y += dy;
    };
    l.nodes.iter_mut().for_each(mv);
    for e in &mut l.edges {
        e.points.iter_mut().for_each(|p| *p = (p.0 + dx, p.1 + dy));
        if let Some(b) = &mut e.label {
            mv(b);
        }
    }
    l.clusters.iter_mut().flatten().for_each(|c| mv(&mut c.rect));
    l.width = bb.w;
    l.height = bb.h;
    l
}

/// Move a route's first and last points from node centres to their outlines.
fn clip_ends(pts: &mut [(f64, f64)], from: Option<NodeBox>, fs: NodeShape, to: Option<NodeBox>, ts: NodeShape) {
    let n = pts.len();
    if n < 2 {
        return;
    }
    if let (Some(b), Some(&next)) = (from, pts.get(1)) {
        let start = clip(b, fs, next);
        if let Some(p) = pts.first_mut() {
            *p = start;
        }
    }
    if let (Some(b), Some(&prev)) = (to, pts.get(n - 2)) {
        let end = clip(b, ts, prev);
        if let Some(p) = pts.last_mut() {
            *p = end;
        }
    }
}

/// Where the ray from `b`'s centre towards `toward` leaves its outline.
fn clip(b: NodeBox, shape: NodeShape, toward: (f64, f64)) -> (f64, f64) {
    let (cx, cy) = b.center();
    let (dx, dy) = (toward.0 - cx, toward.1 - cy);
    let (hw, hh) = (b.w / 2.0, b.h / 2.0);
    if (dx.abs() < 1e-9 && dy.abs() < 1e-9) || hw <= 0.0 || hh <= 0.0 {
        return (cx, cy);
    }
    let t = match shape {
        NodeShape::Diamond => 1.0 / (dx.abs() / hw + dy.abs() / hh),
        NodeShape::Circle | NodeShape::DoubleCircle => 1.0 / ((dx / hw).powi(2) + (dy / hh).powi(2)).sqrt(),
        _ => {
            let tx = if dx.abs() > 1e-9 { hw / dx.abs() } else { f64::INFINITY };
            let ty = if dy.abs() > 1e-9 { hh / dy.abs() } else { f64::INFINITY };
            tx.min(ty)
        }
    };
    let t = if t.is_finite() { t.min(1.0) } else { 1.0 };
    (cx + dx * t, cy + dy * t)
}

/// Inversions in `v` (pairs out of order), by merge sort.
fn inversions(v: &mut Vec<usize>) -> usize {
    let n = v.len();
    if n < 2 {
        return 0;
    }
    let mut right = v.split_off(n / 2);
    let mut count = inversions(v) + inversions(&mut right);
    let mut merged = Vec::with_capacity(n);
    let (mut i, mut j) = (0, 0);
    while i < v.len() || j < right.len() {
        match (v.get(i), right.get(j)) {
            (Some(&a), Some(&b)) if b < a => {
                count += v.len() - i;
                merged.push(b);
                j += 1;
            }
            (Some(&a), _) => {
                merged.push(a);
                i += 1;
            }
            (None, Some(&b)) => {
                merged.push(b);
                j += 1;
            }
            (None, None) => break,
        }
    }
    *v = merged;
    count
}

/// The positions closest (least squares) to `desired` with `x[i+1] - x[i] >= seps[i]`.
fn isotonic(desired: &[f64], seps: &[f64]) -> Vec<f64> {
    let mut offset = Vec::with_capacity(desired.len());
    let mut acc = 0.0;
    for i in 0..desired.len() {
        if i > 0 {
            acc += seps.get(i - 1).copied().unwrap_or(0.0);
        }
        offset.push(acc);
    }
    // Blocks of (sum, count): pool adjacent ones whose means are out of order.
    let mut blocks: Vec<(f64, usize)> = vec![];
    for (d, o) in desired.iter().zip(&offset) {
        blocks.push((d - o, 1));
        while blocks.len() >= 2 {
            let (Some(&(s1, c1)), Some(&(s2, c2))) = (blocks.get(blocks.len() - 2), blocks.last()) else { break };
            if s1 / c1 as f64 <= s2 / c2 as f64 {
                break;
            }
            blocks.pop();
            if let Some(b) = blocks.last_mut() {
                *b = (s1 + s2, c1 + c2);
            }
        }
    }
    let mut out = Vec::with_capacity(desired.len());
    for (s, c) in blocks {
        let mean = s / c as f64;
        for _ in 0..c {
            let o = offset.get(out.len()).copied().unwrap_or(0.0);
            out.push(mean + o);
        }
    }
    out
}

#[cfg(test)]
mod tests;
