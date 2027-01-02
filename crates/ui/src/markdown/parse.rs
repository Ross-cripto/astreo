//! From Markdown to the rows that are painted.
//!
//! The document is a flat list: a row is a paragraph, a heading, some lines of code, a row of a
//! table or a rule, and what it hangs from (lists, quotes) is only how far in it starts. Nothing
//! here is recursive and every row is short, so no text can be deep or long enough to hurt.
//!
//! Text arrives a little at a time. The top-level blocks that can no longer change are kept, and
//! only what follows them is parsed again.

use std::{borrow::Cow, ops::Range, sync::Arc};

use gpui::SharedString;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::links::{self, Target};
use crate::spell::is_odd;

/// A longer piece of text is painted as several rows.
const ROW_BYTES: usize = 2000;
const CODE_ROW_LINES: usize = 32;
const MAX_ROWS: usize = 20_000;
const MAX_BYTES: usize = 2 << 20;
/// A wider table is shown as it was written.
const MAX_COLUMNS: usize = 12;
/// Lists and quotes deeper than this stop moving to the right.
const MAX_DEPTH: usize = 8;
/// A line that opens more lists and quotes than this keeps the rest as text.
const MAX_MARKERS: usize = 32;

const QUOTE_STEP: u16 = 14;
const BULLET_STEP: u16 = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Style {
	pub bold: bool,
	pub italic: bool,
	pub strike: bool,
	pub code: bool,
	/// Which of the row's links it is part of.
	pub link: Option<u16>,
}

/// A stretch of a row's text with one style. Runs cover the whole text, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Run {
	pub len: usize,
	pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Marker {
	Bullet,
	Number(u64),
	Task(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
	Text,
	Heading(u8),
	/// Some lines of the block of code `code`, starting at byte `start` of it.
	Code {
		code: usize,
		start: usize,
		first: bool,
		last: bool,
	},
	/// A row of a table. Its cells are in the text, with a tab between them.
	Cells {
		cells: Vec<Range<usize>>,
		aligns: Arc<[Alignment]>,
		head: bool,
	},
	Rule,
}

/// How a row follows the one before when both are copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Join {
	Paragraph,
	Line,
	Glued,
}

impl Join {
	pub fn text(self) -> &'static str {
		match self {
			Self::Paragraph => "\n\n",
			Self::Line => "\n",
			Self::Glued => "",
		}
	}
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
	pub text: SharedString,
	pub runs: Vec<Run>,
	pub links: Vec<Target>,
	pub kind: Kind,
	/// Where its content starts, in pixels from the left.
	pub x: u16,
	/// Where the line of each quote around it goes.
	pub quotes: Vec<u16>,
	/// The mark of the list item it starts, and how far left of the content it hangs.
	pub marker: Option<(Marker, u16)>,
	/// How many lists it is inside.
	pub depth: u8,
	pub join: Join,
}

