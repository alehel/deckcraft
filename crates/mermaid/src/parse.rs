//! Mermaid flowchart syntax: `flowchart TD` / `graph LR`, node shapes, edges with labels, chains
//! (`A --> B --> C`), `&` groups, subgraphs, `classDef` / `class` / `:::`, `style` and `linkStyle`.

use std::collections::HashMap;
use std::fmt;

/// Longest source accepted, in bytes.
pub const MAX_SOURCE: usize = 200_000;
/// Most nodes a flowchart may have.
pub const MAX_NODES: usize = 1_000;
/// Most edges a flowchart may have.
pub const MAX_EDGES: usize = 2_000;
/// Deepest subgraph nesting.
const MAX_DEPTH: usize = 16;
/// Most subgraphs.
const MAX_SUBGRAPHS: usize = 200;
/// Longest edge (`---------->`), in ranks.
const MAX_LENGTH: u32 = 8;
/// Longest label kept, in characters.
const MAX_LABEL: usize = 2_000;

/// Which way the flow runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    TopDown,
    BottomUp,
    LeftRight,
    RightLeft,
}

impl Direction {
    fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "TB" | "TD" => Some(Direction::TopDown),
            "BT" => Some(Direction::BottomUp),
            "LR" => Some(Direction::LeftRight),
            "RL" => Some(Direction::RightLeft),
            _ => None,
        }
    }
    /// Mermaid's keyword for it.
    pub fn keyword(self) -> &'static str {
        match self {
            Direction::TopDown => "TD",
            Direction::BottomUp => "BT",
            Direction::LeftRight => "LR",
            Direction::RightLeft => "RL",
        }
    }
    /// Whether ranks run left to right (or right to left).
    pub fn horizontal(self) -> bool {
        matches!(self, Direction::LeftRight | Direction::RightLeft)
    }
}

/// A node's outline, by the brackets around its label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NodeShape {
    /// `A[text]`, or a bare `A`.
    #[default]
    Rect,
    /// `A(text)`
    Round,
    /// `A([text])`
    Stadium,
    /// `A[[text]]`
    Subroutine,
    /// `A[(text)]`
    Cylinder,
    /// `A((text))`
    Circle,
    /// `A(((text)))`
    DoubleCircle,
    /// `A>text]`
    Asymmetric,
    /// `A{text}`
    Diamond,
    /// `A{{text}}`
    Hexagon,
    /// `A[/text/]`
    Parallelogram,
    /// `A[\text\]`
    ParallelogramAlt,
    /// `A[/text\]` (wider at the bottom)
    Trapezoid,
    /// `A[\text/]` (wider at the top)
    TrapezoidAlt,
}

/// An sRGB colour from a style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// What `classDef`, `style` and `linkStyle` set. Unset fields keep the theme's look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub fill: Option<Rgb>,
    /// `fill:none` / `fill:transparent`.
    pub no_fill: bool,
    pub stroke: Option<Rgb>,
    /// `stroke:none`.
    pub no_stroke: bool,
    /// Outline width in px (treated as points).
    pub stroke_width: Option<f64>,
    /// Text colour.
    pub color: Option<Rgb>,
    /// `stroke-dasharray`.
    pub dashed: bool,
    /// `font-weight:bold`.
    pub bold: bool,
    /// `font-style:italic`.
    pub italic: bool,
}

impl Style {
    /// Lay `over` on top of this style: what it sets wins.
    fn merge(&mut self, over: &Style) {
        if over.fill.is_some() || over.no_fill {
            self.fill = over.fill;
            self.no_fill = over.no_fill;
        }
        if over.stroke.is_some() || over.no_stroke {
            self.stroke = over.stroke;
            self.no_stroke = over.no_stroke;
        }
        self.stroke_width = over.stroke_width.or(self.stroke_width);
        self.color = over.color.or(self.color);
        self.dashed |= over.dashed;
        self.bold |= over.bold;
        self.italic |= over.italic;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub id: String,
    /// The text shown (the id when none is given). `\n` separates lines.
    pub label: String,
    pub shape: NodeShape,
    /// Classes from `class` and `:::`, in order.
    pub classes: Vec<String>,
    /// The effective style: the `default` class, then its classes, then `style` statements.
    pub style: Style,
    /// The innermost subgraph it belongs to.
    pub subgraph: Option<usize>,
    /// Given a shape or label somewhere (not only mentioned).
    explicit: bool,
}

/// How an edge's line is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeStroke {
    /// `-->`, `---`
    #[default]
    Normal,
    /// `==>`, `===`
    Thick,
    /// `-.->`, `-.-`
    Dotted,
    /// `~~~`: affects layout only.
    Invisible,
}

