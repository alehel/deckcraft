use super::*;

fn ok(src: &str) -> Flowchart {
    match parse(src) {
        Ok(f) => f,
        Err(e) => panic!("{src:?}: {e}"),
    }
}

fn node<'a>(f: &'a Flowchart, id: &str) -> &'a Node {
    f.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("no node {id}"))
}

fn pairs(f: &Flowchart) -> Vec<(String, String)> {
    f.edges.iter().map(|e| (f.nodes[e.from].id.clone(), f.nodes[e.to].id.clone())).collect()
}

#[test]
fn header_and_direction() {
    assert_eq!(ok("flowchart TD\nA").direction, Direction::TopDown);
    assert_eq!(ok("graph LR\nA").direction, Direction::LeftRight);
    assert_eq!(ok("flowchart rl\nA").direction, Direction::RightLeft);
    assert_eq!(ok("flowchart\nA").direction, Direction::TopDown);
    assert_eq!(ok("\n%% a comment\ngraph BT;A-->B").edges.len(), 1, "statements after `;` on the header line");
    let e = parse("sequenceDiagram\nA->>B: hi").unwrap_err();
    assert!(e.message.contains("only flowcharts"), "{e}");
    assert_eq!((e.line, e.column), (1, 1));
    assert!(parse("flowchart XY\nA").unwrap_err().message.contains("unknown direction"));
    assert!(parse("").is_err() && parse("   \n%% only a comment").is_err());
}

#[test]
fn front_matter_title_is_kept() {
    let f = ok("---\ntitle: Release flow\n---\nflowchart LR\nA --> B");
    assert_eq!(f.title.as_deref(), Some("Release flow"));
    assert_eq!(f.edges.len(), 1);
}

#[test]
fn every_node_shape() {
    let f = ok(r#"flowchart TD
        a[Rect] --> b(Round) --> c([Stadium]) --> d[[Sub]] --> e[(Db)]
        f((Circle)) --> g(((Double))) --> h>Flag] --> i{Decide} --> j{{Hex}}
        k[/Para/] --> l[\Alt\] --> m[/Trap\] --> n[\TrapAlt/] --> o
    "#);
    let want = [
        ("a", NodeShape::Rect, "Rect"),
        ("b", NodeShape::Round, "Round"),
        ("c", NodeShape::Stadium, "Stadium"),
        ("d", NodeShape::Subroutine, "Sub"),
        ("e", NodeShape::Cylinder, "Db"),
        ("f", NodeShape::Circle, "Circle"),
        ("g", NodeShape::DoubleCircle, "Double"),
        ("h", NodeShape::Asymmetric, "Flag"),
        ("i", NodeShape::Diamond, "Decide"),
        ("j", NodeShape::Hexagon, "Hex"),
        ("k", NodeShape::Parallelogram, "Para"),
        ("l", NodeShape::ParallelogramAlt, "Alt"),
        ("m", NodeShape::Trapezoid, "Trap"),
        ("n", NodeShape::TrapezoidAlt, "TrapAlt"),
        ("o", NodeShape::Rect, "o"),
    ];
    for (id, shape, label) in want {
        let n = node(&f, id);
        assert_eq!((n.shape, n.label.as_str()), (shape, label), "{id}");
    }
    assert_eq!(f.edges.len(), 12);
}