impl Row {
	/// What goes before its text when it is copied.
	pub fn prefix(&self) -> String {
		if matches!(self.kind, Kind::Code { .. }) || self.join == Join::Glued {
			return String::new();
		}
		let mut prefix = "> ".repeat(self.quotes.len());
		prefix.push_str(&"  ".repeat(usize::from(self.depth.saturating_sub(1))));
		match self.marker.map(|(marker, _)| marker) {
			Some(Marker::Bullet) => prefix.push_str("- "),
			Some(Marker::Number(number)) => prefix.push_str(&format!("{number}. ")),
			Some(Marker::Task(done)) => prefix.push_str(if done { "- [x] " } else { "- [ ] " }),
			None => prefix.push_str(&"  ".repeat(usize::from(self.depth > 0))),
		}
		prefix
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Code {
	pub language: SharedString,
	pub text: Arc<str>,
	/// Its closing fence has arrived, or it had none to wait for.
	pub closed: bool,
	/// Its first row and the one after its last.
	pub rows: Range<usize>,
}

#[derive(Default)]
pub(crate) struct Document {
	source: String,
	pub rows: Vec<Arc<Row>>,
	pub codes: Vec<Code>,
	/// What will not change: bytes of the source, and the rows and codes made from them.
	settled: (usize, usize, usize),
}

impl Document {
	/// Takes the whole text as it is now. Returns the first row that may differ from before.
	pub fn set(&mut self, text: &str) -> usize {
		let mut end = text.len().min(MAX_BYTES);
		while !text.is_char_boundary(end) {
			end -= 1;
		}
		let text = &text[..end];
		if text == self.source {
			return self.rows.len();
		}
		if !text.starts_with(&self.source) {
			self.settled = (0, 0, 0);
		}
		self.source.clear();
		self.source.push_str(text);
		self.parse()
	}

	pub fn source(&self) -> &str {
		&self.source
	}

	fn parse(&mut self) -> usize {
		let (bytes, rows, codes) = self.settled;
		let tail = tame(without_underline(&self.source[bytes..]));
		let mut old: Vec<Arc<Row>> = self.rows.split_off(rows);
		self.codes.truncate(codes);
		let mut builder = Builder {
			rows: std::mem::take(&mut self.rows),
			codes: std::mem::take(&mut self.codes),
			source: &tail,
			..Builder::default()
		};
		let starts = builder.run();
		self.rows = builder.rows;
		self.codes = builder.codes;

		// Rows that came out the same are the same, so what was measured of them stays.
		let mut first = None;
		for (index, (new, old)) in self.rows[rows..].iter_mut().zip(&mut old).enumerate() {
			if **new == **old {
				new.clone_from(old);
			} else if first.is_none() {
				first = Some(rows + index);
			}
		}
		let first = first.unwrap_or(rows + old.len().min(self.rows.len() - rows));

		// A block is over when the next one has a whole line: a half-written one may yet turn out
		// to belong to it, as the `2` of a list does.
		let next = starts.iter().rev().find_map(|start| {
			let line = tail[..start.byte].rfind('\n')? + 1;
			tail[line..].contains('\n').then_some((line, start))
		});
		if let Some((line, start)) = next {
			// Taming moves bytes but never lines.
			let lines = tail[..line].bytes().filter(|byte| *byte == b'\n').count();
			if let Some((end, _)) = self.source[bytes..].match_indices('\n').nth(lines - 1) {
				self.settled = (bytes + end + 1, start.rows, start.codes);
			}
		}
		first
	}
}

/// A `-` just begun under a paragraph is more likely the first item of a list than the line
/// that makes a heading of it, so it waits for what follows rather than make the text jump.
fn without_underline(text: &str) -> &str {
	let Some((before, last)) = text.rsplit_once('\n') else {
		return text;
	};
	let above = before.rsplit('\n').next().unwrap_or_default();
	if matches!(last.trim(), "-" | "--" | "=" | "==") && !above.trim().is_empty() {
		&text[..before.len() + 1]
	} else {
		text
	}
}

/// Keeps a line from opening thousands of lists and quotes, which would make every line after it
/// slow to read.
fn tame(text: &str) -> Cow<'_, str> {
	let mut out = String::new();
	let mut copied = 0;
	let mut at = 0;
	for line in text.split_inclusive('\n') {
		if let Some(cut) = too_deep(line) {
			out.push_str(&text[copied..at + cut]);
			out.push('\\');
			copied = at + cut;
		}
		at += line.len();
	}
	if copied == 0 {
		return Cow::Borrowed(text);
	}
	out.push_str(&text[copied..]);
	Cow::Owned(out)
}

/// Where the first marker over the limit is.
fn too_deep(line: &str) -> Option<usize> {
	let bytes = line.as_bytes();
	if bytes.len() <= MAX_MARKERS {
		return None;
	}
	let (mut at, mut markers) = (0, 0);
	let blank = |at: usize| matches!(bytes.get(at), None | Some(b' ' | b'\t' | b'\r' | b'\n'));
	loop {
		while matches!(bytes.get(at), Some(b' ' | b'\t')) {
			at += 1;
		}
		let (mark, next) = match bytes.get(at) {
			Some(b'>') => (at, at + 1),
			Some(b'-' | b'*' | b'+') if blank(at + 1) => (at, at + 1),
			Some(b'0'..=b'9') => {
				let digits = bytes[at..]
					.iter()
					.take_while(|b| b.is_ascii_digit())
					.count();
				let mark = at + digits;
				if digits > 9 || !matches!(bytes.get(mark), Some(b'.' | b')')) || !blank(mark + 1) {
					return None;
				}
				(mark, mark + 1)
			}
			_ => return None,
		};
		markers += 1;
		if markers > MAX_MARKERS {
			// A long rule is many markers and opens nothing.
			let rule = bytes[mark];
			let is_rule = matches!(rule, b'-' | b'*')
				&& line.trim_end().bytes().all(|b| b == rule || b == b' ');
			return (!is_rule).then_some(mark);
		}
		at = next;
	}
}

/// The text as it is safe to paint: what would reorder it or hide is written out.
/// Code has no use for the marks that some languages and emoji are written with.
fn visible(text: &str, code: bool) -> Cow<'_, str> {
	let odd = |c: char| {
		(c.is_control() && c != '\n' && c != '\t')
			|| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
			|| code && is_odd(c)
	};
	if !text.chars().any(odd) {
		return Cow::Borrowed(text);
	}
	let mut out = String::with_capacity(text.len());
	for c in text.chars() {
		match c {
			'\r' => {}
			c if odd(c) => out.push_str(&format!("‹U+{:04X}›", u32::from(c))),
			c => out.push(c),
		}
	}
	Cow::Owned(out)
}

