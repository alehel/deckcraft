//! A laid-out Mermaid flowchart as native shapes: subgraph boxes, edges (glued straight
//! connectors, or smooth freeform curves where they bend), nodes, and edge labels on top.

use deckcraft_color::{Rgba, SchemeSlot};
use deckcraft_geom::{Point, Xfrm};
use deckcraft_mermaid::{EdgeEnd, EdgeStroke, Flowchart, Layout, LayoutOptions, NodeBox, NodeShape, Rgb, Style, approx_text_size};
use deckcraft_model::style::{Compound, Dash, LineEnd};
use deckcraft_model::text::{Align, Anchor, AutoFit, TextBody};
use deckcraft_model::{ColorRef, ColorTransform, CustomPath, Fill, Geom, Line, Shape, ShapeId, ShapeKind};

/// Label size, in points, at the layout's natural scale.
pub(super) const BASE_SIZE: f64 = 14.0;
/// Largest enlargement when fitting a small diagram into its frame.
const MAX_SCALE: f64 = 1.5;
/// Smallest scale, past which a diagram is unreadable anyway.
const MIN_SCALE: f64 = 0.05;

/// Parse and lay out `src` at natural size.
pub(super) fn lay_out(src: &str) -> Result<(Flowchart, Layout), String> {
    let fc = deckcraft_mermaid::parse(src).map_err(|e| e.to_string())?;
    if fc.nodes.is_empty() {
        return Err("the diagram has no nodes yet".into());
    }
    let l = deckcraft_mermaid::layout(&fc, &|t| approx_text_size(t, BASE_SIZE), &LayoutOptions::default()).map_err(|e| e.to_string())?;
    if !(l.width.is_finite() && l.height.is_finite()) {
        return Err("the diagram could not be laid out".into());
    }
    Ok((fc, l))
}

/// The shapes of `src` fitted and centred in `frame`. `alloc` hands out shape ids.
pub(super) fn shapes(src: &str, frame: Xfrm, alloc: &mut dyn FnMut() -> Option<u32>) -> Result<Vec<Shape>, String> {
    let (fc, l) = lay_out(src)?;
    let fit = |avail: f64, need: f64| if need > 1e-6 { avail / need } else { MAX_SCALE };
    let s = fit(frame.w, l.width).min(fit(frame.h, l.height)).clamp(MIN_SCALE, MAX_SCALE);
    let p = Place { s, ox: frame.x + (frame.w - l.width * s) / 2.0, oy: frame.y + (frame.h - l.height * s) / 2.0 };
    let mut id = || alloc().map(ShapeId).ok_or_else(|| "no shape ids left".to_string());

    let mut nodes = Vec::with_capacity(fc.nodes.len());
    for (n, b) in fc.nodes.iter().zip(&l.nodes) {
        nodes.push(node(id()?, n, p.xfrm(*b), s));
    }
    let mut out = vec![];
    for (k, g) in fc.subgraphs.iter().enumerate() {
        if let Some(Some(c)) = l.clusters.get(k) {
            out.push(cluster(id()?, &g.title, &g.style, p.xfrm(c.rect), c.title_h * s, s));
        }
    }
    let mut labels = vec![];
    for (e, r) in fc.edges.iter().zip(&l.edges) {
        if e.stroke == EdgeStroke::Invisible || r.points.len() < 2 {
            continue;
        }
        let pts: Vec<Point> = r.points.iter().map(|&(x, y)| p.point(x, y)).collect();
        let line = edge_line(e.stroke, e.start, e.end, &e.style, s);
        let ends = (nodes.get(e.from), nodes.get(e.to));
        let mut sh = if pts.len() == 2 && !r.self_loop { connector(&pts, line, ends) } else { curve(&pts, line) };
        sh.id = id()?;
        sh.name = format!("Mermaid edge {}", out.len() + 1);
        out.push(sh);
        if let Some(b) = r.label.filter(|_| !e.label.is_empty()) {
            labels.push(edge_label(id()?, &e.label, p.xfrm(b), s));
        }
    }
    out.extend(nodes);
    out.extend(labels);
    Ok(out)
}

/// Layout space to slide space.
struct Place {
    s: f64,
    ox: f64,
    oy: f64,
}

impl Place {
    fn point(&self, x: f64, y: f64) -> Point {
        Point::new(self.ox + x * self.s, self.oy + y * self.s)
    }
    fn xfrm(&self, b: NodeBox) -> Xfrm {
        Xfrm::new(self.ox + b.x * self.s, self.oy + b.y * self.s, b.w * self.s, b.h * self.s)
    }
}

fn rgb(c: Rgb) -> ColorRef {
    ColorRef::rgb(Rgba::rgb(c.0, c.1, c.2))
}