/// What an edge end carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeEnd {
    #[default]
    None,
    /// `>` (or `<` at the start)
    Arrow,
    /// `o`
    Circle,
    /// `x`
    Cross,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub label: String,
    pub stroke: EdgeStroke,
    /// The end at `from`.
    pub start: EdgeEnd,
    /// The end at `to`.
    pub end: EdgeEnd,
    /// Minimum ranks spanned: 1 for `-->`, 2 for `--->`…
    pub length: u32,
    /// From `linkStyle`.
    pub style: Style,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subgraph {
    pub id: String,
    pub title: String,
    pub parent: Option<usize>,
    pub style: Style,
}

/// A parsed flowchart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flowchart {
    pub direction: Direction,
    /// From front matter (`---\ntitle: …\n---`).
    pub title: Option<String>,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub subgraphs: Vec<Subgraph>,
}

impl Flowchart {
    /// The subgraphs `node` is in, outermost first.
    pub fn chain(&self, node: usize) -> Vec<usize> {
        let mut v = vec![];
        let mut at = self.nodes.get(node).and_then(|n| n.subgraph);
        while let Some(s) = at {
            if v.len() > MAX_DEPTH || v.contains(&s) {
                break;
            }
            v.push(s);
            at = self.subgraphs.get(s).and_then(|g| g.parent);
        }
        v.reverse();
        v
    }
    /// The subgraphs subgraph `s` is in, outermost first, and `s` itself.
    pub fn subgraph_chain(&self, s: usize) -> Vec<usize> {
        let mut v = vec![];
        let mut at = Some(s);
        while let Some(s) = at {
            if v.len() > MAX_DEPTH || v.contains(&s) || s >= self.subgraphs.len() {
                break;
            }
            v.push(s);
            at = self.subgraphs.get(s).and_then(|g| g.parent);
        }
        v.reverse();
        v
    }
}

/// Where and why the source could not be read. Lines and columns count from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.column, self.message)
    }
}

impl std::error::Error for ParseError {}

fn err<T>(line: usize, column: usize, message: impl Into<String>) -> Result<T, ParseError> {
    Err(ParseError { line, column, message: message.into() })
}

/// Parse a Mermaid flowchart.
pub fn parse(src: &str) -> Result<Flowchart, ParseError> {
    if src.len() > MAX_SOURCE {
        return err(1, 1, format!("the diagram is longer than {} KB", MAX_SOURCE / 1000));
    }
    let lines: Vec<&str> = src.lines().collect();
    let (start, title) = front_matter(&lines);
    let mut b = Builder { fc: Flowchart { title, ..Default::default() }, ..Default::default() };
    let mut header = false;
    let mut last_line = 1;
    for (k, raw) in lines.iter().enumerate().skip(start) {
        let line = k + 1;
        last_line = line;
        let text = strip_comment(raw);
        for (col, stmt) in split_statements(&text) {
            if stmt.trim().is_empty() {
                continue;
            }
            if header {
                b.statement(line, col, &stmt)?;
            } else {
                b.header(line, col, &stmt)?;
                header = true;
            }
        }
    }
    if !header {
        return err(1, 1, "a flowchart starts with `flowchart` or `graph`, e.g. `flowchart TD`");
    }
    if let Some(&s) = b.stack.last() {
        let id = b.fc.subgraphs.get(s).map(|g| g.id.clone()).unwrap_or_default();
        return err(last_line, 1, format!("subgraph `{id}` has no `end`"));
    }
    Ok(b.finish())
}

/// Skip YAML front matter; return the first line after it and its `title`, if any.
fn front_matter(lines: &[&str]) -> (usize, Option<String>) {
    let Some(first) = lines.iter().position(|l| !l.trim().is_empty()) else { return (0, None) };
    if lines.get(first).map(|l| l.trim()) != Some("---") {
        return (0, None);
    }
    let mut title = None;
    for (k, l) in lines.iter().enumerate().skip(first + 1) {
        let t = l.trim();
        if t == "---" {
            return (k + 1, title);
        }
        if let Some(v) = t.strip_prefix("title:") {
            let v = v.trim().trim_matches('"').trim_matches('\'').trim();
            if !v.is_empty() {
                title = Some(v.chars().take(MAX_LABEL).collect());
            }
        }
    }
    (0, None)
}