/// Where a piece of at most [`ROW_BYTES`] ends: after a space or a line if there is one.
fn cut(text: &str) -> usize {
	if text.len() <= ROW_BYTES {
		return text.len();
	}
	let mut end = ROW_BYTES;
	while !text.is_char_boundary(end) {
		end -= 1;
	}
	match text[..end].rfind([' ', '\n']) {
		Some(space) if space > end / 2 => space + 1,
		_ => end,
	}
}

/// The links a piece of a block points to, numbered again from its first.
fn own_links(mut runs: Vec<Run>, links: &[Target]) -> (Vec<Run>, Vec<Target>) {
	let mut own: Vec<u16> = Vec::new();
	for run in &mut runs {
		if let Some(link) = run.style.link {
			// Runs of one link are together, so the last one seen is the only one to look at.
			if own.last() != Some(&link) {
				own.push(link);
			}
			run.style.link = Some((own.len() - 1) as u16);
		}
	}
	let links = own
		.iter()
		.map(|link| links[usize::from(*link)].clone())
		.collect();
	(runs, links)
}

/// Where a top-level block starts, and what there was before it.
struct Start {
	byte: usize,
	rows: usize,
	codes: usize,
}

struct List {
	next: Option<u64>,
	step: u16,
}

/// The text of a row while it is read.
#[derive(Default)]
struct Line {
	text: String,
	runs: Vec<Run>,
	links: Vec<Target>,
	heading: Option<u8>,
}

impl Line {
	fn push(&mut self, text: &str, style: Style) {
		if text.is_empty() {
			return;
		}
		self.text.push_str(text);
		match self.runs.last_mut() {
			Some(run) if run.style == style => run.len += text.len(),
			_ => self.runs.push(Run {
				len: text.len(),
				style,
			}),
		}
	}

	/// Makes links of the addresses written without markup.
	fn link_bare(&mut self) {
		if !self.text.contains(':') && !self.text.contains("#L") {
			return;
		}
		let found: Vec<_> = links::find(&self.text).collect();
		if found.is_empty() {
			return;
		}
		let mut runs = Vec::with_capacity(self.runs.len() + found.len() * 2);
		let mut found = found.into_iter().peekable();
		let mut at = 0;
		let mut open: Option<(Range<usize>, Option<u16>)> = None;
		for run in &self.runs {
			let end = at + run.len;
			while at < end {
				if open.as_ref().is_none_or(|(range, _)| range.end <= at) {
					open = None;
					if let Some((range, _)) = found.peek()
						&& range.start < end
					{
						let (range, target) = found.next().expect("just seen");
						// Text that already is a link keeps its own.
						let index = (self.links.len() < usize::from(u16::MAX)).then(|| {
							self.links.push(target);
							(self.links.len() - 1) as u16
						});
						open = Some((range, index));
					}
				}
				let (stop, link) = match &open {
					Some((range, link)) if range.start <= at => (range.end.min(end), *link),
					Some((range, _)) => (range.start.min(end), None),
					None => (end, None),
				};
				let mut style = run.style;
				style.link = style.link.or(link);
				runs.push(Run {
					len: stop - at,
					style,
				});
				at = stop;
			}
		}
		self.runs = runs;
	}

	/// Takes the first `len` bytes off, with their runs.
	fn split(runs: &mut std::collections::VecDeque<Run>, mut len: usize) -> Vec<Run> {
		let mut taken = Vec::new();
		while len > 0 {
			let Some(run) = runs.front_mut() else { break };
			if run.len <= len {
				len -= run.len;
				taken.extend(runs.pop_front());
			} else {
				taken.push(Run { len, ..*run });
				run.len -= len;
				len = 0;
			}
		}
		taken
	}
}

