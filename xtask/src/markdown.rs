use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};

use crate::text;

/// A node of a parsed Markdown document.
pub type Node<'a> = &'a AstNode<'a>;

/// One source line of a prose block with the text a reader sees on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProseLine {
    /// The line number in the source, counted from 1.
    pub number: usize,

    /// The visible text on the line.
    ///
    /// Code spans read as the word "code", and link destinations, images and inline HTML are left
    /// out.
    pub text: String,
}

/// What a prose block is in the document, which decides the rules that apply to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A paragraph, on its own or inside a list item.
    Paragraph,

    /// A heading of any level.
    Heading,

    /// One cell of a table.
    TableCell,
}

/// How a paragraph begins, which decides whether it reads as a bold run-in label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The paragraph does not open with bold text.
    Plain,

    /// The paragraph opens with bold text that does not end in a colon or a full stop.
    Bold,

    /// The paragraph opens with bold text that ends in a colon or a full stop, as a label does.
    BoldLabel,
}

/// A piece of text that a reader sees as one unit, such as a paragraph, a heading or a table cell.
#[derive(Clone, Debug)]
pub struct ProseBlock {
    /// What the block is in the document.
    pub role: Role,

    /// The visible text, one entry for each source line the block spans.
    pub lines: Vec<ProseLine>,

    /// How the block begins. Only a paragraph opens with anything other than plain text.
    pub opening: Opening,

    /// Whether the block is the first paragraph of a list item.
    pub opens_list_item: bool,

    /// The first line of the list item that holds this block's list, when the list is nested.
    ///
    /// A `DocC` parameter entry is a nested item under `- Parameters:`, which this identifies.
    pub outer_list_item_text: Option<String>,

    /// Whether the block is the last block of the document, where Git looks for trailers.
    pub ends_document: bool,
}

/// Parses Markdown as GitHub Flavored Markdown with tables, strikethrough and task lists, and
/// without smart punctuation, so the checks see the characters the author typed.
///
/// When `allows_front_matter` is true, a YAML block between two `---` lines at the start is front
/// matter. Its lines stay in place as blank lines so that line numbers still match.
pub fn parse<'a>(arena: &'a Arena<'a>, text: &str, allows_front_matter: bool) -> Node<'a> {
    let mut lines = text::lines(text);
    if allows_front_matter
        && lines.first().is_some_and(|line| line == "---")
        && let Some(end) = lines.iter().skip(1).position(|line| line == "---")
    {
        for line in &mut lines[..=end + 1] {
            line.clear();
        }
    }
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    parse_document(arena, &lines.join("\n"), &options)
}

/// Returns the paragraphs, headings and table cells of a document in reading order.
///
/// Code blocks, HTML blocks and block quotes are left out. A block quote holds someone else's
/// words, so the prose rules do not apply to it.
pub fn prose_blocks(document: Node<'_>) -> Vec<ProseBlock> {
    let mut blocks = Vec::new();
    let children: Vec<_> = document.children().collect();
    for (index, child) in children.iter().enumerate() {
        let context = Context {
            ends_document: index + 1 == children.len(),
            ..Context::default()
        };
        visit(child, &context, &mut blocks);
    }
    blocks
}

/// Returns the words a reader sees in a document's prose, code spans included, not counting code
/// blocks, pictures, table markup, link destinations and HTML.
pub fn word_count(node: Node<'_>) -> usize {
    match &node.data.borrow().value {
        NodeValue::CodeBlock(_)
        | NodeValue::HtmlBlock(_)
        | NodeValue::Image(_)
        | NodeValue::HtmlInline(_) => 0,
        NodeValue::Text(text) => text::word_count(text),
        NodeValue::Code(code) => text::word_count(&code.literal),
        _ => node.children().map(word_count).sum(),
    }
}

/// Returns the visible text of an inline container, one entry for each source line.
pub fn visible_lines(node: Node<'_>) -> Vec<ProseLine> {
    let mut lines = Vec::new();
    collect(node, line(node), &mut lines);
    lines
}

/// Returns the text of an inline node and its children with the Markdown markup removed.
///
/// A code span keeps its backticks, a strikethrough keeps one tilde on each side, a soft break
/// reads as a space and inline HTML stays as written.
pub fn plain_text(node: Node<'_>) -> String {
    match &node.data.borrow().value {
        NodeValue::Text(text) => text.to_string(),
        NodeValue::Code(code) => format!("`{}`", code.literal),
        NodeValue::SoftBreak => " ".to_owned(),
        NodeValue::LineBreak => "\n".to_owned(),
        NodeValue::HtmlInline(html) => html.clone(),
        NodeValue::Strikethrough(_) => format!("~{}~", children_plain_text(node)),
        _ => children_plain_text(node),
    }
}