/// The line without a `%%` comment (or `%%{…}%%` directive) outside quotes.
fn strip_comment(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            quoted = !quoted;
        } else if c == '%' && !quoted && chars.peek() == Some(&'%') {
            break;
        }
        out.push(c);
    }
    out
}

/// Split a line on `;` outside quotes and brackets: (0-based char column, statement).
fn split_statements(line: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut start = 0;
    let (mut quoted, mut depth, mut piped) = (false, 0i32, false);
    for (i, c) in line.chars().enumerate() {
        match c {
            '"' => quoted = !quoted,
            '[' | '(' | '{' if !quoted => depth += 1,
            ']' | ')' | '}' if !quoted => depth = (depth - 1).max(0),
            '|' if !quoted && depth == 0 => piped = !piped,
            ';' if !quoted && depth == 0 && !piped => {
                out.push((start, std::mem::take(&mut cur)));
                start = i + 1;
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push((start, cur));
    out
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Clean a label: quotes and markdown backticks off, `<br>` to a new line, entities decoded.
fn clean_label(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s.get(1..s.len() - 1).unwrap_or_default().trim();
    }
    if s.len() >= 2 && s.starts_with('`') && s.ends_with('`') {
        s = s.get(1..s.len() - 1).unwrap_or_default().trim();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let lower = rest.get(..6.min(rest.len())).map(str::to_ascii_lowercase).unwrap_or_default();
        if lower.starts_with("<br")
            && let Some(end) = rest.find('>')
        {
            out.push('\n');
            rest = rest.get(end + 1..).unwrap_or_default();
            continue;
        }
        if (c == '#' || c == '&')
            && let Some(semi) = rest.get(1..).and_then(|r| r.find(';')).filter(|k| *k <= 8)
        {
            let name = rest.get(1..semi + 1).unwrap_or_default();
            if let Some(ch) = entity(name) {
                out.push(ch);
                rest = rest.get(semi + 2..).unwrap_or_default();
                continue;
            }
        }
        out.push(c);
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    let lines: Vec<&str> = out.split('\n').map(str::trim).collect();
    lines.join("\n").chars().take(MAX_LABEL).collect()
}

fn entity(name: &str) -> Option<char> {
    match name {
        "quot" => Some('"'),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "nbsp" => Some('\u{a0}'),
        "apos" => Some('\''),
        n if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => n.parse::<u32>().ok().and_then(char::from_u32).filter(|c| !c.is_control()),
        _ => None,
    }
}

/// Parse a colour: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(r, g, b)` or a few names.
fn color(v: &str) -> Option<Rgb> {
    let v = v.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let digit = |k: usize| hex.get(k..k + 1).and_then(|d| u8::from_str_radix(d, 16).ok());
        let pair = |k: usize| hex.get(k..k + 2).and_then(|d| u8::from_str_radix(d, 16).ok());
        return match hex.len() {
            3 | 4 => Some(Rgb(digit(0)? * 17, digit(1)? * 17, digit(2)? * 17)),
            6 | 8 => Some(Rgb(pair(0)?, pair(2)?, pair(4)?)),
            _ => None,
        };
    }
    if let Some(inner) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")).and_then(|r| r.strip_suffix(')')) {
        let n: Vec<u8> = inner.split(',').take(3).filter_map(|p| p.trim().parse::<f64>().ok()).map(|f| f.clamp(0.0, 255.0).round() as u8).collect();
        return match n[..] {
            [r, g, b] => Some(Rgb(r, g, b)),
            _ => None,
        };
    }
    let named = match v.as_str() {
        "white" => Rgb(255, 255, 255),
        "black" => Rgb(0, 0, 0),
        "red" => Rgb(255, 0, 0),
        "green" => Rgb(0, 128, 0),
        "lime" => Rgb(0, 255, 0),
        "blue" => Rgb(0, 0, 255),
        "yellow" => Rgb(255, 255, 0),
        "orange" => Rgb(255, 165, 0),
        "purple" => Rgb(128, 0, 128),
        "pink" => Rgb(255, 192, 203),
        "gray" | "grey" => Rgb(128, 128, 128),
        "lightgray" | "lightgrey" => Rgb(211, 211, 211),
        "darkgray" | "darkgrey" => Rgb(169, 169, 169),
        "lightblue" => Rgb(173, 216, 230),
        "lightgreen" => Rgb(144, 238, 144),
        "brown" => Rgb(165, 42, 42),
        "cyan" | "aqua" => Rgb(0, 255, 255),
        "magenta" | "fuchsia" => Rgb(255, 0, 255),
        "navy" => Rgb(0, 0, 128),
        "teal" => Rgb(0, 128, 128),
        "gold" => Rgb(255, 215, 0),
        "silver" => Rgb(192, 192, 192),
        _ => return None,
    };
    Some(named)
}

/// Parse `fill:#f9f,stroke:#333,stroke-width:4px`. Unknown properties are ignored.
fn style_props(s: &str) -> Style {
    let mut st = Style::default();
    let mut parts = vec![];
    let (mut depth, mut cur) = (0i32, String::new());
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = (depth - 1).max(0),
            ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    parts.push(cur);
    for p in parts {
        let Some((k, v)) = p.split_once(':') else { continue };
        let v = v.trim().trim_end_matches("!important").trim();
        let none = matches!(v, "none" | "transparent");
        match k.trim().to_ascii_lowercase().as_str() {
            "fill" | "background" | "background-color" => {
                st.fill = color(v);
                st.no_fill = none;
            }
            "stroke" | "border-color" => {
                st.stroke = color(v);
                st.no_stroke = none;
            }
            "stroke-width" | "border-width" => {
                st.stroke_width = v.trim_end_matches("px").trim().parse::<f64>().ok().filter(|w| w.is_finite()).map(|w| w.clamp(0.0, 20.0));
            }
            "color" => st.color = color(v),
            "stroke-dasharray" => st.dashed = !v.is_empty() && v != "0" && !none,
            "font-weight" => st.bold = matches!(v, "bold" | "bolder" | "600" | "700" | "800" | "900"),
            "font-style" => st.italic = v == "italic",
            _ => {}
        }
    }
    st
}

/// A cursor over one statement.
struct Cur {
    chars: Vec<char>,
    i: usize,
    line: usize,
    col0: usize,
}

impl Cur {
    fn new(s: &str, line: usize, col0: usize) -> Self {
        Cur { chars: s.chars().collect(), i: 0, line, col0 }
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }
    fn peek_at(&self, k: usize) -> Option<char> {
        self.chars.get(self.i + k).copied()
    }
    fn eof(&self) -> bool {
        self.i >= self.chars.len()
    }
    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }
    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.peek_at(k) == Some(c))
    }
    /// The char index of the next `pat` at or after `from`.
    fn find(&self, pat: &str, from: usize) -> Option<usize> {
        let p: Vec<char> = pat.chars().collect();
        (from..self.chars.len()).find(|&k| p.iter().enumerate().all(|(j, c)| self.chars.get(k + j) == Some(c)))
    }
    fn text(&self, from: usize, to: usize) -> String {
        self.chars.get(from..to.min(self.chars.len())).map(|s| s.iter().collect()).unwrap_or_default()
    }
    fn error<T>(&self, message: impl Into<String>) -> Result<T, ParseError> {
        err(self.line, self.col0 + self.i + 1, message)
    }
    /// A node id: letters, digits, `_`, and `-` between them.
    fn ident(&mut self) -> String {
        let start = self.i;
        while let Some(c) = self.peek() {
            let hyphen = c == '-' && self.i > start && self.peek_at(1).is_some_and(is_id_char);
            if is_id_char(c) || hyphen {
                self.i += 1;
            } else {
                break;
            }
        }
        self.text(start, self.i)
    }
}