fn tint(slot: SchemeSlot, pct: i32) -> ColorRef {
    ColorRef::scheme(slot).with(ColorTransform::LumMod(100_000 - pct * 1000)).with(ColorTransform::LumOff(pct * 1000))
}

/// Centred text that never wraps (the layout sized the box for it) and never shrinks.
fn label_body(text: &str, size: f64, color: ColorRef, style: &Style) -> TextBody {
    let mut body = TextBody::from_text(text);
    body.body.anchor = Some(Anchor::Middle);
    body.body.wrap = Some(false);
    body.body.autofit = Some(AutoFit::None);
    let inset = (2.0 * size / BASE_SIZE).max(0.5);
    (body.body.inset_l, body.body.inset_r, body.body.inset_t, body.body.inset_b) = (Some(inset), Some(inset), Some(inset), Some(inset));
    let size = (size * 2.0).round() / 2.0;
    for para in &mut body.paragraphs {
        para.props.align = Some(Align::Center);
        para.end_props.size = Some(size);
        for run in &mut para.runs {
            run.props.size = Some(size);
            run.props.fill = Some(Fill::solid(color.clone()));
            run.props.bold = style.bold.then_some(true);
            run.props.italic = style.italic.then_some(true);
        }
    }
    body
}

fn styled_fill(style: &Style, default: ColorRef) -> Fill {
    match style.fill {
        Some(c) => Fill::solid(rgb(c)),
        None if style.no_fill => Fill::None,
        None => Fill::solid(default),
    }
}

fn styled_line(style: &Style, default: ColorRef, width: f64, s: f64) -> Line {
    if style.no_stroke {
        return Line::none();
    }
    let mut line = Line::solid(style.stroke.map_or(default, rgb), style.stroke_width.unwrap_or(width) * s.sqrt());
    if style.dashed {
        line.dash = Some(Dash::Preset { name: "dash".into() });
    }
    line
}

fn node(id: ShapeId, n: &deckcraft_mermaid::Node, x: Xfrm, s: f64) -> Shape {
    let (geom, flip_h) = match n.shape {
        NodeShape::Rect => (Geom::preset("rect"), false),
        NodeShape::Round => (Geom::Preset { name: "roundRect".into(), adj: vec![12_000.0] }, false),
        NodeShape::Stadium => (Geom::Preset { name: "roundRect".into(), adj: vec![50_000.0] }, false),
        NodeShape::Subroutine => (Geom::preset("flowChartPredefinedProcess"), false),
        NodeShape::Cylinder => (Geom::preset("can"), false),
        NodeShape::Circle | NodeShape::DoubleCircle => (Geom::preset("ellipse"), false),
        NodeShape::Diamond => (Geom::preset("diamond"), false),
        NodeShape::Hexagon => (Geom::preset("hexagon"), false),
        NodeShape::Parallelogram => (Geom::preset("parallelogram"), false),
        NodeShape::ParallelogramAlt => (Geom::preset("parallelogram"), true),
        NodeShape::Trapezoid => (Geom::preset("trapezoid"), false),
        NodeShape::TrapezoidAlt => (Geom::preset("flowChartManualOperation"), false),
        NodeShape::Asymmetric => (asymmetric(x.w, x.h), false),
    };
    let mut line = styled_line(&n.style, ColorRef::scheme(SchemeSlot::Accent1), 1.25, s);
    if n.shape == NodeShape::DoubleCircle && !n.style.no_stroke {
        line.compound = Some(Compound::Double);
        line.width = line.width.map(|w| w * 2.5);
    }
    let text = n.style.color.map_or(ColorRef::scheme(SchemeSlot::Dk1), rgb);
    Shape {
        id,
        name: format!("Mermaid node {}", n.id),
        xfrm: Some(Xfrm { flip_h, ..x }),
        geom,
        fill: Some(styled_fill(&n.style, tint(SchemeSlot::Accent1, 80))),
        line: Some(line),
        text: Some(label_body(&n.label, BASE_SIZE * s, text, &n.style)),
        descr: n.label.replace('\n', " "),
        ..Default::default()
    }
}

/// `A>text]`: a box notched on its left.
fn asymmetric(w: f64, h: f64) -> Geom {
    let notch = (h * 0.35).min(w / 3.0);
    let d = format!("M 0 0 L {w} 0 L {w} {h} L 0 {h} L {notch} {} Z", h / 2.0);
    Geom::Custom { paths: vec![CustomPath { w, h, d, ..Default::default() }] }
}

