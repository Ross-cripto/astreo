//! What each piece of code is, for its colour, and what each line is inside of.
//!
//! A file is read whole, with tree-sitter, so a text or a comment of many lines is right from the
//! first to the last. Only the lines that are asked for are coloured.

mod languages;
mod names;

use std::{
	collections::HashMap,
	ops::{ControlFlow, Range},
	sync::Arc,
	time::{Duration, Instant},
};

use tree_sitter::{
	InputEdit, Node, ParseOptions, Parser, Point, QueryCursor, QueryCursorOptions,
	StreamingIterator, Tree,
};

use crate::{CodeText, Span, Token};
use languages::{Id, Language};
pub(crate) use names::names;
pub use names::{NameKind, Named};

/// Above this, code is shown without colours.
const LARGEST: usize = 4 * 1024 * 1024;
/// A line longer than this was written by a program, and nobody reads its colours.
const LONGEST_LINE: usize = 20_000;
/// Some texts make a grammar take forever. Those stay without colours.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How deep code of other languages can be inside code. A page has styles, and that is all.
const DEEPEST: usize = 3;

/// A text that was read as code.
pub(crate) struct Syntax {
	language: &'static Language,
	tree: Tree,
}

/// A piece of a text, in bytes, and what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
	pub(crate) start: usize,
	pub(crate) end: usize,
	pub(crate) token: Token,
}

/// Colours code that is not in a file of the project, such as what an agent writes in a
/// conversation. `kind` is the name of its language, as in a Markdown block, or the path of a file.
pub fn color(kind: &str, text: &str) -> Vec<CodeText> {
	let id = Id::named(kind).or_else(|| Id::of_file(kind, text));
	let syntax = id.and_then(|id| Syntax::new(id, text, None));
	let pieces = syntax.map_or_else(Vec::new, |syntax| syntax.pieces(text, 0..text.len()));
	let mut pieces = Pieces::new(&pieces);
	let mut start = 0;
	text.split_inclusive('\n')
		.map(|line| {
			let code = pieces.line(text, start..start + line_without_end(line).len());
			start += line.len();
			code
		})
		.collect()
}

/// A line without what ends it, which both sides of a change may write in a different way.
pub(crate) fn line_without_end(line: &str) -> &str {
	let line = line.strip_suffix('\n').unwrap_or(line);
	line.strip_suffix('\r').unwrap_or(line)
}

/// Gives the pieces of a text line by line. The lines are asked for in order.
pub(crate) struct Pieces<'a> {
	rest: &'a [Piece],
}

impl<'a> Pieces<'a> {
	pub(crate) fn new(pieces: &'a [Piece]) -> Self {
		Self { rest: pieces }
	}

	/// How many pieces no line has gone past.
	pub(crate) fn left(&self) -> usize {
		self.rest.len()
	}

	pub(crate) fn line(&mut self, text: &str, line: Range<usize>) -> CodeText {
		let past = self.rest.partition_point(|piece| piece.end <= line.start);
		self.rest = &self.rest[past..];
		let spans = self
			.rest
			.iter()
			.take_while(|piece| piece.start < line.end)
			.map(|piece| Span {
				start: (piece.start.max(line.start) - line.start) as u32,
				end: (piece.end.min(line.end) - line.start) as u32,
				token: piece.token,
			})
			.collect();
		CodeText {
			text: Arc::from(&text[line]),
			spans,
		}
	}
}

impl Syntax {
	/// Reads the text of a file. `before` is a text much like it, already read, which makes it
	/// faster.
	pub(crate) fn of_file(path: &str, text: &str, before: Option<(&Self, &str)>) -> Option<Self> {
		if text.len() > LARGEST || text.split('\n').any(|line| line.len() > LONGEST_LINE) {
			return None;
		}
		Self::new(Id::of_file(path, text)?, text, before)
	}

	fn new(id: Id, text: &str, before: Option<(&Self, &str)>) -> Option<Self> {
		let language = id.language();
		let old = before
			.filter(|(syntax, _)| std::ptr::eq(syntax.language, language))
			.map(|(syntax, before)| {
				let mut tree = syntax.tree.clone();
				tree.edit(&edit(before, text));
				tree
			});
		let mut parser = Parser::new();
		parser.set_language(&language.grammar).ok()?;
		let end = Instant::now() + PATIENCE;
		let mut in_time = |_: &tree_sitter::ParseState| out_of_time(end);
		let tree = parser.parse_with_options(
			&mut |at, _| &text.as_bytes()[at.min(text.len())..],
			old.as_ref(),
			Some(ParseOptions::new().progress_callback(&mut in_time)),
		)?;
		Some(Self { language, tree })
	}

	/// What the pieces of some bytes of the text are, in order. Plain text has none.
	pub(crate) fn pieces(&self, text: &str, range: Range<usize>) -> Vec<Piece> {
		let mut painter = Painter {
			out: Vec::new(),
			end: Instant::now() + PATIENCE,
		};
		painter.paint(self, text, 0, range, None, 0);
		painter.out
	}