/// What an edge token says, before its ends are known.
struct EdgeSpec {
    stroke: EdgeStroke,
    start: EdgeEnd,
    end: EdgeEnd,
    length: u32,
    label: String,
}

const OPENERS: [(&str, &str, NodeShape); 12] = [
    ("(((", ")))", NodeShape::DoubleCircle),
    ("((", "))", NodeShape::Circle),
    ("([", "])", NodeShape::Stadium),
    ("[[", "]]", NodeShape::Subroutine),
    ("[(", ")]", NodeShape::Cylinder),
    ("{{", "}}", NodeShape::Hexagon),
    ("[/", "", NodeShape::Parallelogram),
    ("[\\", "", NodeShape::ParallelogramAlt),
    ("[", "]", NodeShape::Rect),
    ("(", ")", NodeShape::Round),
    ("{", "}", NodeShape::Diamond),
    (">", "]", NodeShape::Asymmetric),
];

#[derive(Default)]
struct Builder {
    fc: Flowchart,
    ids: HashMap<String, usize>,
    subgraph_ids: HashMap<String, usize>,
    stack: Vec<usize>,
    class_defs: HashMap<String, Style>,
    /// `class ids name` and `style id props`, resolved at the end (ids may come later).
    classes: Vec<(String, String)>,
    styles: Vec<(String, Style)>,
    link_styles: Vec<(Option<Vec<usize>>, Style)>,
}