#[derive(Default)]
struct Table {
	aligns: Option<Arc<[Alignment]>>,
	cells: Vec<Range<usize>>,
	head: bool,
}

#[derive(Default)]
struct Builder<'a> {
	source: &'a str,
	rows: Vec<Arc<Row>>,
	codes: Vec<Code>,
	line: Option<Line>,
	lists: Vec<List>,
	/// The x of the line of each open quote, `None` past the limit.
	quotes: Vec<Option<u16>>,
	/// The mark of the item whose first row has not been made.
	marker: Option<Marker>,
	bold: u32,
	italic: u32,
	strike: u32,
	links: Vec<Option<u16>>,
	code: Option<(SharedString, String)>,
	table: Table,
}

impl<'a> Builder<'a> {
	fn run(&mut self) -> Vec<Start> {
		let source = self.source;
		let options =
			Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
		let mut events = Parser::new_ext(source, options).into_offset_iter();
		let mut starts = Vec::new();
		let mut depth = 0usize;
		while let Some((event, range)) = events.next() {
			if self.rows.len() >= MAX_ROWS {
				self.line = None;
				self.plain("…");
				break;
			}
			if depth == 0 && matches!(event, Event::Start(_) | Event::Rule) {
				starts.push(Start {
					byte: range.start,
					rows: self.rows.len(),
					codes: self.codes.len(),
				});
			}
			match event {
				Event::Start(Tag::Table(aligns)) if aligns.len() > MAX_COLUMNS => {
					self.flush();
					for (event, _) in events.by_ref() {
						if matches!(event, Event::End(TagEnd::Table)) {
							break;
						}
					}
					self.code = Some((SharedString::default(), source[range].to_owned()));
					self.close_code(true);
				}
				Event::Start(tag) => {
					depth += 1;
					self.start(tag);
				}
				Event::End(tag) => {
					depth = depth.saturating_sub(1);
					let closed = !matches!(tag, TagEnd::CodeBlock) || closed(&source[range]);
					self.end(tag, closed);
				}
				Event::Text(text) => match &mut self.code {
					Some((_, code)) => code.push_str(&text),
					None => self.push(&text, false),
				},
				Event::Code(text) => self.push(&text, true),
				Event::Html(text) | Event::InlineHtml(text) => self.push(&text, false),
				Event::SoftBreak => self.push(" ", false),
				Event::HardBreak => self.push("\n", false),
				Event::Rule => {
					self.flush();
					self.row(String::new(), Vec::new(), Vec::new(), Kind::Rule, None);
				}
				Event::TaskListMarker(done) => self.marker = Some(Marker::Task(done)),
				_ => {}
			}
		}
		self.flush();
		self.close_code(false);
		starts
	}