	/// The function, or whatever has a name, that a place of the text is inside of. It has to start
	/// before the line of that place.
	pub(crate) fn inside(&self, text: &str, line: Range<usize>) -> Option<String> {
		let blank = text[line.clone()].len() - text[line.clone()].trim_start().len();
		let at = line.start + blank;
		let mut node = self.tree.root_node().descendant_for_byte_range(at, at)?;
		if let Some(id) = self.language.inner(node, text) {
			let part = node.byte_range();
			let (start, end) = (line.start.max(part.start), line.end.min(part.end));
			if start > part.start && start <= end {
				let inner = Self::new(id, &text[part.clone()], None)?;
				let found = inner.inside(&text[part.clone()], start - part.start..end - part.start);
				if found.is_some() {
					return found;
				}
			}
		}
		loop {
			if self.language.blocks.get(node.kind_id() as usize) == Some(&true)
				&& node.start_byte() < line.start
				&& let Some(name) = block_name(node, text)
			{
				return Some(name);
			}
			node = node.parent()?;
			node.parent()?;
		}
	}
}

fn out_of_time(end: Instant) -> ControlFlow<()> {
	if Instant::now() > end {
		ControlFlow::Break(())
	} else {
		ControlFlow::Continue(())
	}
}

/// What makes one text the other, as one piece: all from the first to the last difference.
fn edit(old: &str, new: &str) -> InputEdit {
	let same = |(a, b): &(u8, u8)| a == b;
	let mut start = old.bytes().zip(new.bytes()).take_while(same).count();
	while !(old.is_char_boundary(start) && new.is_char_boundary(start)) {
		start -= 1;
	}
	let (old_rest, new_rest) = (&old[start..], &new[start..]);
	let ends = old_rest.bytes().rev().zip(new_rest.bytes().rev());
	let mut end = ends.take_while(same).count();
	while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
		end -= 1;
	}
	let (old_end, new_end) = (old.len() - end, new.len() - end);
	InputEdit {
		start_byte: start,
		old_end_byte: old_end,
		new_end_byte: new_end,
		start_position: point(old, start),
		old_end_position: point(old, old_end),
		new_end_position: point(new, new_end),
	}
}

fn point(text: &str, at: usize) -> Point {
	let before = &text.as_bytes()[..at];
	let row = before.iter().filter(|byte| **byte == b'\n').count();
	let line = before.iter().rposition(|byte| *byte == b'\n');
	Point::new(row, at - line.map_or(0, |at| at + 1))
}

/// The words that say what a block is. The others before its name, such as `async`, do not.
const BLOCK_WORDS: &[&str] = &[
	"class",
	"const",
	"def",
	"enum",
	"extension",
	"fn",
	"fun",
	"func",
	"function",
	"interface",
	"let",
	"mod",
	"module",
	"namespace",
	"object",
	"protocol",
	"record",
	"struct",
	"trait",
	"type",
	"union",
	"var",
];
const LONGEST_NAME: usize = 60;

/// What a block is called, as the code says it: `function Receta`, `impl Engine`, `.receta > h1`.
fn block_name(node: Node, text: &str) -> Option<String> {
	let of = |node: Node| text.get(node.byte_range());
	let kind = node.kind();
	if kind == "call_expression" {
		return call_name(node, text);
	}
	if matches!(kind, "pair" | "block_mapping_pair") && node.child_by_field_name("key").is_some() {
		let key = of(node.child_by_field_name("key")?)?;
		return short(key.trim_matches(['"', '\'']));
	}
	if kind == "section" {
		let heading = node.named_child(0)?;
		return short(of(heading)?.lines().next()?.trim_matches(['#', ' ']));
	}
	let Some(name) = name_node(node) else {
		let ends: &[char] = match kind {
			"impl_item"
			| "keyframes_statement"
			| "media_statement"
			| "rule_set"
			| "supports_statement" => &['{'],
			"table" | "table_array_element" => &['\n'],
			_ => &['{', '\n', '(', '='],
		};
		let head = of(node)?.split(ends).next()?;
		return short(head.split("\nwhere").next()?.split(" where ").next()?);
	};
	let name_text = of(name)?;
	let word = if kind == "variable_declarator" {
		node.parent()
			.and_then(|parent| parent.child(0))
			.and_then(of)
			.filter(|word| BLOCK_WORDS.contains(word))
	} else {
		let mut cursor = node.walk();
		node.children(&mut cursor)
			.take_while(|child| child.start_byte() < name.start_byte())
			.filter(|child| !child.is_named())
			.filter_map(of)
			.filter(|word| BLOCK_WORDS.contains(word))
			.last()
	};
	match word {
		Some(word) => short(&format!("{word} {name_text}")),
		None => short(name_text),
	}
}

/// The name of a definition. In C it is at the end of what says how to use it.
fn name_node(node: Node) -> Option<Node> {
	let mut node = node;
	loop {
		if let Some(name) = node.child_by_field_name("name")
			&& node.kind() != "qualified_identifier"
		{
			return Some(name);
		}
		match node.child_by_field_name("declarator") {
			Some(declarator) => node = declarator,
			None if matches!(
				node.kind(),
				"identifier" | "field_identifier" | "qualified_identifier" | "destructor_name"
			) =>
			{
				return Some(node);
			}
			None => return None,
		}
	}
}