impl Builder {
    fn header(&mut self, line: usize, col: usize, stmt: &str) -> Result<(), ParseError> {
        let mut words = stmt.split_whitespace();
        let kw = words.next().unwrap_or_default();
        if kw != "flowchart" && kw != "graph" && kw != "flowchart-elk" {
            let what = if kw.is_empty() { "nothing".to_string() } else { format!("`{kw}`") };
            return err(line, col + 1, format!("only flowcharts are supported so far: start with `flowchart TD` (found {what})"));
        }
        if let Some(d) = words.next() {
            self.fc.direction = Direction::parse(d).ok_or(ParseError {
                line,
                column: col + 1,
                message: format!("unknown direction `{d}`: use TD, TB, BT, LR or RL"),
            })?;
        }
        if let Some(extra) = words.next() {
            return err(line, col + 1, format!("unexpected `{extra}` after the direction: put statements on the next line or after `;`"));
        }
        Ok(())
    }

    fn statement(&mut self, line: usize, col: usize, stmt: &str) -> Result<(), ParseError> {
        let lead = stmt.chars().take_while(|c| c.is_whitespace()).count();
        let col = col + lead;
        let t = stmt.trim();
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let rest = rest.trim();
        let keyword_use = rest.chars().next().is_some_and(|c| is_id_char(c) || c == '"' || c == '[');
        match word {
            "end" if rest.is_empty() => {
                if self.stack.pop().is_none() {
                    return err(line, col + 1, "`end` without a `subgraph`");
                }
                Ok(())
            }
            "subgraph" => self.subgraph(line, col, rest),
            "direction" if Direction::parse(rest).is_some() => Ok(()),
            "classDef" if keyword_use => {
                let (names, props) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let st = style_props(props);
                for n in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    self.class_defs.insert(n.to_string(), st.clone());
                }
                Ok(())
            }
            "class" if keyword_use => {
                let Some((ids, name)) = rest.rsplit_once(char::is_whitespace) else {
                    return err(line, col + 1, "`class` needs node ids and a class name");
                };
                for id in ids.split(',').map(str::trim).filter(|n| !n.is_empty()) {
                    self.classes.push((id.to_string(), name.trim().to_string()));
                }
                Ok(())
            }
            "style" if keyword_use => {
                let (id, props) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                self.styles.push((id.to_string(), style_props(props)));
                Ok(())
            }
            "linkStyle" if keyword_use => {
                let (which, props) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let st = style_props(props);
                if which == "default" {
                    self.link_styles.push((None, st));
                } else {
                    let ks: Vec<usize> = which.split(',').filter_map(|k| k.trim().parse().ok()).collect();
                    self.link_styles.push((Some(ks), st));
                }
                Ok(())
            }
            "click" | "accTitle:" | "accDescr:" | "accTitle" | "accDescr" if keyword_use || word.ends_with(':') => Ok(()),
            _ => self.chain(line, col, t),
        }
    }

    fn subgraph(&mut self, line: usize, col: usize, rest: &str) -> Result<(), ParseError> {
        if self.stack.len() >= MAX_DEPTH {
            return err(line, col + 1, format!("subgraphs nest at most {MAX_DEPTH} deep"));
        }
        if self.fc.subgraphs.len() >= MAX_SUBGRAPHS {
            return err(line, col + 1, format!("a flowchart has at most {MAX_SUBGRAPHS} subgraphs"));
        }
        let n = self.fc.subgraphs.len();
        let (id, title) = if rest.is_empty() {
            (format!("subGraph{n}"), String::new())
        } else if rest.starts_with('"') {
            (format!("subGraph{n}"), clean_label(rest))
        } else {
            let id: String = rest.chars().take_while(|c| is_id_char(*c) || *c == '-').collect();
            let after = rest.get(id.len()..).unwrap_or_default().trim();
            if id.is_empty() {
                (format!("subGraph{n}"), clean_label(rest))
            } else if after.is_empty() {
                (id.clone(), id)
            } else if let Some(inner) = after.strip_prefix('[').and_then(|a| a.strip_suffix(']')) {
                (id, clean_label(inner))
            } else {
                (rest.to_string(), clean_label(rest))
            }
        };
        self.subgraph_ids.entry(id.clone()).or_insert(n);
        self.fc.subgraphs.push(Subgraph { id, title, parent: self.stack.last().copied(), style: Style::default() });
        self.stack.push(n);
        Ok(())
    }

    fn chain(&mut self, line: usize, col: usize, stmt: &str) -> Result<(), ParseError> {
        let mut c = Cur::new(stmt, line, col);
        let mut prev = self.node_group(&mut c)?;
        loop {
            c.skip_ws();
            if c.eof() {
                return Ok(());
            }
            let e = edge(&mut c)?;
            c.skip_ws();
            if c.eof() {
                return c.error("an edge needs a node after it");
            }
            let next = self.node_group(&mut c)?;
            for &a in &prev {
                for &b in &next {
                    if self.fc.edges.len() >= MAX_EDGES {
                        return c.error(format!("a flowchart has at most {MAX_EDGES} edges"));
                    }
                    self.fc.edges.push(Edge {
                        from: a,
                        to: b,
                        label: e.label.clone(),
                        stroke: e.stroke,
                        start: e.start,
                        end: e.end,
                        length: e.length,
                        style: Style::default(),
                    });
                }
            }
            prev = next;
        }
    }

    fn node_group(&mut self, c: &mut Cur) -> Result<Vec<usize>, ParseError> {
        let mut v = vec![];
        loop {
            c.skip_ws();
            v.push(self.node(c)?);
            c.skip_ws();
            if c.peek() == Some('&') {
                c.i += 1;
                continue;
            }
            return Ok(v);
        }
    }

    fn node(&mut self, c: &mut Cur) -> Result<usize, ParseError> {
        let id = c.ident();
        if id.is_empty() {
            return match c.peek() {
                Some(ch) => c.error(format!("expected a node id, found `{ch}`")),
                None => c.error("expected a node id"),
            };
        }
        let shape = node_shape(c)?;
        let mut classes = vec![];
        while c.starts_with(":::") {
            c.i += 3;
            let name = c.ident();
            if name.is_empty() {
                return c.error("expected a class name after `:::`");
            }
            classes.push(name);
        }
        let k = match self.ids.get(&id) {
            Some(&k) => k,
            None => {
                if self.fc.nodes.len() >= MAX_NODES {
                    return c.error(format!("a flowchart has at most {MAX_NODES} nodes"));
                }
                let k = self.fc.nodes.len();
                self.fc.nodes.push(Node { id: id.clone(), label: id.clone(), ..Default::default() });
                self.ids.insert(id, k);
                k
            }
        };
        let here = self.stack.last().copied();
        let moves = self.fc.nodes.get(k).map(|n| n.subgraph).is_some_and(|cur| match (cur, here) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(cur), Some(h)) => cur != h && self.fc.subgraph_chain(h).contains(&cur),
        });
        let Some(n) = self.fc.nodes.get_mut(k) else { return c.error("internal: lost a node") };
        if moves {
            n.subgraph = here;
        }
        if let Some((shape, label)) = shape {
            n.shape = shape;
            n.label = label;
            n.explicit = true;
        }
        n.classes.extend(classes);
        Ok(k)
    }

    fn finish(mut self) -> Flowchart {
        self.redirect_subgraph_edges();
        let base = self.class_defs.get("default").cloned().unwrap_or_default();
        for (id, class) in std::mem::take(&mut self.classes) {
            if let Some(n) = self.ids.get(&id).and_then(|&k| self.fc.nodes.get_mut(k)) {
                n.classes.push(class);
            } else if let Some(s) = self.subgraph_ids.get(&id).and_then(|&k| self.fc.subgraphs.get_mut(k))
                && let Some(st) = self.class_defs.get(&class)
            {
                s.style.merge(st);
            }
        }
        for n in &mut self.fc.nodes {
            let mut st = base.clone();
            for c in &n.classes {
                if let Some(d) = self.class_defs.get(c) {
                    st.merge(d);
                }
            }
            n.style = st;
        }
        for (id, st) in std::mem::take(&mut self.styles) {
            if let Some(n) = self.ids.get(&id).and_then(|&k| self.fc.nodes.get_mut(k)) {
                n.style.merge(&st);
            } else if let Some(s) = self.subgraph_ids.get(&id).and_then(|&k| self.fc.subgraphs.get_mut(k)) {
                s.style.merge(&st);
            }
        }
        for (which, st) in std::mem::take(&mut self.link_styles) {
            match which {
                None => self.fc.edges.iter_mut().for_each(|e| e.style.merge(&st)),
                Some(ks) => {
                    for k in ks {
                        if let Some(e) = self.fc.edges.get_mut(k) {
                            e.style.merge(&st);
                        }
                    }
                }
            }
        }
        self.fc
    }

    /// An edge to or from a subgraph's id (`A --> sub1`) goes to a node inside it: the first
    /// member for edges in, the last for edges out. The stand-in node is dropped.
    fn redirect_subgraph_edges(&mut self) {
        let mut drop = vec![];
        for (k, n) in self.fc.nodes.iter().enumerate() {
            let Some(&s) = self.subgraph_ids.get(&n.id) else { continue };
            if n.explicit {
                continue;
            }
            let members: Vec<usize> = (0..self.fc.nodes.len()).filter(|&m| m != k && self.fc.chain(m).contains(&s)).collect();
            let (Some(&first), Some(&last)) = (members.first(), members.last()) else { continue };
            drop.push((k, first, last));
        }
        if drop.is_empty() {
            return;
        }
        for &(k, first, last) in &drop {
            for e in &mut self.fc.edges {
                if e.to == k {
                    e.to = first;
                }
                if e.from == k {
                    e.from = last;
                }
            }
        }
        let gone: Vec<usize> = drop.iter().map(|d| d.0).collect();
        let mut map = vec![usize::MAX; self.fc.nodes.len()];
        let mut kept = vec![];
        for (k, n) in std::mem::take(&mut self.fc.nodes).into_iter().enumerate() {
            if !gone.contains(&k) {
                if let Some(m) = map.get_mut(k) {
                    *m = kept.len();
                }
                kept.push(n);
            }
        }
        self.fc.nodes = kept;
        self.fc.edges.retain_mut(|e| match (map.get(e.from).copied(), map.get(e.to).copied()) {
            (Some(f), Some(t)) if f != usize::MAX && t != usize::MAX => {
                e.from = f;
                e.to = t;
                true
            }
            _ => false,
        });
        self.ids = self.fc.nodes.iter().enumerate().map(|(k, n)| (n.id.clone(), k)).collect();
    }
}

