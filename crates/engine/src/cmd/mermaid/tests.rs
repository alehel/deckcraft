use deckcraft_model::{Geom, Shape, ShapeId, ShapeKind};
use serde_json::json;

use crate::Session;

fn session() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s
}

fn group(s: &Session, id: u64) -> Shape {
    s.doc().unwrap().shape(ShapeId(id as u32)).unwrap().clone()
}

fn kids(g: &Shape) -> &[Shape] {
    g.children()
}

fn named<'a>(g: &'a Shape, name: &str) -> &'a Shape {
    kids(g).iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", kids(g).iter().map(|c| &c.name).collect::<Vec<_>>()))
}

#[test]
fn insert_draws_nodes_edges_and_labels_inside_the_box() {
    let mut s = session();
    let src = "flowchart LR\n  A[Start] -->|go| B{Check}\n  B --> C((End))\n  B -.-> A";
    let r = s.execute("insert.mermaid", &json!({"source": src, "rect": [50, 60, 600, 300]})).unwrap();
    let id = r["id"].as_u64().unwrap();
    let g = group(&s, id);
    assert_eq!(g.mermaid.as_ref().map(|m| m.source.as_str()), Some(src));
    assert_eq!(s.doc().unwrap().selection.shapes, [ShapeId(id as u32)]);
    let ShapeKind::Group { child, .. } = &g.kind else { panic!("a group") };
    assert_eq!(*child, g.xfrm.unwrap());
    // Three nodes, three edges, one edge label.
    let nodes: Vec<&Shape> = kids(&g).iter().filter(|c| c.name.starts_with("Mermaid node")).collect();
    assert_eq!(nodes.len(), 3);
    assert_eq!(kids(&g).iter().filter(|c| c.name.starts_with("Mermaid edge ") && c.name != "Mermaid edge label").count(), 3);
    assert_eq!(kids(&g).iter().filter(|c| c.name == "Mermaid edge label").count(), 1);
    assert_eq!(named(&g, "Mermaid node B").geom.preset_name(), Some("diamond"));
    assert_eq!(named(&g, "Mermaid node C").geom.preset_name(), Some("ellipse"));
    assert_eq!(named(&g, "Mermaid node A").text.as_ref().unwrap().text(), "Start");
    for c in kids(&g) {
        let x = c.xfrm.unwrap();
        assert!(x.x >= 49.9 && x.y >= 59.9 && x.x + x.w <= 650.1 && x.y + x.h <= 360.1, "{} {x:?}", c.name);
    }
    // Ids are unique across the slide.
    let mut ids: Vec<u32> = kids(&g).iter().map(|c| c.id.0).chain([g.id.0]).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), kids(&g).len() + 1);
}

#[test]
fn straight_edges_are_connectors_glued_to_their_nodes() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({"source": "flowchart TD\nA --> B"})).unwrap()["id"].as_u64().unwrap();
    let g = group(&s, id);
    let (a, b) = (named(&g, "Mermaid node A").id, named(&g, "Mermaid node B").id);
    let e = named(&g, "Mermaid edge 1");
    let ShapeKind::Connector { start, end } = &e.kind else { panic!("a connector: {:?}", e.kind) };
    assert_eq!((start.map(|s| s.0), end.map(|e| e.0)), (Some(a), Some(b)));
    assert_eq!(e.line.as_ref().and_then(|l| l.tail.as_ref()).map(|t| t.kind.as_str()), Some("triangle"), "the arrow at B");
    assert!(e.line.as_ref().unwrap().head.is_none());
    // A sits above B; the connector runs between them, downwards.
    let (ax, bx) = (named(&g, "Mermaid node A").xfrm.unwrap(), named(&g, "Mermaid node B").xfrm.unwrap());
    let ex = e.xfrm.unwrap();
    assert!((ex.y - (ax.y + ax.h)).abs() < 0.5 && (ex.y + ex.h - bx.y).abs() < 0.5, "{ex:?}");
}

#[test]
fn bent_edges_and_self_loops_are_curves() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({"source": "flowchart TD\nA --> B --> C\nA ==> C\nC --> C"})).unwrap()["id"].as_u64().unwrap();
    let g = group(&s, id);
    let curves: Vec<&Shape> = kids(&g).iter().filter(|c| matches!(c.geom, Geom::Custom { .. }) && c.name.starts_with("Mermaid edge")).collect();
    assert_eq!(curves.len(), 2, "A ==> C bends past B; C --> C loops");
    let thick = curves.iter().map(|c| c.line.as_ref().and_then(|l| l.width).unwrap_or(0.0)).fold(0.0, f64::max);
    assert!(thick > 2.0, "`==>` is thick");
}