/// A test, such as `describe("Receta")`: a call with a text and a function.
fn call_name(node: Node, text: &str) -> Option<String> {
	let arguments = node.child_by_field_name("arguments")?;
	let title = arguments.named_child(0)?;
	let mut cursor = arguments.walk();
	let function = arguments.named_children(&mut cursor).last()?;
	if !matches!(title.kind(), "string" | "template_string")
		|| !matches!(function.kind(), "arrow_function" | "function_expression")
	{
		return None;
	}
	let called = text.get(node.child_by_field_name("function")?.byte_range())?;
	let title = text.get(title.byte_range())?;
	short(&format!("{called}({title})"))
}

fn short(name: &str) -> Option<String> {
	let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
	if name.is_empty() {
		return None;
	}
	if name.chars().count() <= LONGEST_NAME {
		return Some(name);
	}
	let cut: String = name.chars().take(LONGEST_NAME - 1).collect();
	Some(format!("{}…", cut.trim_end()))
}

struct Painter {
	out: Vec<Piece>,
	end: Instant,
}

impl Painter {
	/// Adds the pieces of `range`, in bytes of `text`, which is a part of a longer text that starts at
	/// `offset`. What nothing says anything about is `base`.
	fn paint(
		&mut self,
		syntax: &Syntax,
		text: &str,
		offset: usize,
		range: Range<usize>,
		base: Option<Token>,
		depth: usize,
	) {
		let language = syntax.language;
		let marks = self.marks(syntax, text, range.clone());
		let mut cursor = syntax.tree.walk();
		// What each open node is. A loop and not a function that calls itself, because a file can
		// have more brackets inside brackets than calls fit in a thread.
		let mut looks = Vec::new();
		let mut at = range.start;
		loop {
			let node = cursor.node();
			let outside = looks.last().copied().unwrap_or(base);
			let (start, end) = (node.start_byte(), node.end_byte());
			let visible = end > range.start && start < range.end;
			if visible {
				self.fill(offset, &mut at, start.min(range.end), outside);
				let look = match marks.get(&node.id()) {
					Some(token) => *token,
					// What the grammar could not read is a kind of its own, out of the list.
					None => outside.or(language
						.signs
						.get(node.kind_id() as usize)
						.copied()
						.flatten()),
				};
				let inner = (depth < DEEPEST)
					.then(|| language.inner(node, text))
					.flatten()
					.and_then(|id| Syntax::new(id, &text[start..end], None));
				if let Some(inner) = inner {
					let part = at.max(start) - start..end.min(range.end) - start;
					self.paint(
						&inner,
						&text[start..end],
						offset + start,
						part,
						look,
						depth + 1,
					);
					at = at.max(end.min(range.end));
				} else if cursor.goto_first_child_for_byte(range.start).is_some() {
					looks.push(look);
					continue;
				} else {
					self.fill(offset, &mut at, end.min(range.end), look);
				}
			}
			loop {
				if start < range.end && cursor.goto_next_sibling() {
					break;
				}
				let Some(parent) = looks.pop() else {
					self.fill(offset, &mut at, range.end, base);
					return;
				};
				cursor.goto_parent();
				let end = cursor.node().end_byte().min(range.end);
				self.fill(offset, &mut at, end, parent);
			}
		}
	}

	/// What the query says of each node. The last pattern about a node is the one that counts.
	fn marks(
		&self,
		syntax: &Syntax,
		text: &str,
		range: Range<usize>,
	) -> HashMap<usize, Option<Token>> {
		let language = syntax.language;
		let mut found: HashMap<usize, (usize, Option<Token>)> = HashMap::new();
		let mut cursor = QueryCursor::new();
		cursor.set_match_limit(4096);
		cursor.set_byte_range(range);
		let mut in_time = |_: &tree_sitter::QueryCursorState| out_of_time(self.end);
		let mut matches = cursor.matches_with_options(
			&language.query,
			syntax.tree.root_node(),
			text.as_bytes(),
			QueryCursorOptions::new().progress_callback(&mut in_time),
		);
		while let Some(matched) = matches.next() {
			for capture in matched.captures() {
				let known = found.entry(capture.node.id()).or_default();
				if known.0 <= matched.pattern_index + 1 {
					let token = language.marks[capture.index as usize]
						.token(text.get(capture.node.byte_range()).unwrap_or_default());
					*known = (matched.pattern_index + 1, token);
				}
			}
		}
		found
			.into_iter()
			.map(|(node, (_, token))| (node, token))
			.collect()
	}

	fn fill(&mut self, offset: usize, at: &mut usize, end: usize, token: Option<Token>) {
		if end <= *at {
			return;
		}
		let (start, end) = (offset + *at, offset + end);
		*at = end - offset;
		let Some(token) = token else {
			return;
		};
		if let Some(last) = self.out.last_mut()
			&& last.end == start
			&& last.token == token
		{
			last.end = end;
		} else {
			self.out.push(Piece { start, end, token });
		}
	}
}

#[cfg(test)]
mod tests;
