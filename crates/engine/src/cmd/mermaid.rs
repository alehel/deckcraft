//! Mermaid diagrams: a group of native shapes generated from Mermaid text.
//!
//! The group keeps the text (`Shape::mermaid`). Editing it re-parses and regenerates the group's
//! children inside the group's current box, so the diagram keeps its place and size. A text that
//! does not parse is refused with the line and column of the problem, and the diagram is left as
//! it was. Children are ordinary shapes and connectors: they render, export and animate like any
//! others, and `mermaid.toShapes` lets go of the text to edit them by hand.

use deckcraft_geom::Xfrm;
use deckcraft_model::{MermaidSource, Presentation, Shape, ShapeId, ShapeKind};
use serde_json::{Value, json};

use super::{CommandSpec, NO_ID_SPACE, always, bad, cmd, current_shapes, has_selection, has_slide, rect_param, str_param, targets};
use crate::{EngineError, Result, Session};

mod build;

/// What `insert.mermaid` draws when no source is given.
pub const SAMPLE: &str = "flowchart TD
    A[Idea] --> B{Worth doing?}
    B -->|Yes| C[Plan it]
    B -->|No| D[Park it]
    C --> E([Ship])";

/// The Mermaid group `id` is, or is inside.
fn mermaid_group(shapes: &[Shape], id: ShapeId) -> Option<&Shape> {
    for sh in shapes {
        if sh.id == id && sh.mermaid.is_some() {
            return Some(sh);
        }
        if let ShapeKind::Group { children, .. } = &sh.kind {
            if sh.mermaid.is_some() && deckcraft_model::find_shape(children, id).is_some() {
                return Some(sh);
            }
            if let Some(g) = mermaid_group(children, id) {
                return Some(g);
            }
        }
    }
    None
}

/// The Mermaid diagram the selection is (or is inside), with its source.
pub fn selected(st: &crate::DocState) -> Option<(ShapeId, String)> {
    let shapes = current_shapes(&st.doc, &st.selection)?;
    let g = st.selection.shapes.iter().find_map(|id| mermaid_group(shapes, *id))?;
    Some((g.id, g.mermaid.as_ref()?.source.clone()))
}

/// Whether `source` parses and lays out: the message a person needs if not.
pub fn validate(source: &str) -> std::result::Result<(), String> {
    if source.len() > deckcraft_mermaid::MAX_SOURCE {
        return Err("the diagram is too long".into());
    }
    build::lay_out(source).map(|_| ())
}

fn target_group(s: &Session, p: &Value, cmd: &str) -> Result<ShapeId> {
    let st = s.doc()?;
    let shapes = current_shapes(&st.doc, &st.selection).ok_or_else(|| bad(cmd, "no slide"))?;
    targets(s, p)?.iter().find_map(|id| mermaid_group(shapes, *id)).map(|g| g.id).ok_or_else(|| bad(cmd, "select a Mermaid diagram"))
}

/// The diagram's shapes for `source` inside `frame`, with fresh ids.
fn generate(cmd: &str, doc: &mut Presentation, source: &str, frame: Xfrm) -> Result<Vec<Shape>> {
    let mut ids_left = true;
    let mut alloc = || {
        let id = doc.alloc_id();
        ids_left &= id.is_some();
        id
    };
    let out = build::shapes(source, frame, &mut alloc).map_err(|e| bad(cmd, e));
    if !ids_left {
        return Err(bad(cmd, NO_ID_SPACE));
    }
    out
}

fn source_param<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    let src = str_param(p, "source").ok_or_else(|| bad(cmd, "source is required"))?;
    if src.len() > deckcraft_mermaid::MAX_SOURCE {
        return Err(bad(cmd, "the diagram is too long"));
    }
    Ok(src)
}

/// `insert.mermaid`: a new diagram on the current slide.
fn insert(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "insert.mermaid";
    let source = match p.get("source") {
        Some(_) => source_param(p, CMD)?.to_string(),
        None => SAMPLE.to_string(),
    };
    let size = s.doc()?.doc.slide_size;
    let frame = rect_param(p, "rect")
        .filter(|r| r.w > 1.0 && r.h > 1.0)
        .unwrap_or_else(|| Xfrm::new(size.width * 0.1, size.height * 0.22, size.width * 0.8, size.height * 0.7));
    let id = s.edit(|doc, sel| {
        let children = generate(CMD, doc, &source, frame)?;
        let id = ShapeId(doc.alloc_id().ok_or_else(|| bad(CMD, NO_ID_SPACE))?);
        let g = Shape {
            id,
            name: "Mermaid diagram".into(),
            xfrm: Some(frame),
            kind: ShapeKind::Group { children, child: frame },
            descr: "Flowchart".into(),
            mermaid: Some(MermaidSource { source }),
            ..Default::default()
        };
        crate::shapes_mut(doc, sel).ok_or_else(|| EngineError::Other("no slide".into()))?.push(g);
        sel.shapes = vec![id];
        sel.text = None;
        Ok(id)
    })?;
    Ok(json!({"id": id.0}))
}

