//! What an agent writes, shown as it means it and as it arrives.
//!
//! [`Markdown`] is a view of one message. Give it the whole text every time it grows: only what
//! changed is parsed and measured, and only what is in sight is painted. Nothing of the text is
//! interpreted beyond its Markdown: HTML is shown as text, nothing is loaded, and a link is opened
//! only if it is a web or mail address, or a file of the project, which the app opens.

mod element;
mod layout;
mod links;
mod parse;
pub(crate) mod select;

use std::{collections::HashMap, ops::Range, sync::Arc};

use gpui::{
	App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, IntoElement, Pixels, Point,
	Render, SharedString, Task, Window, anchored, deferred, div, point, prelude::*, px,
};

use self::{
	element::MarkdownElement,
	layout::Arrangement,
	links::Target,
	parse::{Document, Kind},
	select::{Place, Selection},
};
use crate::field::actions as field_actions;
use crate::{ActiveTheme, HintAlign, HintSide, IconName, TextExt, Token, float, icon_button};

/// The actions of a message. The app ties them to its keys, inside [`MARKDOWN`].
pub mod markdown_keys {
	gpui::actions!(
		markdown,
		[Copy, SelectAll, NextLink, PreviousLink, OpenLink]
	);
}

use self::markdown_keys::{Copy, NextLink, OpenLink, PreviousLink, SelectAll};

/// Where the keys of a message work.
pub const MARKDOWN: &str = "Markdown";

pub enum MarkdownEvent {
	/// The person wants to see a file of the project. The path is relative and stays inside it.
	OpenFile {
		path: SharedString,
		line: Option<u32>,
	},
}

/// A block of code of the message, for who colours it.
#[derive(Clone, Debug)]
pub struct CodeBlock {
	pub index: usize,
	/// As written after the fence; empty if nothing was.
	pub language: SharedString,
	/// As it is shown: what would reorder or hide the code is written out.
	pub text: Arc<str>,
	/// It will not grow.
	pub closed: bool,
}

type Tokens = Arc<[(Range<usize>, Token)]>;

/// Gives the colours of some code from its language and its text, in bytes of it.
pub type Colors = fn(&str, &str) -> Vec<(Range<usize>, Token)>;

/// What the pointer or the keys are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
	Link { row: usize, link: u16 },
	Code(usize),
}

/// How a drag grows the selection.
#[derive(Clone, Copy)]
enum Drag {
	Letters,
	/// Whole words or lines, from the one first taken.
	Whole {
		lines: bool,
		from: (Place, Place),
	},
}

pub struct Markdown {
	document: Document,
	focus: FocusHandle,
	copy_name: SharedString,
	files: bool,
	strong_links: bool,
	/// The last two widths measured, as layout may ask for more than one in a frame.
	arrangements: Vec<Arrangement>,
	/// Which arrangement is painted, where, and from what height on it is in sight.
	shown: usize,
	origin: Point<Pixels>,
	seen_from: Pixels,
	selection: Selection,
	drag: Option<Drag>,
	/// What was under the pointer when it went down.
	pressed: Option<Spot>,
	hovered: Option<Spot>,
	pointer: Point<Pixels>,
	/// What the keys chose.
	chosen: Option<Spot>,
	copied: Option<usize>,
	/// The colours of each block of code, and the text they were made for.
	tokens: HashMap<usize, (Arc<str>, Tokens)>,
	colors: Option<Colors>,
	coloring: Option<Task<()>>,
}

impl EventEmitter<MarkdownEvent> for Markdown {}

impl Focusable for Markdown {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Markdown {
	/// `copy_name` is the name of the button that copies a block of code.
	pub fn new(copy_name: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
		Self {
			document: Document::default(),
			focus: cx.focus_handle().tab_stop(true),
			copy_name: copy_name.into(),
			files: false,
			strong_links: false,
			arrangements: Vec::new(),
			shown: 0,
			origin: Point::default(),
			seen_from: px(0.),
			selection: Selection::default(),
			drag: None,
			pressed: None,
			hovered: None,
			pointer: Point::default(),
			chosen: None,
			copied: None,
			tokens: HashMap::new(),
			colors: None,
			coloring: None,
		}
	}

	/// Who colours the blocks of code. It is called away from the thread that paints.
	pub fn colors(mut self, colors: Colors) -> Self {
		self.colors = Some(colors);
		self
	}

	/// Links are a bit heavier than the words around them.
	pub fn strong_links(mut self) -> Self {
		self.strong_links = true;
		self
	}

	/// Paths of the project are links too, and [`MarkdownEvent::OpenFile`] is emitted for them.
	pub fn open_files(mut self) -> Self {
		self.files = true;
		self
	}

	/// The message as it is now. It is cheap when it only grew.
	pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
		if text == self.document.source() {
			return;
		}
		let grown = text.starts_with(self.document.source());
		let first = self.document.set(text);
		if !grown {
			self.selection = Selection::default();
			self.drag = None;
			self.hovered = None;
			self.chosen = None;
			self.copied = None;
			self.tokens.clear();
		}
		// The room over a row depends on the one before it.
		for arrangement in &mut self.arrangements {
			arrangement.changed(first);
		}
		self.color_next(cx);
		cx.notify();
	}