/// The shape and label after a node id, if any.
fn node_shape(c: &mut Cur) -> Result<Option<(NodeShape, String)>, ParseError> {
    for (open, close, shape) in OPENERS {
        if !c.starts_with(open) {
            continue;
        }
        let from = c.i + open.chars().count();
        let found = match shape {
            NodeShape::Parallelogram => slanted(c, from, NodeShape::Parallelogram, NodeShape::Trapezoid),
            NodeShape::ParallelogramAlt => slanted(c, from, NodeShape::TrapezoidAlt, NodeShape::ParallelogramAlt),
            _ => label_until(c, from, close).map(|(to, end)| (shape, to, end)),
        };
        // `[/x]` isn't a parallelogram: try the plain brackets.
        let Some((shape, to, end)) = found else { continue };
        let label = clean_label(&c.text(from, to));
        c.i = end;
        return Ok(Some((shape, label)));
    }
    if matches!(c.peek(), Some('[' | '(' | '{')) {
        return c.error("this node's brackets are not closed");
    }
    Ok(None)
}

/// `[/…/]`, `[/…\]`, `[\…\]`, `[\…/]`: the closer decides the shape (`slash` for `/]`).
fn slanted(c: &Cur, from: usize, slash: NodeShape, backslash: NodeShape) -> Option<(NodeShape, usize, usize)> {
    let a = label_until(c, from, "/]").map(|(to, end)| (slash, to, end));
    let b = label_until(c, from, "\\]").map(|(to, end)| (backslash, to, end));
    match (a, b) {
        (Some(x), Some(y)) => Some(if x.1 <= y.1 { x } else { y }),
        (x, y) => x.or(y),
    }
}