/// `mermaid.edit`: replace the source and redraw in the group's current box.
fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "mermaid.edit";
    let source = source_param(p, CMD)?.to_string();
    let gid = target_group(s, p, CMD)?;
    s.edit(|doc, sel| {
        let g = current_shapes(doc, sel).and_then(|v| deckcraft_model::find_shape(v, gid)).cloned().ok_or_else(|| bad(CMD, "no such shape"))?;
        let frame = g.xfrm.ok_or_else(|| bad(CMD, "the diagram has no box"))?;
        // Redraw unrotated and unflipped in the box; the group keeps its rotation and flips.
        let area = Xfrm { rot: 0.0, flip_h: false, flip_v: false, ..frame };
        let children = generate(CMD, doc, &source, area)?;
        let shapes = crate::shapes_mut(doc, sel).ok_or_else(|| bad(CMD, "no slide"))?;
        let sh = deckcraft_model::find_shape_mut(shapes, gid).ok_or_else(|| bad(CMD, "no such shape"))?;
        sh.kind = ShapeKind::Group { children, child: area };
        sh.mermaid = Some(MermaidSource { source });
        sel.shapes = vec![gid];
        sel.text = None;
        Ok(())
    })?;
    Ok(json!({"id": gid.0}))
}

fn source(s: &mut Session, p: &Value) -> Result<Value> {
    let gid = target_group(s, p, "mermaid.source")?;
    let g = super::shape_of(s, gid)?;
    Ok(json!({"id": gid.0, "source": g.mermaid.map(|m| m.source).unwrap_or_default()}))
}

/// `mermaid.check`: whether a source parses and lays out, without changing anything.
fn check(_: &mut Session, p: &Value) -> Result<Value> {
    let src = source_param(p, "mermaid.check")?;
    match deckcraft_mermaid::parse(src) {
        Err(e) => Ok(json!({"ok": false, "line": e.line, "column": e.column, "message": e.message})),
        Ok(_) => match build::lay_out(src) {
            Err(m) => Ok(json!({"ok": false, "message": m})),
            Ok((fc, l)) => Ok(json!({
                "ok": true,
                "nodes": fc.nodes.len(),
                "edges": fc.edges.len(),
                "subgraphs": fc.subgraphs.len(),
                "direction": fc.direction.keyword(),
                "size": [l.width, l.height],
            })),
        },
    }
}

fn to_shapes(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "mermaid.toShapes";
    let gid = target_group(s, p, CMD)?;
    s.edit(|doc, sel| {
        let shapes = crate::shapes_mut(doc, sel).ok_or_else(|| bad(CMD, "no slide"))?;
        let sh = deckcraft_model::find_shape_mut(shapes, gid).ok_or_else(|| bad(CMD, "no such shape"))?;
        sh.mermaid = None;
        sh.name = "Group".into();
        Ok(())
    })?;
    Ok(json!({"id": gid.0}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "insert.mermaid",
            "Mermaid Diagram",
            ["Insert", "Illustrations"],
            None,
            "{source?: string (Mermaid flowchart text; default a sample), rect?: [x,y,w,h] pt} → {id} (the diagram is fitted and centred in rect)",
            has_slide,
            insert
        ),
        cmd!(
            query "mermaid.source",
            "Mermaid Source",
            ["Mermaid", "Diagram"],
            None,
            "{id?} → {id, source} (id: the diagram or one of its shapes; default the selection)",
            has_selection,
            source
        ),
        cmd!(
            "mermaid.edit",
            "Edit Mermaid Diagram",
            ["Mermaid", "Diagram"],
            None,
            "{id?, source: string} → {id} (redrawn in the diagram's box; a source with errors is refused and changes nothing)",
            has_selection,
            edit
        ),
        cmd!(
            query "mermaid.check",
            "Check Mermaid Source",
            ["Mermaid", "Diagram"],
            None,
            "{source: string} → {ok, line?, column?, message?, nodes?, edges?, subgraphs?, direction?, size?: [w, h] pt}",
            always,
            check
        ),
        cmd!(
            "mermaid.toShapes",
            "Convert to Shapes",
            ["Mermaid", "Diagram"],
            None,
            "{id?} → {id} (the diagram becomes a plain group of its shapes; its Mermaid text is dropped)",
            has_selection,
            to_shapes
        ),
    ]
}

#[cfg(test)]
mod tests;