#[test]
fn edit_redraws_in_place_and_undoes_in_one_step() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({"source": "flowchart TD\nA --> B", "rect": [100, 100, 400, 300]})).unwrap()["id"].as_u64().unwrap();
    // Select a node inside it: edits reach the diagram.
    let node = named(&group(&s, id), "Mermaid node A").id.0;
    s.execute("mermaid.edit", &json!({"id": node, "source": "flowchart LR\nA --> B --> C\nsubgraph S [Team]\nB\nC\nend"})).unwrap();
    let g = group(&s, id);
    assert_eq!(g.xfrm.unwrap(), deckcraft_geom::Xfrm::new(100.0, 100.0, 400.0, 300.0), "same box");
    assert!(kids(&g).iter().any(|c| c.name == "Mermaid node C"));
    assert!(kids(&g).iter().any(|c| c.name == "Mermaid subgraph Team"));
    assert_eq!(s.execute("mermaid.source", &json!({})).unwrap()["source"], json!("flowchart LR\nA --> B --> C\nsubgraph S [Team]\nB\nC\nend"));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(!kids(&group(&s, id)).iter().any(|c| c.name == "Mermaid node C"));
    assert_eq!(group(&s, id).mermaid.unwrap().source, "flowchart TD\nA --> B");
}

#[test]
fn a_broken_source_is_refused_and_changes_nothing() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({})).unwrap()["id"].as_u64().unwrap();
    let before = s.doc().unwrap().doc.clone();
    let rev = s.doc().unwrap().revision;
    let e = s.execute("mermaid.edit", &json!({"id": id, "source": "flowchart TD\nA --> B\nC D"})).unwrap_err();
    assert!(e.to_string().contains("line 3"), "{e}");
    assert_eq!(*s.doc().unwrap().doc, *before);
    assert_eq!(s.doc().unwrap().revision, rev);
    assert!(s.execute("insert.mermaid", &json!({"source": "sequenceDiagram\nA->>B: hi"})).is_err());
    assert!(s.execute("insert.mermaid", &json!({"source": "flowchart TD"})).unwrap_err().to_string().contains("no nodes"));
    // Not a Mermaid diagram.
    let other = s.execute("shape.insert", &json!({"preset": "rect", "rect": [0, 0, 50, 50]})).unwrap()["id"].as_u64().unwrap();
    assert!(s.execute("mermaid.edit", &json!({"id": other, "source": "flowchart TD\nA"})).is_err());
}

#[test]
fn check_reports_errors_and_counts() {
    let mut s = Session::with_new();
    let ok = s.execute("mermaid.check", &json!({"source": "graph LR\nA --> B & C\nsubgraph x\nC\nend"})).unwrap();
    assert_eq!((ok["ok"].clone(), ok["nodes"].clone(), ok["edges"].clone(), ok["subgraphs"].clone()), (json!(true), json!(3), json!(2), json!(1)));
    assert_eq!(ok["direction"], json!("LR"));
    let bad = s.execute("mermaid.check", &json!({"source": "flowchart TD\n  A[oops"})).unwrap();
    assert_eq!((bad["ok"].clone(), bad["line"].clone()), (json!(false), json!(2)));
    assert!(bad["message"].as_str().unwrap().contains("brackets"));
    assert!(s.execute("mermaid.check", &json!({})).is_err(), "source is required");
}

#[test]
fn styles_reach_the_shapes() {
    let mut s = session();
    let src = "flowchart TD\nclassDef hot fill:#ff0000,color:#ffffff,stroke-width:3px\nA:::hot --> B\nstyle B fill:none,stroke-dasharray:4\nlinkStyle 0 stroke:#00ff00";
    let id = s.execute("insert.mermaid", &json!({"source": src})).unwrap()["id"].as_u64().unwrap();
    let g = group(&s, id);
    let a = named(&g, "Mermaid node A");
    assert_eq!(a.fill, Some(deckcraft_model::Fill::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::rgb(255, 0, 0)))));
    let b = named(&g, "Mermaid node B");
    assert_eq!(b.fill, Some(deckcraft_model::Fill::None));
    assert!(b.line.as_ref().unwrap().dash.is_some());
    let e = named(&g, "Mermaid edge 1");
    assert_eq!(
        e.line.as_ref().unwrap().fill,
        Some(deckcraft_model::Fill::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::rgb(0, 255, 0))))
    );
}