	fn start(&mut self, tag: Tag<'a>) {
		match tag {
			Tag::Paragraph | Tag::HtmlBlock => {
				self.flush();
				self.line = Some(Line::default());
			}
			Tag::Heading { level, .. } => {
				self.flush();
				self.line = Some(Line {
					heading: Some(level as u8),
					..Line::default()
				});
			}
			Tag::BlockQuote(_) => {
				self.flush();
				let open = self.quotes.iter().flatten().count();
				let x = (open < MAX_DEPTH).then(|| self.x());
				self.quotes.push(x);
			}
			Tag::List(next) => {
				self.flush();
				let step = match next {
					Some(first) => {
						let digits = first.checked_ilog10().map_or(1, |log| log + 1).clamp(2, 9);
						12 + 8 * digits as u16
					}
					None => BULLET_STEP,
				};
				let step = if self.lists.len() < MAX_DEPTH {
					step
				} else {
					0
				};
				self.lists.push(List { next, step });
			}
			Tag::Item => {
				self.flush();
				let next = self.lists.last_mut().and_then(|list| list.next.as_mut());
				self.marker = Some(match next {
					Some(next) => {
						let number = *next;
						*next = next.saturating_add(1);
						Marker::Number(number)
					}
					None => Marker::Bullet,
				});
			}
			Tag::CodeBlock(kind) => {
				self.flush();
				let language = match kind {
					CodeBlockKind::Fenced(info) => {
						let name = info.split([' ', ',', '{']).next().unwrap_or_default();
						name.chars().take(40).collect::<String>().into()
					}
					CodeBlockKind::Indented => SharedString::default(),
				};
				self.code = Some((language, String::new()));
			}
			Tag::Table(aligns) => {
				self.flush();
				self.table = Table {
					aligns: Some(aligns.into()),
					..Table::default()
				};
			}
			Tag::TableHead => self.table.head = true,
			Tag::TableCell => {
				let line = self.line.get_or_insert_default();
				if !self.table.cells.is_empty() {
					line.push("\t", Style::default());
				}
				self.table.cells.push(line.text.len()..line.text.len());
			}
			Tag::Emphasis => self.italic += 1,
			Tag::Strong => self.bold += 1,
			Tag::Strikethrough => self.strike += 1,
			// Nothing is loaded: an image is a link with its text.
			Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
				let line = self.line.get_or_insert_default();
				let index = links::target(&dest_url)
					.filter(|_| line.links.len() < usize::from(u16::MAX))
					.map(|target| {
						line.links.push(target);
						(line.links.len() - 1) as u16
					});
				// Inside one that opens nothing, the one around it still does.
				self.links.push(index.or(self.link()));
			}
			_ => {}
		}
	}

	fn end(&mut self, tag: TagEnd, closed: bool) {
		match tag {
			TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::HtmlBlock => self.flush(),
			TagEnd::BlockQuote(_) => {
				self.flush();
				self.quotes.pop();
			}
			TagEnd::List(_) => {
				self.flush();
				self.lists.pop();
			}
			TagEnd::Item => {
				self.flush();
				// An item with nothing yet still shows its mark.
				if self.marker.is_some() {
					self.row(String::new(), Vec::new(), Vec::new(), Kind::Text, None);
				}
			}
			TagEnd::CodeBlock => self.close_code(closed),
			TagEnd::TableHead | TagEnd::TableRow => {
				let Some(aligns) = self.table.aligns.clone() else {
					return;
				};
				let line = self.line.take().unwrap_or_default();
				let cells = std::mem::take(&mut self.table.cells);
				let head = std::mem::take(&mut self.table.head);
				self.cells(line, cells, aligns, head);
			}
			TagEnd::TableCell => {
				let end = self.line.as_ref().map_or(0, |line| line.text.len());
				if let Some(cell) = self.table.cells.last_mut() {
					cell.end = end;
				}
			}
			TagEnd::Table => self.table = Table::default(),
			TagEnd::Emphasis => self.italic = self.italic.saturating_sub(1),
			TagEnd::Strong => self.bold = self.bold.saturating_sub(1),
			TagEnd::Strikethrough => self.strike = self.strike.saturating_sub(1),
			TagEnd::Link | TagEnd::Image => {
				self.links.pop();
			}
			_ => {}
		}
	}

	fn link(&self) -> Option<u16> {
		self.links.last().copied().flatten()
	}

	fn push(&mut self, text: &str, code: bool) {
		let style = Style {
			bold: self.bold > 0,
			italic: self.italic > 0,
			strike: self.strike > 0,
			code,
			link: self.link(),
		};
		let line = self.line.get_or_insert_default();
		line.push(&visible(text, code), style);
	}

	fn plain(&mut self, text: &str) {
		self.push(text, false);
		self.flush();
	}

	/// Where content starts inside the lists and quotes open now.
	fn x(&self) -> u16 {
		let lists: u16 = self.lists.iter().map(|list| list.step).sum();
		let quotes = self.quotes.iter().flatten().count() as u16;
		lists + quotes * QUOTE_STEP
	}

	fn row(
		&mut self,
		text: String,
		runs: Vec<Run>,
		links: Vec<Target>,
		kind: Kind,
		join: Option<Join>,
	) {
		let glued = join == Some(Join::Glued);
		let marker = (!glued)
			.then(|| self.marker.take())
			.flatten()
			.map(|marker| (marker, self.lists.last().map_or(0, |list| list.step)));
		let depth = self.lists.len().min(MAX_DEPTH) as u8;
		let join = join.unwrap_or_else(|| {
			let listed = self.rows.last().is_some_and(|last| last.depth > 0);
			if depth > 0 && listed {
				Join::Line
			} else {
				Join::Paragraph
			}
		});
		self.rows.push(Arc::new(Row {
			text: text.into(),
			runs,
			links,
			kind,
			x: self.x(),
			quotes: self.quotes.iter().flatten().copied().collect(),
			marker,
			depth,
			join,
		}));
	}

	/// Makes rows of the text read so far.
	fn flush(&mut self) {
		let Some(mut line) = self.line.take() else {
			return;
		};
		while line.text.ends_with('\n') {
			line.text.pop();
			if let Some(run) = line.runs.last_mut() {
				run.len -= 1;
			}
		}
		line.runs.retain(|run| run.len > 0);
		if line.text.is_empty() && line.heading.is_none() {
			return;
		}
		line.link_bare();
		let kind = line.heading.map_or(Kind::Text, Kind::Heading);
		let mut runs: std::collections::VecDeque<Run> = line.runs.into();
		let mut rest = line.text.as_str();
		let mut join = None;
		loop {
			let end = cut(rest);
			let (piece, after) = rest.split_at(end);
			let runs = Line::split(&mut runs, end);
			let (runs, links) = own_links(runs, &line.links);
			self.row(piece.to_owned(), runs, links, kind.clone(), join);
			rest = after;
			join = Some(Join::Glued);
			if rest.is_empty() || self.rows.len() >= MAX_ROWS {
				break;
			}
		}
	}

	fn cells(
		&mut self,
		mut line: Line,
		mut cells: Vec<Range<usize>>,
		aligns: Arc<[Alignment]>,
		head: bool,
	) {
		// A cell far too long to be one is cut, and with it what follows in the row.
		if line.text.len() > ROW_BYTES * 2 {
			let mut end = ROW_BYTES * 2;
			while !line.text.is_char_boundary(end) {
				end -= 1;
			}
			let runs = Line::split(&mut std::mem::take(&mut line.runs).into(), end);
			line.runs = runs;
			line.text.truncate(end);
			line.push("…", Style::default());
			let length = line.text.len();
			let mut cut = cells.iter_mut().filter(|cell| cell.end > end);
			if let Some(cell) = cut.next() {
				*cell = cell.start.min(end)..length;
			}
			cut.for_each(|cell| *cell = length..length);
		}
		line.link_bare();
		let join = match self.rows.last() {
			Some(last) if matches!(last.kind, Kind::Cells { .. }) && !head => Join::Line,
			_ => Join::Paragraph,
		};
		let kind = Kind::Cells {
			cells,
			aligns,
			head,
		};
		self.row(line.text, line.runs, line.links, kind, Some(join));
	}

	fn close_code(&mut self, closed: bool) {
		let Some((language, text)) = self.code.take() else {
			return;
		};
		let text = visible(text.strip_suffix('\n').unwrap_or(&text), true);
		let code = self.codes.len();
		let first_row = self.rows.len();
		let mut start = 0;
		let mut join = None;
		loop {
			let rest = &text[start..];
			// Some whole lines, or a piece of one too long for a row.
			let near = &rest.as_bytes()[..rest.len().min(ROW_BYTES + 1)];
			let breaks = near.iter().enumerate().filter(|(_, byte)| **byte == b'\n');
			let lines = breaks.take(CODE_ROW_LINES).last().map(|(at, _)| at);
			let (end, skip, next) = match lines {
				Some(at) if rest.len() > ROW_BYTES || rest[at + 1..].contains('\n') => {
					(at, 1, Join::Line)
				}
				_ if rest.len() <= ROW_BYTES => (rest.len(), 0, Join::Line),
				_ => (cut(rest), 0, Join::Glued),
			};
			let piece = &rest[..end];
			let last = start + end + skip >= text.len() || self.rows.len() + 1 >= MAX_ROWS;
			let runs = vec![Run {
				len: piece.len(),
				style: Style::default(),
			}];
			let kind = Kind::Code {
				code,
				start,
				first: start == 0,
				last,
			};
			self.row(piece.to_owned(), runs, Vec::new(), kind, join);
			if last {
				break;
			}
			start += end + skip;
			join = Some(next);
		}
		self.codes.push(Code {
			language,
			text: text.into(),
			closed,
			rows: first_row..self.rows.len(),
		});
	}
}

/// Whether a block of code has its closing fence, or never had one to close.
fn closed(block: &str) -> bool {
	let open = block.trim_start();
	let Some(fence) = open.chars().next().filter(|c| matches!(c, '`' | '~')) else {
		return true;
	};
	let Some((_, rest)) = block.trim_end().rsplit_once('\n') else {
		return false;
	};
	let closing = rest.trim_start_matches([' ', '\t', '>']);
	closing.chars().take_while(|c| *c == fence).count() >= 3 && closing.chars().all(|c| c == fence)
}

#[cfg(test)]
mod tests;