/// Returns the line a node starts on, counted from 1, or 1 when the parser gave it no position.
pub fn line(node: Node<'_>) -> usize {
    start_line(node).unwrap_or(1)
}

/// Returns whether a node is a paragraph.
pub fn is_paragraph(node: Node<'_>) -> bool {
    matches!(node.data.borrow().value, NodeValue::Paragraph)
}

/// Returns whether a node is bold text.
pub fn is_strong(node: Node<'_>) -> bool {
    matches!(node.data.borrow().value, NodeValue::Strong(_))
}

fn children_plain_text(node: Node<'_>) -> String {
    node.children().map(plain_text).collect()
}

fn start_line(node: Node<'_>) -> Option<usize> {
    let line = node.data.borrow().sourcepos.start.line;
    (line > 0).then_some(line)
}

#[derive(Clone, Default)]
struct Context {
    ends_document: bool,
    opens_list_item: bool,
    outer_list_item_text: Option<String>,
}

impl Context {
    fn inside(outer_list_item_text: Option<String>) -> Self {
        Self {
            outer_list_item_text,
            ..Self::default()
        }
    }
}

fn visit(node: Node<'_>, context: &Context, blocks: &mut Vec<ProseBlock>) {
    let role = match &node.data.borrow().value {
        NodeValue::BlockQuote
        | NodeValue::CodeBlock(_)
        | NodeValue::HtmlBlock(_)
        | NodeValue::ThematicBreak(_) => return,
        NodeValue::Paragraph => Role::Paragraph,
        NodeValue::Heading(_) => Role::Heading,
        NodeValue::TableCell => Role::TableCell,
        NodeValue::Item(_) | NodeValue::TaskItem(_) => {
            visit_list_item(node, context, blocks);
            return;
        }
        _ => {
            for child in node.children() {
                visit(
                    child,
                    &Context::inside(context.outer_list_item_text.clone()),
                    blocks,
                );
            }
            return;
        }
    };
    let mut block = ProseBlock {
        role,
        lines: visible_lines(node),
        opening: Opening::Plain,
        opens_list_item: false,
        outer_list_item_text: None,
        ends_document: false,
    };
    if role == Role::Paragraph {
        block.opening = opening(node);
        block.opens_list_item = context.opens_list_item;
        block
            .outer_list_item_text
            .clone_from(&context.outer_list_item_text);
        block.ends_document = context.ends_document;
    }
    if !block.lines.is_empty() {
        blocks.push(block);
    }
}

fn visit_list_item(item: Node<'_>, context: &Context, blocks: &mut Vec<ProseBlock>) {
    let opening = item
        .first_child()
        .filter(|child| is_paragraph(child))
        .and_then(|paragraph| visible_lines(paragraph).into_iter().next())
        .map(|line| line.text);
    for (index, child) in item.children().enumerate() {
        let inner = if index == 0 && is_paragraph(child) {
            Context {
                opens_list_item: true,
                ..Context::inside(context.outer_list_item_text.clone())
            }
        } else {
            Context::inside(opening.clone())
        };
        visit(child, &inner, blocks);
    }
}

fn opening(paragraph: Node<'_>) -> Opening {
    let Some(strong) = paragraph.first_child().filter(|child| is_strong(child)) else {
        return Opening::Plain;
    };
    let label = plain_text(strong);
    let label = text::trimming_trailing_whitespace(&label);
    let ends_like_a_label =
        text::ends_with_character(label, ":") || text::ends_with_character(label, ".");
    let is_followed_like_a_label = strong.next_sibling().is_some_and(|next| {
        matches!(&next.data.borrow().value, NodeValue::Text(text)
            if text::starts_with_character(text, ":") || text::starts_with_character(text, "."))
    });
    if ends_like_a_label || is_followed_like_a_label {
        Opening::BoldLabel
    } else {
        Opening::Bold
    }
}

fn collect(node: Node<'_>, fallback: usize, lines: &mut Vec<ProseLine>) {
    match &node.data.borrow().value {
        NodeValue::Text(text) => append(lines, text, start_line(node), fallback),
        NodeValue::Code(_) => append(lines, "code", start_line(node), fallback),
        NodeValue::Image(_)
        | NodeValue::HtmlInline(_)
        | NodeValue::SoftBreak
        | NodeValue::LineBreak => {}
        _ => {
            for child in node.children() {
                collect(child, fallback, lines);
            }
        }
    }
}

fn append(lines: &mut Vec<ProseLine>, text: &str, line: Option<usize>, fallback: usize) {
    let number = line
        .or_else(|| lines.last().map(|last| last.number))
        .unwrap_or(fallback);
    if let Some(last) = lines.last_mut()
        && last.number >= number
    {
        last.text.push_str(text);
    } else {
        lines.push(ProseLine {
            number,
            text: text.to_owned(),
        });
    }
}