/// The label from `from` to `close`, skipping a quoted string: (label end, index after `close`).
fn label_until(c: &Cur, from: usize, close: &str) -> Option<(usize, usize)> {
    let mut k = from;
    while c.chars.get(k).is_some_and(|ch| ch.is_whitespace()) {
        k += 1;
    }
    let search_from = if c.chars.get(k) == Some(&'"') { c.find("\"", k + 1).map_or(k, |q| q + 1) } else { from };
    let to = c.find(close, search_from)?;
    Some((to, to + close.chars().count()))
}

/// An edge token at the cursor: `-->`, `---`, `-.->`, `==>`, `~~~`, `<-->`, `--o`, `--x`, with an
/// optional label `|text|` after it or written inside (`-- text -->`).
fn edge(c: &mut Cur) -> Result<EdgeSpec, ParseError> {
    let at = c.i;
    let mut start = EdgeEnd::None;
    match (c.peek(), c.peek_at(1)) {
        (Some('<'), Some('-' | '=' | '.')) => start = EdgeEnd::Arrow,
        (Some('o'), Some('-' | '=')) => start = EdgeEnd::Circle,
        (Some('x'), Some('-' | '=')) => start = EdgeEnd::Cross,
        _ => {}
    }
    if start != EdgeEnd::None {
        c.i += 1;
    }
    let mut body = run(c);
    if body.is_empty() {
        c.i = at;
        return match c.peek() {
            Some(ch) => c.error(format!("expected an edge such as `-->`, found `{ch}`")),
            None => c.error("expected an edge such as `-->`"),
        };
    }
    let mut end = end_mark(c);
    let mut label = String::new();
    let open_only = end == EdgeEnd::None && matches!(body.as_str(), "--" | "==" | "-.") && c.peek().is_some_and(char::is_whitespace);
    if open_only {
        let close = match body.as_str() {
            "--" => "--",
            "==" => "==",
            _ => ".-",
        };
        let mut from = c.i;
        while c.chars.get(from).is_some_and(|ch| ch.is_whitespace()) {
            from += 1;
        }
        if c.chars.get(from) == Some(&'"') {
            from = c.find("\"", from + 1).map_or(from, |q| q + 1);
        }
        let Some(j) = c.find(close, from) else { return c.error(format!("this edge's label has no closing `{close}`")) };
        label = clean_label(&c.text(c.i, j));
        c.i = j;
        body = run(c);
        end = end_mark(c);
    }
    let (stroke, length) = classify(&body, end != EdgeEnd::None || start != EdgeEnd::None).ok_or(ParseError {
        line: c.line,
        column: c.col0 + at + 1,
        message: format!("`{body}` is not an edge: use `-->`, `---`, `-.->`, `==>` or `~~~`"),
    })?;
    c.skip_ws();
    if c.peek() == Some('|') {
        let Some(j) = c.find("|", c.i + 1) else { return c.error("this edge label has no closing `|`") };
        label = clean_label(&c.text(c.i + 1, j));
        c.i = j + 1;
    }
    Ok(EdgeSpec { stroke, start, end, length, label })
}

