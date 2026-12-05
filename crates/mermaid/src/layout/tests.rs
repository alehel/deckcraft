use super::*;
use crate::parse::parse;

fn lay(src: &str) -> (Flowchart, Layout) {
    let fc = match parse(src) {
        Ok(f) => f,
        Err(e) => panic!("{e}"),
    };
    let l = match layout(&fc, &|t| approx_text_size(t, 14.0), &LayoutOptions::default()) {
        Ok(l) => l,
        Err(e) => panic!("{e}"),
    };
    (fc, l)
}

fn idx(fc: &Flowchart, id: &str) -> usize {
    fc.nodes.iter().position(|n| n.id == id).unwrap_or(usize::MAX)
}

fn overlaps(a: &NodeBox, b: &NodeBox) -> bool {
    a.x < b.x + b.w - 0.01 && b.x < a.x + a.w - 0.01 && a.y < b.y + b.h - 0.01 && b.y < a.y + a.h - 0.01
}

fn assert_sane(fc: &Flowchart, l: &Layout) {
    assert_eq!(l.nodes.len(), fc.nodes.len());
    assert_eq!(l.edges.len(), fc.edges.len());
    for (i, a) in l.nodes.iter().enumerate() {
        assert!(a.x >= -1e-6 && a.y >= -1e-6 && a.x + a.w <= l.width + 1e-6 && a.y + a.h <= l.height + 1e-6, "{a:?} in {}x{}", l.width, l.height);
        for b in l.nodes.iter().skip(i + 1) {
            assert!(!overlaps(a, b), "{a:?} overlaps {b:?}");
        }
    }
    for e in &l.edges {
        assert!(e.points.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
    }
}

#[test]
fn top_down_ranks_run_downwards() {
    let (fc, l) = lay("flowchart TD\nA --> B --> C\nA --> C");
    assert_sane(&fc, &l);
    let y = |id: &str| l.nodes[idx(&fc, id)].y;
    assert!(y("A") < y("B") && y("B") < y("C"));
    // A → C spans two ranks: it bends through a dummy, so it has three points.
    assert_eq!(l.edges[2].points.len(), 3);
    // Routes start and end on the outlines.
    let a = l.nodes[idx(&fc, "A")];
    let (sx, sy) = l.edges[0].points[0];
    assert!((sy - (a.y + a.h)).abs() < 0.5 && sx > a.x && sx < a.x + a.w, "{:?} {a:?}", l.edges[0].points);
}

#[test]
fn every_direction() {
    for (dir, check) in [
        ("TD", (|a: NodeBox, b: NodeBox| b.y > a.y) as fn(NodeBox, NodeBox) -> bool),
        ("BT", |a, b| b.y < a.y),
        ("LR", |a, b| b.x > a.x),
        ("RL", |a, b| b.x < a.x),
    ] {
        let (fc, l) = lay(&format!("flowchart {dir}\nA[First step] --> B[Second]"));
        assert_sane(&fc, &l);
        assert!(check(l.nodes[0], l.nodes[1]), "{dir}: {:?}", l.nodes);
    }
    // Horizontal flows keep the node's own width and height (not swapped).
    let (_, l) = lay("flowchart LR\nA[A rather long label]");
    assert!(l.nodes[0].w > l.nodes[0].h * 3.0);
}

#[test]
fn cycles_are_drawn_with_their_direction() {
    let (fc, l) = lay("flowchart TD\nA --> B --> C --> A");
    assert_sane(&fc, &l);
    // C → A goes back up: its route starts at C and ends at A.
    let back = &l.edges[2];
    let (c, a) = (l.nodes[idx(&fc, "C")], l.nodes[idx(&fc, "A")]);
    let (first, last) = (back.points[0], back.points[back.points.len() - 1]);
    assert!((first.1 - c.center().1).abs() < (first.1 - a.center().1).abs());
    assert!((last.1 - a.center().1).abs() < (last.1 - c.center().1).abs());
}

#[test]
fn barycentres_untangle_a_crossing() {
    // Declared in an order that crosses: a1 → b2, a2 → b1.
    let (fc, l) = lay("flowchart TD\na1 --> b2\na2 --> b1\na1 --> c\nb1 ~~~ b2");
    assert_sane(&fc, &l);
    let x = |id: &str| l.nodes[idx(&fc, id)].center().0;
    assert_eq!(x("a1") < x("a2"), x("b2") < x("b1"), "edges a1→b2 and a2→b1 do not cross");
}

#[test]
fn a_chain_is_straight() {
    let (fc, l) = lay("flowchart TD\nA --> B --> C --> D");
    let xs: Vec<f64> = l.nodes.iter().map(|n| n.center().0).collect();
    assert!(xs.iter().all(|x| (x - xs[0]).abs() < 0.5), "{xs:?}");
    assert_sane(&fc, &l);
}

#[test]
fn a_fork_is_centred_under_its_parent() {
    let (fc, l) = lay("flowchart TD\nA --> B\nA --> C");
    let x = |id: &str| l.nodes[idx(&fc, id)].center().0;
    assert!((x("A") - (x("B") + x("C")) / 2.0).abs() < 1.0);
}

#[test]
fn labels_get_their_own_room() {
    let (fc, l) = lay("flowchart TD\nA -->|a fairly long label| B\nA --> C");
    assert_sane(&fc, &l);
    let lb = l.edges[0].label.unwrap_or_default();
    assert!(lb.w > 50.0);
    for n in &l.nodes {
        assert!(!overlaps(&lb, n), "label {lb:?} over node {n:?}");
    }
    let (a, b) = (l.nodes[idx(&fc, "A")], l.nodes[idx(&fc, "B")]);
    assert!(lb.y > a.y + a.h && lb.y + lb.h < b.y, "between its nodes");
}

#[test]
fn subgraphs_enclose_their_members_and_not_others() {
    let (fc, l) = lay("flowchart TD
        start --> a1
        subgraph one [Group one]
            a1 --> a2
        end
        subgraph two [Group two]
            b1 --> b2
        end
        start --> b1
        a2 --> fin
        b2 --> fin
    ");
    assert_sane(&fc, &l);
    let inside = |b: &NodeBox, c: &NodeBox| b.x >= c.x && b.y >= c.y && b.x + b.w <= c.x + c.w && b.y + b.h <= c.y + c.h;
    let c1 = l.clusters[0].unwrap_or_default().rect;
    let c2 = l.clusters[1].unwrap_or_default().rect;
    for id in ["a1", "a2"] {
        assert!(inside(&l.nodes[idx(&fc, id)], &c1), "{id}");
    }
    for id in ["b1", "b2"] {
        assert!(inside(&l.nodes[idx(&fc, id)], &c2), "{id}");
    }
    assert!(!overlaps(&c1, &c2), "{c1:?} {c2:?}");
    for id in ["start", "fin"] {
        let n = l.nodes[idx(&fc, id)];
        assert!(!overlaps(&n, &c1) && !overlaps(&n, &c2), "{id} outside the groups");
    }
    // Room for the title above the first member.
    assert!(l.nodes[idx(&fc, "a1")].y - c1.y >= 20.0);
}

#[test]
fn nested_subgraphs_nest() {
    let (fc, l) = lay("flowchart LR\nsubgraph outer\n  subgraph inner\n    x --> y\n  end\n  z\nend\nx --> z");
    assert_sane(&fc, &l);
    let (o, i) = (l.clusters[0].unwrap_or_default().rect, l.clusters[1].unwrap_or_default().rect);
    assert!(i.x > o.x && i.y > o.y && i.x + i.w < o.x + o.w && i.y + i.h < o.y + o.h, "{o:?} {i:?}");
    assert!(l.clusters.iter().all(Option::is_some));
}

#[test]
fn self_loops_and_empty_subgraphs() {
    let (fc, l) = lay("flowchart TD\nA --> A\nA -->|again| A\nsubgraph empty\nend");
    assert_sane(&fc, &l);
    assert!(l.edges[0].self_loop && l.edges[0].points.len() == 4);
    assert!(l.edges[1].label.is_some());
    assert_eq!(l.clusters, [None]);
}

#[test]
fn isotonic_regression_keeps_separations() {
    let x = isotonic(&[0.0, 0.0, 0.0], &[10.0, 10.0]);
    assert_eq!(x, [-10.0, 0.0, 10.0]);
    let x = isotonic(&[0.0, 100.0], &[10.0]);
    assert_eq!(x, [0.0, 100.0], "free when already apart");
    assert!(isotonic(&[], &[]).is_empty());
}

#[test]
fn inversion_count() {
    assert_eq!(inversions(&mut vec![0, 1, 2]), 0);
    assert_eq!(inversions(&mut vec![2, 1, 0]), 3);
    assert_eq!(inversions(&mut vec![1, 0, 1, 0]), 3);
}

#[test]
fn large_graphs_are_bounded() {
    // A long chain plus edges spanning it: many dummies, still fine.
    let mut src = String::from("flowchart TD\n");
    for k in 0..300 {
        src.push_str(&format!("n{k} --> n{}\n", k + 1));
    }
    let (fc, l) = lay(&src);
    assert_eq!(l.nodes.len(), fc.nodes.len());
    // Many long edges across a long chain run out of vertices: an error, not a hang.
    for k in 0..300 {
        src.push_str(&format!("n0 --> n{}\n", 300 - k % 7));
    }
    let fc = parse(&src).unwrap_or_default();
    assert_eq!(layout(&fc, &|t| approx_text_size(t, 14.0), &LayoutOptions::default()), Err(LayoutError::TooLarge));
}

#[test]
fn empty_and_single() {
    let fc = Flowchart::default();
    let l = layout(&fc, &|t| approx_text_size(t, 14.0), &LayoutOptions::default()).unwrap_or_default();
    assert!(l.nodes.is_empty() && l.width == 0.0);
    let (fc, l) = lay("flowchart TD\nA((x))");
    assert_sane(&fc, &l);
    assert!((l.nodes[0].w - l.nodes[0].h).abs() < 1e-9, "circles are round");
}

#[test]
fn bends_stay_out_of_boxes_they_do_not_belong_to() {
    let (fc, l) = lay("flowchart LR
        start((Start)) --> lint[Lint] & test[Test]
        subgraph CI [Continuous integration]
            lint --> build[[Build]]
            test --> build
        end
        subgraph CD [Delivery]
            build --> stage[(Staging DB)]
            stage -.-> canary{Canary ok?}
        end
        canary ==>|yes| prod>Production]
        canary -->|no| rollback[/Roll back/]
        rollback --> lint
    ");
    assert_sane(&fc, &l);
    let within = |p: (f64, f64), b: &NodeBox| p.0 > b.x && p.0 < b.x + b.w && p.1 > b.y && p.1 < b.y + b.h;
    for (e, r) in fc.edges.iter().zip(&l.edges) {
        let inner = r.points.get(1..r.points.len().saturating_sub(1)).unwrap_or_default();
        for p in inner {
            for (k, n) in l.nodes.iter().enumerate() {
                assert!(!within(*p, n), "edge {}→{} bends through {}", fc.nodes[e.from].id, fc.nodes[e.to].id, fc.nodes[k].id);
            }
            for (s, c) in l.clusters.iter().enumerate() {
                let ends_in = fc.chain(e.from).contains(&s) || fc.chain(e.to).contains(&s);
                if let Some(c) = c
                    && !ends_in
                {
                    assert!(!within(*p, &c.rect), "edge {}→{} bends through {}", fc.nodes[e.from].id, fc.nodes[e.to].id, fc.subgraphs[s].id);
                }
            }
        }
    }
    // Sibling subgraphs do not overlap.
    let (a, b) = (l.clusters[0].unwrap_or_default().rect, l.clusters[1].unwrap_or_default().rect);
    assert!(!overlaps(&a, &b));
}
