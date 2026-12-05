//! Mermaid diagrams for DeckCraft: parse Mermaid's text syntax and lay the diagram out.
//!
//! This crate knows nothing about slides. [`parse`] reads a flowchart (`flowchart TD` / `graph LR`)
//! into a [`Flowchart`]: nodes with their shapes and labels, edges, subgraphs and styles.
//! [`layout`] places it with a layered (Sugiyama-style) layout: nodes in ranks along the flow,
//! ordered across it to reduce crossings, edges routed through the ranks they span. The engine
//! turns the result into native shapes and connectors, so a diagram stays editable.
//!
//! Input is hostile: sizes are capped, nothing recurses on input depth unbounded, and every
//! failure is a [`ParseError`] or [`LayoutError`] with a message a person can act on.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod layout;
mod parse;

pub use layout::{ClusterBox, EdgeRoute, Layout, LayoutError, LayoutOptions, NodeBox, approx_text_size, layout};
pub use parse::{
    Direction, Edge, EdgeEnd, EdgeStroke, Flowchart, MAX_EDGES, MAX_NODES, MAX_SOURCE, Node, NodeShape, ParseError, Rgb, Style, Subgraph, parse,
};