	/// Colours the first block that has no colours for what it says now, and then the others. A
	/// block that grows faster than it is coloured is coloured as it is when its turn comes.
	fn color_next(&mut self, cx: &mut Context<Self>) {
		let (Some(colors), None) = (self.colors, &self.coloring) else {
			return;
		};
		let next = self
			.document
			.codes
			.iter()
			.enumerate()
			.find(|(index, code)| {
				let made_for = self.tokens.get(index).map(|(made_for, _)| made_for);
				!code.language.is_empty() && made_for != Some(&code.text)
			});
		let Some((index, code)) = next else { return };
		let (language, text) = (code.language.clone(), code.text.clone());
		self.coloring = Some(cx.spawn(async move |view, cx| {
			let work = cx.background_executor().spawn({
				let text = text.clone();
				async move { colors(&language, &text) }
			});
			let tokens = work.await;
			view.update(cx, |view, cx| {
				view.coloring = None;
				view.highlight(index, text, tokens, cx);
				view.color_next(cx);
			})
			.ok();
		}));
	}

	pub fn code_blocks(&self) -> Vec<CodeBlock> {
		let blocks = self.document.codes.iter().enumerate();
		blocks
			.map(|(index, code)| CodeBlock {
				index,
				language: code.language.clone(),
				text: code.text.clone(),
				closed: code.closed,
			})
			.collect()
	}

	/// Colours a block of code. `text` is the one the tokens were made from: they stay while the
	/// block only grows. Tokens go in order, without overlaps, in bytes of `text`.
	pub fn highlight(
		&mut self,
		index: usize,
		text: Arc<str>,
		tokens: impl Into<Arc<[(Range<usize>, Token)]>>,
		cx: &mut Context<Self>,
	) {
		let mut tokens: Vec<_> = tokens.into().to_vec();
		let mut end = 0;
		tokens.retain(|(range, _)| {
			let good = range.start >= end
				&& range.start < range.end
				&& text.is_char_boundary(range.start)
				&& text.is_char_boundary(range.end);
			if good {
				end = range.end;
			}
			good
		});
		self.tokens.insert(index, (text, tokens.into()));
		cx.notify();
	}

	/// The tokens of a row of code, in its bytes.
	fn row_tokens(&self, row: usize) -> Vec<(Range<usize>, Token)> {
		let row = &self.document.rows[row];
		let Kind::Code { code, start, .. } = row.kind else {
			return Vec::new();
		};
		let Some((made_for, tokens)) = self.tokens.get(&code) else {
			return Vec::new();
		};
		let end = start + row.text.len();
		let now = &self.document.codes.get(code).map(|code| &code.text);
		if !now.is_some_and(|now| Arc::ptr_eq(now, made_for) || now.starts_with(&**made_for)) {
			return Vec::new();
		}
		let first = tokens.partition_point(|(range, _)| range.end <= start);
		tokens[first..]
			.iter()
			.take_while(|(range, _)| range.start < end)
			.map(|(range, token)| {
				let local = range.start.saturating_sub(start)..range.end.min(end) - start;
				(local, *token)
			})
			.collect()
	}

	pub fn selected_text(&self) -> String {
		select::copy(&self.document.rows, self.selection)
	}

	fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
		let text = match (self.selection.is_empty(), self.chosen) {
			(false, _) => self.selected_text(),
			(true, Some(Spot::Code(code))) => self.code_text(code),
			_ => return cx.propagate(),
		};
		cx.write_to_clipboard(ClipboardItem::new_string(text));
	}

	fn code_text(&self, code: usize) -> String {
		self.document
			.codes
			.get(code)
			.map_or_else(String::new, |code| code.text.to_string())
	}

	fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
		let rows = &self.document.rows;
		let Some(last) = rows.last() else { return };
		self.selection = Selection {
			anchor: Place::default(),
			head: Place {
				row: rows.len() - 1,
				at: last.text.len(),
			},
		};
		cx.notify();
	}

	/// Links and blocks of code, in the order they are read.
	fn spots(&self) -> Vec<Spot> {
		let mut spots = Vec::new();
		for (index, row) in self.document.rows.iter().enumerate() {
			if let Kind::Code {
				code, first: true, ..
			} = row.kind
			{
				spots.push(Spot::Code(code));
			}
			for (link, target) in row.links.iter().enumerate() {
				if self.opens(target) {
					spots.push(Spot::Link {
						row: index,
						link: link as u16,
					});
				}
			}
		}
		spots
	}

	fn opens(&self, target: &Target) -> bool {
		self.files || matches!(target, Target::Web(_))
	}

	fn target(&self, spot: Spot) -> Option<&Target> {
		let Spot::Link { row, link } = spot else {
			return None;
		};
		let target = self.document.rows.get(row)?.links.get(usize::from(link))?;
		self.opens(target).then_some(target)
	}

	fn choose(&mut self, step: isize, cx: &mut Context<Self>) {
		let spots = self.spots();
		if spots.is_empty() {
			return cx.propagate();
		}
		let now = self
			.chosen
			.and_then(|chosen| spots.iter().position(|spot| *spot == chosen));
		let next = match now {
			Some(at) => (at as isize + step).rem_euclid(spots.len() as isize) as usize,
			None if step > 0 => 0,
			None => spots.len() - 1,
		};
		self.chosen = Some(spots[next]);
		cx.notify();
	}

	fn activate(&mut self, spot: Spot, cx: &mut Context<Self>) {
		if let Spot::Code(code) = spot {
			cx.write_to_clipboard(ClipboardItem::new_string(self.code_text(code)));
			self.copied = Some(code);
			cx.notify();
			return;
		}
		match self.target(spot) {
			Some(Target::Web(url)) => cx.open_url(url),
			Some(Target::File { path, line }) => {
				let (path, line) = (path.clone(), *line);
				cx.emit(MarkdownEvent::OpenFile { path, line });
			}
			None => {}
		}
	}

	/// The button of the block of code under the pointer or chosen with the keys, at its corner.
	fn copy_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let code = match (self.hovered, self.chosen) {
			(Some(Spot::Code(code)), _) | (_, Some(Spot::Code(code))) => code,
			_ => return None,
		};
		let arrangement = self.arrangements.get(self.shown)?;
		let rows = self.document.codes.get(code)?.rows.clone();
		let (top, _) = *arrangement.tops.get(rows.start)?;
		let end = arrangement
			.tops
			.get(rows.end)
			.map_or(arrangement.height, |(top, gap)| *top - *gap);
		// It stays in sight while the start of a long block is over the edge.
		let top = (top + px(5.))
			.max(self.seen_from + px(5.))
			.min(end - px(29.));
		let glyph = if self.copied == Some(code) {
			IconName::Check
		} else {
			IconName::Copy
		};
		Some(
			div().absolute().top(top).right(px(5.)).occlude().child(
				icon_button(("copy-code", code), glyph, self.copy_name.clone())
					.size(24., 13.)
					.radius(6.)
					.background(cx.theme().raised)
					.hint(HintSide::Above, HintAlign::Right)
					.on_click(
						cx.listener(move |this, _, _, cx| this.activate(Spot::Code(code), cx)),
					),
			),
		)
	}

	/// Where the link under the pointer, or chosen with the keys, leads.
	fn address(&self, focused: bool, cx: &App) -> Option<impl IntoElement + use<>> {
		let hovered = self
			.hovered
			.and_then(|spot| Some((self.target(spot)?, self.pointer)));
		let chosen = || {
			let spot = self.chosen.filter(|_| focused)?;
			let target = self.target(spot)?;
			let Spot::Link { row, .. } = spot else {
				return None;
			};
			let (top, _) = *self.arrangements.get(self.shown)?.tops.get(row)?;
			Some((target, self.origin + point(px(0.), top)))
		};
		let (target, at) = hovered.or_else(chosen)?;
		let theme = cx.theme();
		let mut shown = target.shown().to_string();
		// The start is what says where it goes.
		if let Some((end, _)) = shown.char_indices().nth(90) {
			shown.truncate(end);
			shown.push('…');
		}
		let label = float(cx)
			.sans()
			.type_size(12., 24.)
			.h(px(24.))
			.px(px(8.))
			.rounded(px(6.))
			.whitespace_nowrap()
			.text_color(theme.text_1)
			.child(shown);
		Some(
			deferred(
				anchored()
					.position(point(at.x, at.y - px(32.)))
					.snap_to_window()
					.child(label),
			)
			.with_priority(1),
		)
	}
}

impl Render for Markdown {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let focused = self.focus.is_focused(window);
		div()
			.relative()
			.w_full()
			.min_w_0()
			.track_focus(&self.focus)
			.key_context(MARKDOWN)
			.on_action(cx.listener(Self::copy))
			.on_action(cx.listener(Self::select_all))
			// The menu of the system asks with the actions of a field.
			.on_action(cx.listener(|this, _: &field_actions::Copy, window, cx| {
				this.copy(&Copy, window, cx);
			}))
			.on_action(
				cx.listener(|this, _: &field_actions::SelectAll, window, cx| {
					this.select_all(&SelectAll, window, cx);
				}),
			)
			.on_action(cx.listener(|this, _: &NextLink, _, cx| this.choose(1, cx)))
			.on_action(cx.listener(|this, _: &PreviousLink, _, cx| this.choose(-1, cx)))
			.on_action(cx.listener(|this, _: &OpenLink, _, cx| match this.chosen {
				Some(spot) => this.activate(spot, cx),
				None => cx.propagate(),
			}))
			.child(MarkdownElement::new(cx.entity()))
			.children(self.copy_button(cx))
			.children(self.address(focused, cx))
	}
}

#[cfg(test)]
mod tests;