#[test]
fn to_shapes_lets_go_of_the_source() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({})).unwrap()["id"].as_u64().unwrap();
    let n = kids(&group(&s, id)).len();
    s.execute("mermaid.toShapes", &json!({"id": id})).unwrap();
    let g = group(&s, id);
    assert!(g.mermaid.is_none() && kids(&g).len() == n);
    assert!(s.execute("mermaid.source", &json!({"id": id})).is_err());
}

#[test]
fn source_survives_deckcraft_and_pptx_round_trips() {
    let mut s = session();
    let src = "flowchart TD\n  A[\"Quote \\\" and <br> break\"] --> B\n  %% a comment";
    let id = s.execute("insert.mermaid", &json!({"source": src})).unwrap()["id"].as_u64().unwrap();
    let doc = s.doc().unwrap().doc.as_ref().clone();
    let native = deckcraft_format::load(&deckcraft_format::save(&doc).unwrap()).unwrap();
    assert!(native.slides[1].shapes.iter().any(|x| x.mermaid.as_ref().is_some_and(|m| m.source == src)));

    let bytes = deckcraft_pptx::export(&doc).unwrap();
    let back = deckcraft_pptx::import(&bytes).unwrap();
    assert!(back.validate().is_empty());
    let g = back.slides[1].shapes.iter().find(|x| x.mermaid.is_some()).expect("the diagram comes back");
    assert_eq!(g.mermaid.as_ref().unwrap().source, src, "newlines and quotes intact");
    assert!(g.tags.is_empty(), "the source tag is lifted out, not left in tags");
    assert!(g.children().len() >= 3);

    // Opened from the PPTX, it is still editable.
    let path = std::env::temp_dir().join(format!("deckcraft-mermaid-{}.pptx", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let mut s2 = Session::new();
    s2.execute("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
    let _ = std::fs::remove_file(&path);
    s2.execute("slide.go", &json!({"index": 1})).unwrap();
    s2.execute("mermaid.edit", &json!({"id": g.id.0, "source": "flowchart TD\nX --> Y"})).unwrap();
    let _ = id;
}

#[test]
fn resized_groups_redraw_at_their_new_size() {
    let mut s = session();
    let id = s.execute("insert.mermaid", &json!({"source": "flowchart LR\nA --> B", "rect": [0, 0, 300, 200]})).unwrap()["id"].as_u64().unwrap();
    s.execute("shape.resize", &json!({"ids": [id], "w": 600, "h": 400})).unwrap();
    let g = group(&s, id);
    let frame = g.xfrm.unwrap();
    assert_eq!((frame.w, frame.h), (600.0, 400.0));
    s.execute("mermaid.edit", &json!({"id": id, "source": "flowchart LR\nA --> B --> C"})).unwrap();
    let g = group(&s, id);
    let ShapeKind::Group { child, .. } = &g.kind else { panic!() };
    assert_eq!(g.xfrm.unwrap(), frame);
    assert_eq!(*child, frame, "child space is reset to the box: no stretched text");
}

#[test]
fn every_flowchart_feature_builds_without_trouble() {
    let mut s = session();
    let src = r#"---
title: Everything
---
flowchart RL
    a[Rect] --> b(Round) --> c([Stadium]) --> d[[Sub]] --> e[(Db)]
    f((Circle)) --o g(((Double))) --x h>Flag] <--> i{Decide} --- j{{Hex}}
    k[/Para/] -.-> l[\Alt\] ==> m[/Trap\] ~~~ n[\TrapAlt/]
    subgraph outer [Outer]
        direction TB
        subgraph inner
            a & f --> k
        end
        m
    end
    n --> n
    i -- "a label" --> a
"#;
    let r = s.execute("insert.mermaid", &json!({"source": src})).unwrap();
    let g = group(&s, r["id"].as_u64().unwrap());
    assert!(kids(&g).iter().all(|c| c.xfrm.is_some_and(|x| x.w.is_finite() && x.h.is_finite())));
    assert_eq!(kids(&g).iter().filter(|c| c.name.starts_with("Mermaid subgraph")).count(), 2);
    // It renders.
    let doc = s.doc().unwrap().doc.clone();
    let img = deckcraft_render::render_slide(&doc, 1, &deckcraft_render::RenderOpts { scale: 0.5, ..Default::default() });
    assert!(img.width > 0);
}