#[test]
fn labels_quotes_entities_and_line_breaks() {
    let f = ok(r#"flowchart TD
        A["Text with ] and (parens)"] --> B[Line one<br>line two]
        C["a #quot;quoted#quot; word"] --> D("x #35; y")
        E[/path/to/x]
    "#);
    assert_eq!(node(&f, "A").label, "Text with ] and (parens)");
    assert_eq!(node(&f, "B").label, "Line one\nline two");
    assert_eq!(node(&f, "C").label, "a \"quoted\" word");
    assert_eq!(node(&f, "D").label, "x # y");
    assert_eq!((node(&f, "E").shape, node(&f, "E").label.as_str()), (NodeShape::Rect, "/path/to/x"), "not a parallelogram without its closer");
}

#[test]
fn a_later_definition_sets_the_shape_and_a_mention_keeps_it() {
    let f = ok("flowchart TD\nA --> B\nB{Ready?} --> C\nA --> B");
    assert_eq!(node(&f, "B").shape, NodeShape::Diamond);
    assert_eq!(node(&f, "B").label, "Ready?");
    assert_eq!(f.nodes.len(), 3);
}

#[test]
fn edge_kinds() {
    let f = ok("flowchart LR
        a --> b
        a --- c
        a -.-> d
        a -.- e
        a ==> f
        a === g
        a ~~~ h
        a --o i
        a --x j
        a <--> k
        a o--o l
        a x--x m
        a ----> n
        a -...-> o
    ");
    let e = |to: &str| f.edges.iter().find(|e| f.nodes[e.to].id == to).cloned().unwrap_or_default();
    assert_eq!((e("b").stroke, e("b").end, e("b").length), (EdgeStroke::Normal, EdgeEnd::Arrow, 1));
    assert_eq!((e("c").stroke, e("c").end), (EdgeStroke::Normal, EdgeEnd::None));
    assert_eq!((e("d").stroke, e("d").end), (EdgeStroke::Dotted, EdgeEnd::Arrow));
    assert_eq!((e("e").stroke, e("e").end), (EdgeStroke::Dotted, EdgeEnd::None));
    assert_eq!((e("f").stroke, e("f").end), (EdgeStroke::Thick, EdgeEnd::Arrow));
    assert_eq!((e("g").stroke, e("g").end), (EdgeStroke::Thick, EdgeEnd::None));
    assert_eq!(e("h").stroke, EdgeStroke::Invisible);
    assert_eq!(e("i").end, EdgeEnd::Circle);
    assert_eq!(e("j").end, EdgeEnd::Cross);
    assert_eq!((e("k").start, e("k").end), (EdgeEnd::Arrow, EdgeEnd::Arrow));
    assert_eq!((e("l").start, e("l").end), (EdgeEnd::Circle, EdgeEnd::Circle));
    assert_eq!((e("m").start, e("m").end), (EdgeEnd::Cross, EdgeEnd::Cross));
    assert_eq!(e("n").length, 3, "each extra dash adds a rank");
    assert_eq!((e("o").stroke, e("o").length), (EdgeStroke::Dotted, 3));
}

#[test]
fn ids_that_start_like_edge_ends() {
    let f = ok("flowchart TD\nA-->oven\nB---xylophone\nC --> x\nmy-node --> D");
    assert_eq!(pairs(&f), [("A", "oven"), ("B", "xylophone"), ("C", "x"), ("my-node", "D")].map(|(a, b)| (a.into(), b.into())));
    assert_eq!(f.edges[0].end, EdgeEnd::Arrow);
    assert_eq!(f.edges[1].end, EdgeEnd::None);
}

#[test]
fn edge_labels_both_ways() {
    let f = ok("flowchart TD
        A -->|Yes| B
        A -- No --> C
        A -. maybe .-> D
        A == sure ==> E
        A --- |plain| F
        A -- \"quoted -- text\" --> G
    ");
    let labels: Vec<&str> = f.edges.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["Yes", "No", "maybe", "sure", "plain", "quoted -- text"]);
    assert_eq!(f.edges[2].stroke, EdgeStroke::Dotted);
    assert_eq!(f.edges[3].stroke, EdgeStroke::Thick);
}

#[test]
fn chains_and_ampersands() {
    let f = ok("flowchart TD\nA --> B --> C\nD & E --> F & G");
    assert_eq!(pairs(&f), [("A", "B"), ("B", "C"), ("D", "F"), ("D", "G"), ("E", "F"), ("E", "G")].map(|(a, b)| (a.into(), b.into())));
}

#[test]
fn subgraphs_nest_and_claim_their_nodes() {
    let f = ok("flowchart TB
        c1 --> a2
        subgraph one [First group]
            a1 --> a2
            subgraph inner
                x
            end
        end
        subgraph \"Quoted title\"
            b1
        end
        subgraph Two words
            c1
        end
        one --> b1
    ");
    assert_eq!(f.subgraphs.len(), 4);
    assert_eq!((f.subgraphs[0].id.as_str(), f.subgraphs[0].title.as_str()), ("one", "First group"));
    assert_eq!((f.subgraphs[1].title.as_str(), f.subgraphs[1].parent), ("inner", Some(0)));
    assert_eq!(f.subgraphs[2].title, "Quoted title");
    assert_eq!(f.subgraphs[3].title, "Two words");
    assert_eq!(node(&f, "a2").subgraph, Some(0), "a node mentioned first outside moves in");
    assert_eq!(node(&f, "x").subgraph, Some(1));
    assert_eq!(node(&f, "c1").subgraph, Some(3));
    assert_eq!(f.chain(f.nodes.iter().position(|n| n.id == "x").unwrap_or(0)), [0, 1]);
    // `one --> b1` comes from the group's last member; no node is made for `one`.
    assert!(f.nodes.iter().all(|n| n.id != "one"));
    assert!(pairs(&f).contains(&("x".into(), "b1".into())), "{:?}", pairs(&f));
}

#[test]
fn unbalanced_subgraphs_are_errors() {
    let e = parse("flowchart TD\nsubgraph s\nA\n").unwrap_err();
    assert!(e.message.contains("no `end`"), "{e}");
    let e = parse("flowchart TD\nA\nend").unwrap_err();
    assert_eq!((e.line, e.column), (3, 1));
}

#[test]
fn styles_classes_and_link_styles() {
    let f = ok("flowchart TD
        classDef default fill:#eee
        classDef hot fill:#f96,stroke:#333,stroke-width:4px,color:white,font-weight:bold
        classDef ghost fill:none,stroke-dasharray: 5 5
        A:::hot --> B
        B --> C
        class C ghost
        style B fill:rgb(10, 20, 30)
        linkStyle 0 stroke:#ff0000,stroke-width:3px
        linkStyle default stroke-dasharray:3
    ");
    let a = &node(&f, "A").style;
    assert_eq!(
        (a.fill, a.stroke, a.stroke_width, a.color, a.bold),
        (Some(Rgb(255, 153, 102)), Some(Rgb(51, 51, 51)), Some(4.0), Some(Rgb(255, 255, 255)), true)
    );
    assert_eq!(node(&f, "B").style.fill, Some(Rgb(10, 20, 30)), "style wins over the default class");
    let c = &node(&f, "C").style;
    assert!(c.no_fill && c.fill.is_none() && c.dashed);
    assert_eq!((f.edges[0].style.stroke, f.edges[0].style.stroke_width), (Some(Rgb(255, 0, 0)), Some(3.0)));
    assert!(f.edges.iter().all(|e| e.style.dashed));
}

#[test]
fn comments_directives_and_ignored_statements() {
    let f = ok("%%{init: {'theme':'dark'}}%%\nflowchart TD\n  A --> B %% trailing\n  click A \"https://example.org\"\n  accTitle: Steps\n");
    assert_eq!(f.edges.len(), 1);
    assert_eq!(f.nodes.len(), 2);
}

#[test]
fn errors_point_at_the_problem() {
    let e = parse("flowchart TD\nA --> B\nA B").unwrap_err();
    assert_eq!((e.line, e.column), (3, 3), "{e}");
    assert!(e.message.contains("expected an edge"), "{e}");
    let e = parse("flowchart TD\n  A[open --> B").unwrap_err();
    assert!(e.message.contains("brackets"), "{e}");
    assert_eq!(e.line, 2);
    let e = parse("flowchart TD\nA -->").unwrap_err();
    assert!(e.message.contains("needs a node"), "{e}");
    let e = parse("flowchart TD\nA -- label without end B").unwrap_err();
    assert!(e.message.contains("closing"), "{e}");
    assert!(e.to_string().starts_with("line 2, column"));
}

#[test]
fn limits_hold() {
    let big = format!("flowchart TD\n{}", "A".repeat(MAX_SOURCE));
    assert!(parse(&big).unwrap_err().message.contains("longer"));
    let many: String = (0..=MAX_NODES).map(|k| format!("n{k}\n")).collect();
    assert!(parse(&format!("flowchart TD\n{many}")).unwrap_err().message.contains("nodes"));
    let deep: String = (0..20).map(|k| format!("subgraph s{k}\n")).collect();
    assert!(parse(&format!("flowchart TD\n{deep}")).unwrap_err().message.contains("deep"));
    let long = format!("flowchart TD\nA {}> B", "-".repeat(100));
    assert_eq!(ok(&long).edges[0].length, 8, "edge length is capped");
}

#[test]
fn hostile_input_never_panics() {
    let samples = [
        "flowchart TD\n[[[[[",
        "flowchart TD\nA((((((",
        "flowchart TD\nA[\"unterminated",
        "flowchart TD\nA -->|unterminated",
        "flowchart TD\n-->",
        "flowchart TD\nA & & B",
        "flowchart TD\nA --> B & --> C",
        "flowchart TD\nA[é漢字🙂] --> B{{ü}}",
        "flowchart TD\nA[#99999999999; #;] --> B",
        "flowchart TD\nstyle\nclass\nclassDef\nlinkStyle 99 stroke:red",
        "flowchart TD\nA:::",
        "flowchart TD\nsubgraph\nend\nsubgraph \"\"\nend",
        "flowchart TD\n<-->",
        "flowchart TD\nA o",
        "flowchart TD\nA -. x",
        "graph",
        "---\ntitle: x",
    ];
    for s in samples {
        let _ = parse(s);
    }
    // Every prefix of a realistic diagram.
    let src =
        "flowchart LR\n  A[Start] -->|go| B{Ok?}\n  B -- yes --> C([Done])\n  subgraph S [Group]\n    C -.-> D[(Db)]\n  end\n  style A fill:#fff";
    for k in 0..src.len() {
        if let Some(p) = src.get(..k) {
            let _ = parse(p);
        }
    }
}