fn cluster(id: ShapeId, title: &str, style: &Style, x: Xfrm, title_h: f64, s: f64) -> Shape {
    let mut body =
        label_body(title, BASE_SIZE * 0.9 * s, style.color.map_or(ColorRef::scheme(SchemeSlot::Dk1), rgb), &Style { bold: true, ..style.clone() });
    body.body.anchor = Some(Anchor::Top);
    body.body.inset_t = Some((title_h * 0.15).max(1.0));
    Shape {
        id,
        name: format!("Mermaid subgraph {}", if title.is_empty() { "(untitled)" } else { title }),
        xfrm: Some(x),
        geom: Geom::Preset { name: "roundRect".into(), adj: vec![4_000.0] },
        fill: Some(styled_fill(style, tint(SchemeSlot::Accent1, 92))),
        line: Some(styled_line(style, tint(SchemeSlot::Accent1, 40), 0.75, s)),
        text: Some(body),
        ..Default::default()
    }
}

fn edge_line(stroke: EdgeStroke, start: EdgeEnd, end: EdgeEnd, style: &Style, s: f64) -> Line {
    let width = if stroke == EdgeStroke::Thick { 2.75 } else { 1.25 };
    let mut line = styled_line(style, ColorRef::scheme(SchemeSlot::Tx1), width, s);
    if stroke == EdgeStroke::Dotted {
        line.dash = Some(Dash::Preset { name: "sysDash".into() });
    }
    let mark = |e: EdgeEnd| {
        let kind = match e {
            EdgeEnd::None => return None,
            EdgeEnd::Arrow => "triangle",
            EdgeEnd::Circle => "oval",
            // OOXML has no cross line end; a diamond marks it as a distinct end.
            EdgeEnd::Cross => "diamond",
        };
        Some(LineEnd { kind: kind.into(), w: "med".into(), len: "med".into() })
    };
    line.head = mark(start);
    line.tail = mark(end);
    line
}

/// The connection site of `node` nearest `p`.
fn site(node: &Shape, p: Point) -> Option<(ShapeId, u32)> {
    let x = node.xfrm?;
    let a = x.affine();
    let geo = deckcraft_render::shape_geometry(node, x.w, x.h);
    let best = geo.sites.iter().enumerate().map(|(k, q)| (k, (a * *q - p).hypot())).min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some((node.id, u32::try_from(best.0).ok()?))
}

/// A straight connector from `pts[0]` to `pts[1]`, glued to the nodes it joins.
fn connector(pts: &[Point], line: Line, (from, to): (Option<&Shape>, Option<&Shape>)) -> Shape {
    let (a, b) = (pts.first().copied().unwrap_or_default(), pts.last().copied().unwrap_or_default());
    let xfrm = Xfrm {
        x: a.x.min(b.x),
        y: a.y.min(b.y),
        w: (b.x - a.x).abs(),
        h: (b.y - a.y).abs(),
        flip_h: b.x < a.x,
        flip_v: b.y < a.y,
        ..Default::default()
    };
    Shape {
        kind: ShapeKind::Connector { start: from.and_then(|n| site(n, a)), end: to.and_then(|n| site(n, b)) },
        geom: Geom::preset("straightConnector1"),
        xfrm: Some(xfrm),
        line: Some(line),
        ..Default::default()
    }
}

/// A smooth open curve through `pts` (Catmull-Rom as cubic Béziers).
fn curve(pts: &[Point], line: Line) -> Shape {
    let at = |k: isize| -> Point {
        let k = k.clamp(0, pts.len() as isize - 1) as usize;
        pts.get(k).copied().unwrap_or_default()
    };
    let mut segs: Vec<[Point; 3]> = vec![];
    for i in 0..pts.len().saturating_sub(1) {
        let i = i as isize;
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        segs.push([p1 + (p2 - p0) / 6.0, p2 - (p3 - p1) / 6.0, p2]);
    }
    let all = std::iter::once(at(0)).chain(segs.iter().flatten().copied());
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for q in all {
        (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
    }
    let (w, h) = ((x1 - x0).max(0.01), (y1 - y0).max(0.01));
    let f = |q: Point| format!("{:.2} {:.2}", q.x - x0, q.y - y0);
    let mut d = format!("M {}", f(at(0)));
    for [c1, c2, e] in &segs {
        d.push_str(&format!(" C {} {} {}", f(*c1), f(*c2), f(*e)));
    }
    Shape {
        geom: Geom::Custom { paths: vec![CustomPath { w, h, d, fill: deckcraft_geom::preset::FillMode::None, stroke: true }] },
        xfrm: Some(Xfrm::new(x0, y0, w, h)),
        fill: Some(Fill::None),
        line: Some(line),
        ..Default::default()
    }
}

fn edge_label(id: ShapeId, text: &str, x: Xfrm, s: f64) -> Shape {
    Shape {
        id,
        name: "Mermaid edge label".into(),
        xfrm: Some(x),
        fill: Some(Fill::solid(ColorRef::scheme(SchemeSlot::Bg1))),
        line: Some(Line::none()),
        text: Some(label_body(text, BASE_SIZE * s, ColorRef::scheme(SchemeSlot::Tx1), &Style::default())),
        text_box: true,
        ..Default::default()
    }
}
