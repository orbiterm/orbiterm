//! ORBITERM: HTML that opens in one block and closes in a later one, with Markdown between, as a browser reads it:
//! `<details>`, and a `<div>` in the middle of the page. (A `<p>` ends where the next block begins.)
use markdown::mdast::Node;

use super::html;
use crate::text::{
    node::{BlockNode, NodeContext},
    page::{CENTER, DETAILS, RIGHT},
};

const HOLDERS: [&str; 3] = ["details", "div", "center"];

/// How many of these elements the HTML opens more than it closes.
fn left_open(html: &str) -> i32 {
    let mut depth = 0;
    for (at, _) in html.match_indices('<') {
        let rest = &html[at + 1..];
        let (closes, rest) = rest.strip_prefix('/').map_or((false, rest), |rest| (true, rest));
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        if HOLDERS.iter().any(|name| rest[..end].eq_ignore_ascii_case(name)) {
            depth += if closes { -1 } else { 1 };
        }
    }
    depth
}

/// Puts `held` into the surface the HTML before it ended in.
fn put(blocks: &mut Vec<BlockNode>, name: &str, held: Vec<BlockNode>) {
    match blocks.last_mut() {
        Some(BlockNode::Surface { children, name: found, .. }) if found != name || innermost(children) == Some(name) => put(children, name, held),
        Some(BlockNode::Surface { children, .. }) => children.extend(held),
        Some(BlockNode::Root { children, .. }) => put(children, name, held),
        _ => blocks.extend(held),
    }
}

/// The blocks of a text, those between an open element and its end put into it.
pub(super) fn gather(nodes: Vec<Node>, cx: &mut NodeContext, mut one: impl FnMut(Node, &mut NodeContext) -> BlockNode) -> Vec<BlockNode> {
    let raw = cx.markdown_extensions.renders_raw_html();
    let mut blocks = vec![];
    let mut nodes = nodes.into_iter();
    while let Some(node) = nodes.next() {
        let mut open = match &node {
            Node::Html(html) if raw => left_open(&html.value),
            _ => 0,
        };
        let holder = match &node {
            Node::Html(html) if open > 0 => holder(&html.value),
            _ => None,
        };
        let mut block = one(node, cx);
        if let Some(name) = holder {
            let mut held = vec![];
            while open > 0
                && let Some(node) = nodes.next()
            {
                if let Node::Html(html) = &node {
                    open += left_open(&html.value);
                }
                held.push(one(node, cx));
            }
            block = hold(block, name, held);
        }
        blocks.push(block);
    }
    blocks
}

/// The surface an open element makes, if it makes one.
fn holder(html: &str) -> Option<&'static str> {
    let lower = html.to_ascii_lowercase();
    if lower.contains("<details") {
        return Some(DETAILS);
    }
    let aligned = |side: &str| lower.contains(&format!("align=\"{side}\"")) || lower.contains(&format!("align='{side}'")) || lower.contains(&format!("align={side}"));
    if lower.contains("<center") || aligned("center") {
        Some(CENTER)
    } else {
        aligned("right").then_some(RIGHT)
    }
}

/// `held` put after what the opening HTML itself held.
fn hold(block: BlockNode, name: &'static str, held: Vec<BlockNode>) -> BlockNode {
    let span = block.span();
    let mut blocks = vec![block];
    if innermost(&blocks) == Some(name) {
        put(&mut blocks, name, held);
        return BlockNode::Root { children: blocks, span };
    }
    blocks.extend(held);
    BlockNode::Surface { name: name.into(), children: blocks, span }
}

fn innermost(blocks: &[BlockNode]) -> Option<&str> {
    match blocks.last()? {
        BlockNode::Surface { name, children, .. } => innermost(children).or(Some(name.as_ref())),
        BlockNode::Root { children, .. } => innermost(children),
        _ => None,
    }
}

/// The surface of an HTML element's `align`, or none.
pub(super) fn aligned(align: Option<String>) -> Option<&'static str> {
    match align?.to_ascii_lowercase().as_str() {
        "center" | "middle" => Some(CENTER),
        "right" => Some(RIGHT),
        _ => None,
    }
}

/// `block` in the surface its element asks for.
pub(super) fn placed(block: BlockNode, name: Option<&'static str>) -> BlockNode {
    match name {
        Some(name) => BlockNode::Surface { name: name.into(), children: vec![block], span: None },
        None => block,
    }
}