/// A run of edge body characters.
fn run(c: &mut Cur) -> String {
    let from = c.i;
    while matches!(c.peek(), Some('-' | '=' | '.' | '~')) {
        c.i += 1;
    }
    c.text(from, c.i)
}

/// `>`, or `o` / `x` not followed by more of an id.
fn end_mark(c: &mut Cur) -> EdgeEnd {
    let mark = match c.peek() {
        Some('>') => EdgeEnd::Arrow,
        Some('o') if !c.peek_at(1).is_some_and(is_id_char) => EdgeEnd::Circle,
        Some('x') if !c.peek_at(1).is_some_and(is_id_char) => EdgeEnd::Cross,
        _ => return EdgeEnd::None,
    };
    c.i += 1;
    mark
}

/// The stroke and length of an edge body (`--`, `---`, `-.-`, `==`…), if it is one.
fn classify(body: &str, has_mark: bool) -> Option<(EdgeStroke, u32)> {
    let n = body.chars().count() as u32;
    let len = |extra: u32| n.saturating_sub(extra).clamp(1, MAX_LENGTH);
    let need = if has_mark { 2 } else { 3 };
    if body.chars().all(|c| c == '-') {
        return (n >= need).then(|| (EdgeStroke::Normal, len(need - 1)));
    }
    if body.chars().all(|c| c == '=') {
        return (n >= need).then(|| (EdgeStroke::Thick, len(need - 1)));
    }
    if body.chars().all(|c| c == '~') {
        return (n >= 3).then(|| (EdgeStroke::Invisible, len(2)));
    }
    // Dotted: `-.-`, `-..-`, `-.->` (the mark is separate), and `.-` closing a label.
    let inner = body.trim_start_matches('-').trim_end_matches('-');
    if !inner.is_empty() && inner.chars().all(|c| c == '.') && body.ends_with('-') {
        return Some((EdgeStroke::Dotted, (inner.chars().count() as u32).clamp(1, MAX_LENGTH)));
    }
    None
}

#[cfg(test)]
mod tests;
