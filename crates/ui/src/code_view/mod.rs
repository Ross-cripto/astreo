//! Code to read: a whole file, or what changed in it.
//!
//! [`CodeView`] asks for the lines one by one and paints the ones in sight, so a file can have any
//! number of them, and a line any length. What a screen puts among the lines are elements of its
//! own: what opens a fold, a box under a line, who wrote each block.

mod element;
mod line;

use std::{cell::RefCell, collections::HashMap, ops::Range, rc::Rc, time::Duration};

use gpui::{
	AnyElement, App, Bounds, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable,
	IntoElement, Pixels, Point, Render, Role, SharedString, Task, Window, canvas, div, prelude::*,
	px,
};
use unicode_segmentation::UnicodeSegmentation;

use self::element::CodeElement;
pub(crate) use self::line::Shown;
use crate::{
	LineChange, Token,
	code_look::{code_family, code_scale},
	markdown::select::{Place, Selection},
};

/// The actions of some code. The app ties them to its keys, inside [`CODE`].
pub mod code_keys {
	gpui::actions!(
		code,
		[
			Copy,
			SelectAll,
			SelectLeft,
			SelectRight,
			SelectUp,
			SelectDown,
			LineUp,
			LineDown,
			PageUp,
			PageDown,
			Top,
			Bottom,
		]
	);
}

use self::code_keys::{
	Bottom, Copy, LineDown, LineUp, PageDown, PageUp, SelectAll, SelectDown, SelectLeft,
	SelectRight, SelectUp, Top,
};

/// Where the keys of some code work.
pub const CODE: &str = "Code";

/// One line, as the screen gives it.
#[derive(Clone, Debug, Default)]
pub struct CodeRow {
	/// None for the room of a line that only the other side has.
	pub number: Option<u32>,
	pub text: SharedString,
	/// In order, without overlaps, in bytes of `text`.
	pub tokens: Vec<(Range<usize>, Token)>,
	pub change: LineChange,
	pub words: Vec<Range<usize>>,
	/// The stroke beside the number, in a file.
	pub bar: Option<BarKind>,
}

/// What a file's line is next to the one before the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
	New,
	Changed,
}

/// How the lines are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeShape {
	/// A number, and a stroke if the line changed.
	File,
	/// A number and a sign, over the colour of the change.
	Change,
}

impl CodeShape {
	fn size(self) -> Pixels {
		let drawn = match self {
			// 13 px, with the letter as wide as in a browser, which counts it in 256ths rounded up.
			Self::File => 13.0013,
			Self::Change => 12.5,
		};
		px(drawn * code_scale())
	}

	/// The size of the numbers beside the lines.
	fn number_size() -> Pixels {
		px(11.5 * code_scale())
	}

	fn row(self) -> f64 {
		let drawn = match self {
			Self::File => 21.,
			Self::Change => 20.,
		};
		f64::from((drawn * code_scale()).round())
	}

	/// How high a line is, with the size of code that the person chose.
	pub fn line_height(self) -> Pixels {
		px(self.row() as f32)
	}

	/// What is over the first line.
	fn top(self) -> f64 {
		match self {
			Self::File => 8.,
			Self::Change => 6.,
		}
	}

	/// Where the numbers end and where the code starts, with numbers of up to three figures.
	fn columns(self) -> (Pixels, Pixels) {
		let (number, code) = match self {
			Self::File => (34., 66.),
			Self::Change => (36., 72.),
		};
		// Bigger numbers need more room, and smaller ones stay where they are drawn.
		let more = (number * (code_scale() - 1.).max(0.)).ceil();
		(px(number + more), px(code + more))
	}
}

pub enum CodeViewEvent {
	/// The person chose some text, or let it go.
	Selected,
	Scrolled,
}

type Make<T> = Rc<dyn Fn(T, &mut Window, &mut App) -> AnyElement>;

/// An element that takes the place of a line, and how high it is.
#[derive(Clone)]
struct Folds {
	rows: Rc<[usize]>,
	height: f64,
	make: Make<usize>,
}

/// An element under a line, as high as it needs.
#[derive(Clone)]
struct Under {
	row: usize,
	height: f64,
	make: Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>,
}

/// A column before the numbers. `blocks` says which rows go together.
#[derive(Clone)]
struct Aside {
	width: Pixels,
	block: Rc<dyn Fn(usize) -> Range<usize>>,
	make: Make<Range<usize>>,
}

/// How a drag grows the selection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grow {
	Letters,
	Words,
	Lines,
}

struct Drag {
	grow: Grow,
	/// What was taken first, which stays selected.
	from: (Place, Place),
	pointer: Point<Pixels>,
}

pub struct CodeView {
	shape: CodeShape,
	name: SharedString,
	focus: FocusHandle,
	count: usize,
	row: Rc<dyn Fn(usize) -> CodeRow>,
	folds: Option<Folds>,
	under: Option<Under>,
	aside: Option<Aside>,
	/// The room left under the last line.
	below: f64,
	/// The highest number beside a line, when it is not how many rows there are.
	highest: usize,
	/// How far it is scrolled. A file can be longer than what an `f32` tells apart.
	scroll: f64,
	scroll_x: f64,
	/// The widest line seen. To measure them all would be to read them all.
	widest: f64,
	selection: Selection,
	drag: Option<Drag>,
	/// What the pointer holds of the scroll bar: how far under its top.
	holds_bar: Option<Pixels>,
	/// Where it was painted last, and how many points of the screen a pixel has.
	bounds: Bounds<Pixels>,
	scale: f32,
	/// The letters that the lines were measured with, and how high a line was.
	letters: (SharedString, f64),
	shown: RefCell<HashMap<usize, Rc<Shown>>>,
	/// Where the pieces of the long lines seen end, as far as they were measured.
	ends: RefCell<HashMap<usize, Vec<f64>>>,
	shows_bar: bool,
	bar: Option<Task<()>>,
}

impl EventEmitter<CodeViewEvent> for CodeView {}

impl Focusable for CodeView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

/// Lines to keep ready over those in sight.
const KEPT: usize = 400;

impl CodeView {
	pub fn new(shape: CodeShape, name: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
		Self {
			shape,
			name: name.into(),
			focus: cx.focus_handle().tab_stop(true),
			count: 0,
			row: Rc::new(|_| CodeRow::default()),
			folds: None,
			under: None,
			aside: None,
			below: 0.,
			highest: 0,
			scroll: 0.,
			scroll_x: 0.,
			widest: 0.,
			selection: Selection::default(),
			drag: None,
			holds_bar: None,
			bounds: Bounds::default(),
			scale: 1.,
			letters: (code_family(), shape.row()),
			shown: RefCell::default(),
			ends: RefCell::default(),
			shows_bar: false,
			bar: None,
		}
	}

	/// The lines there are now. It stays where it was scrolled, and what was selected too while the
	/// text is the same.
	pub fn set_rows(
		&mut self,
		count: usize,
		row: impl Fn(usize) -> CodeRow + 'static,
		cx: &mut Context<Self>,
	) {
		let before = self.selected_text();
		(self.count, self.row) = (count, Rc::new(row));
		self.forget();
		let (_, end) = self.selection.ends();
		if end.row >= count || self.selected_text() != before {
			self.select(Selection::default(), cx);
		}
		self.scroll_to(self.scroll, cx);
		cx.notify();
	}

	/// Goes back to the start of the text, with nothing selected.
	pub fn reset(&mut self, cx: &mut Context<Self>) {
		self.select(Selection::default(), cx);
		(self.scroll, self.scroll_x, self.widest) = (0., 0., 0.);
		self.drag = None;
		cx.notify();
	}

	/// Measures the lines again if the person chose other letters for code. What was at the top
	/// stays there.
	fn follow_letters(&mut self, cx: &mut Context<Self>) {
		let letters = (code_family(), self.shape.row());
		if self.letters == letters {
			return;
		}
		let (_, before) = std::mem::replace(&mut self.letters, letters);
		self.ends.borrow_mut().clear();
		(self.widest, self.scroll_x) = (0., 0.);
		self.scroll_to(self.scroll * self.shape.row() / before, cx);
		// What goes among the lines was placed for the height before.
		cx.notify();
	}

	/// The lines are painted again, because what they are of has changed.
	fn forget(&mut self) {
		self.shown.borrow_mut().clear();
		self.ends.borrow_mut().clear();
	}

	/// These rows are elements, `height` high, and not lines.
	pub fn set_folds(
		&mut self,
		rows: impl Into<Rc<[usize]>>,
		height: f32,
		make: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
		cx: &mut Context<Self>,
	) {
		self.folds = Some(Folds {
			rows: rows.into(),
			height: f64::from(height),
			make: Rc::new(make),
		});
		cx.notify();
	}

	/// Puts an element under a row, or takes it away.
	pub fn set_under(
		&mut self,
		row: Option<usize>,
		make: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
		cx: &mut Context<Self>,
	) {
		let height = self.under.take().map_or(0., |under| under.height);
		self.under = row.map(|row| Under {
			row,
			height,
			make: Rc::new(make),
		});
		cx.notify();
	}

	pub fn clear_under(&mut self, cx: &mut Context<Self>) {
		self.under = None;
		self.scroll_to(self.scroll, cx);
		cx.notify();
	}

	/// A column before the numbers, with an element for each block of rows. `block` gives the one a
	/// row is in.
	pub fn set_aside(
		&mut self,
		width: f32,
		block: impl Fn(usize) -> Range<usize> + 'static,
		make: impl Fn(Range<usize>, &mut Window, &mut App) -> AnyElement + 'static,
		cx: &mut Context<Self>,
	) {
		self.aside = Some(Aside {
			width: px(width),
			block: Rc::new(block),
			make: Rc::new(make),
		});
		cx.notify();
	}

	pub fn clear_aside(&mut self, cx: &mut Context<Self>) {
		self.aside = None;
		cx.notify();
	}

	/// Says the highest number beside a line, for the rows that do not go from one to the last.
	pub fn set_highest(&mut self, number: usize, cx: &mut Context<Self>) {
		self.highest = number;
		cx.notify();
	}

	/// Leaves room under the last line, for what floats over it not to cover it.
	pub fn set_below(&mut self, height: f32, cx: &mut Context<Self>) {
		self.below = f64::from(height);
		self.scroll_to(self.scroll, cx);
		cx.notify();
	}

	fn shown(&self, row: usize) -> Rc<Shown> {
		let mut kept = self.shown.borrow_mut();
		if kept.len() > KEPT && !kept.contains_key(&row) {
			kept.clear();
		}
		let make = || Rc::new(Shown::new((self.row)(row)));
		kept.entry(row).or_insert_with(make).clone()
	}

	fn is_fold(&self, row: usize) -> bool {
		let folds = self.folds.as_ref();
		folds.is_some_and(|folds| folds.rows.binary_search(&row).is_ok())
	}
}

/// Where the rows are, counting from the top of the first one in sight or not.
impl CodeView {
	fn top_of(&self, row: usize) -> f64 {
		let mut top = self.shape.top() + row as f64 * self.shape.row();
		if let Some(folds) = &self.folds {
			let before = folds.rows.partition_point(|fold| *fold < row);
			top += before as f64 * (folds.height - self.shape.row());
		}
		if let Some(under) = &self.under
			&& under.row < row
		{
			top += under.height;
		}
		top
	}

	fn height_of(&self, row: usize) -> f64 {
		match &self.folds {
			Some(folds) if self.is_fold(row) => folds.height,
			_ => self.shape.row(),
		}
	}

	/// The last row that starts at a height or before it.
	fn row_at(&self, y: f64) -> usize {
		let (mut low, mut high) = (0, self.count.saturating_sub(1));
		while low < high {
			let middle = (low + high).div_ceil(2);
			if self.top_of(middle) <= y {
				low = middle;
			} else {
				high = middle - 1;
			}
		}
		low
	}

	fn height(&self) -> f64 {
		self.top_of(self.count) + self.shape.top() + self.below
	}

	fn rows_in_sight(&self) -> Range<usize> {
		if self.count == 0 {
			return 0..0;
		}
		let end = self.scroll + f64::from(self.bounds.size.height);
		self.row_at(self.scroll)..self.row_at(end) + 1
	}

	/// Where a row is from the top of the view.
	fn y_of(&self, row: usize) -> Pixels {
		// Letters and boxes go to whole points of the screen each on its own, and would shake.
		let scale = f64::from(self.scale);
		let scroll = (self.scroll * scale).round() / scale;
		px((self.top_of(row) - scroll) as f32)
	}

	fn aside_width(&self) -> Pixels {
		self.aside.as_ref().map_or(px(0.), |aside| aside.width)
	}

	/// Where the numbers end and where the code starts. Numbers of many figures push the code.
	fn columns(&self) -> (Pixels, Pixels) {
		let (number, code) = self.shape.columns();
		let figures = self.count.max(self.highest).max(1).ilog10() + 1;
		let more = self.shape.size() * (0.55 * figures.saturating_sub(4) as f32);
		let before = self.aside_width() + more.ceil();
		(number + before, code + before)
	}
}

impl CodeView {
	fn scroll_to(&mut self, y: f64, cx: &mut Context<Self>) -> bool {
		let most = self.height() - f64::from(self.bounds.size.height);
		let y = y.min(most).max(0.);
		if y == self.scroll {
			return false;
		}
		self.scroll = y;
		cx.emit(CodeViewEvent::Scrolled);
		cx.notify();
		true
	}

	fn scroll_sideways(&mut self, x: f64, cx: &mut Context<Self>) -> bool {
		let (_, code) = self.columns();
		let free = self.bounds.size.width - code;
		// The last letter does not touch the edge.
		let x = x.min(self.widest + 24. - f64::from(free)).max(0.);
		if x == self.scroll_x {
			return false;
		}
		self.scroll_x = x;
		cx.notify();
		true
	}

	pub fn scroll_offset(&self) -> f64 {
		self.scroll
	}

	/// As far as another one that goes beside it.
	pub fn set_scroll_offset(&mut self, y: f64, cx: &mut Context<Self>) {
		if y != self.scroll {
			self.scroll = y;
			cx.notify();
		}
	}

	/// Brings a row to sight, with some lines over it.
	pub fn reveal(&mut self, row: usize, cx: &mut Context<Self>) {
		let (top, height) = (self.top_of(row), f64::from(self.bounds.size.height));
		if top < self.scroll || top + self.shape.row() > self.scroll + height {
			self.scroll_to(top - height / 3., cx);
		}
	}

	/// Shows for a while where in the text this is.
	fn show_bar(&mut self, cx: &mut Context<Self>) {
		self.shows_bar = true;
		self.bar = Some(cx.spawn(async move |this, cx| {
			cx.background_executor()
				.timer(Duration::from_millis(900))
				.await;
			_ = this.update(cx, |this, cx| {
				this.shows_bar = this.holds_bar.is_some();
				cx.notify();
			});
		}));
		cx.notify();
	}

	fn select(&mut self, selection: Selection, cx: &mut Context<Self>) {
		if self.selection == selection {
			return;
		}
		self.selection = selection;
		if self.drag.is_none() {
			cx.emit(CodeViewEvent::Selected);
		}
		cx.notify();
	}

	pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
		self.select(Selection::default(), cx);
	}

	/// Selects whole rows.
	pub fn select_rows(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
		let Some(last) = rows.end.min(self.count).checked_sub(1) else {
			return;
		};
		let selection = Selection {
			anchor: Place {
				row: rows.start,
				at: 0,
			},
			head: self.end_of(last),
		};
		self.select(selection, cx);
	}

	/// The rows with something selected, or none.
	pub fn selected_rows(&self) -> Option<Range<usize>> {
		let (start, end) = self.selection.ends();
		if start == end {
			return None;
		}
		// Where the next line starts is the end of this one.
		let last = if end.at == 0 && end.row > start.row {
			end.row
		} else {
			end.row + 1
		};
		Some(start.row..last)
	}

	pub fn selected_text(&self) -> String {
		let mut out = String::new();
		let Some(rows) = self.selected_rows() else {
			return out;
		};
		let first = rows.start;
		let last = self
			.selection
			.ends()
			.1
			.row
			.min(self.count.saturating_sub(1));
		for row in rows.start..=last {
			if self.is_fold(row) {
				continue;
			}
			let line = (self.row)(row);
			if row > first {
				out.push('\n');
			}
			if let Some(range) = self.selection.in_row(row, &line.text) {
				out.push_str(&line.text[range]);
			}
		}
		out
	}

	fn end_of(&self, row: usize) -> Place {
		let at = if self.is_fold(row) {
			0
		} else {
			(self.row)(row).text.len()
		};
		Place { row, at }
	}

	fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
		if self.selection.is_empty() {
			return cx.propagate();
		}
		cx.write_to_clipboard(ClipboardItem::new_string(self.selected_text()));
	}

	fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
		self.select_rows(0..self.count, cx);
	}

	/// Grows the selection with the keys. It starts at the first line in sight.
	fn grow(&mut self, to: impl FnOnce(&Self, Place) -> Place, cx: &mut Context<Self>) {
		if self.count == 0 {
			return;
		}
		let mut selection = self.selection;
		if selection.is_empty() {
			let row = self.row_at(self.scroll + self.shape.row() - 1.);
			let place = Place { row, at: 0 };
			(selection.anchor, selection.head) = (place, place);
		}
		selection.head = to(self, selection.head);
		self.select(selection, cx);
		let top = self.top_of(selection.head.row);
		let height = f64::from(self.bounds.size.height);
		if top < self.scroll {
			self.scroll_to(top, cx);
		} else if top + self.shape.row() > self.scroll + height {
			self.scroll_to(top + self.shape.row() - height, cx);
		}
	}

	fn sideways(&self, from: Place, forwards: bool) -> Place {
		let text = match self.is_fold(from.row) {
			true => SharedString::default(),
			false => (self.row)(from.row).text,
		};
		let at = from.at.min(text.len());
		let letter = match forwards {
			true => text[at..].graphemes(true).next(),
			false => text[..at].graphemes(true).next_back(),
		};
		match (letter, forwards) {
			(Some(letter), true) => Place {
				at: at + letter.len(),
				..from
			},
			(Some(letter), false) => Place {
				at: at - letter.len(),
				..from
			},
			(None, true) if from.row + 1 < self.count => Place {
				row: from.row + 1,
				at: 0,
			},
			(None, false) if from.row > 0 => self.end_of(from.row - 1),
			_ => from,
		}
	}

	fn page(&self) -> f64 {
		f64::from(self.bounds.size.height) - self.shape.row() * 2.
	}

	fn turn(&mut self, by: f64, cx: &mut Context<Self>) {
		if self.scroll_to(self.scroll + by, cx) {
			self.show_bar(cx);
		}
	}
}

impl Render for CodeView {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let rows = self.rows_in_sight();
		let row = self.shape.row();
		let place = |top: Pixels, height: f64| div().absolute().top(top).h(px(height as f32));

		let mut asides = Vec::new();
		if let Some(aside) = self.aside.clone() {
			let mut at = rows.start;
			while at < rows.end {
				let block = (aside.block)(at);
				let height = self.top_of(block.end) - self.top_of(block.start);
				// The name of a long block goes along with what is in sight of it.
				let top = self.y_of(block.start);
				let bottom = top + px(height as f32);
				let kept = top.max(px(0.)).min((bottom - px(row as f32)).max(top));
				at = block.end.max(at + 1);
				asides.push(
					place(kept, f64::from(bottom - kept))
						.left_0()
						.w(aside.width)
						.child((aside.make)(block, window, cx)),
				);
			}
		}
		let mut folds = Vec::new();
		if let Some(known) = self.folds.clone() {
			let from = known.rows.partition_point(|fold| *fold < rows.start);
			for fold in known.rows[from..].iter().take_while(|row| **row < rows.end) {
				folds.push(
					place(self.y_of(*fold), known.height)
						.left_0()
						.right_0()
						.child((known.make)(*fold, window, cx)),
				);
			}
		}
		let under = self.under.clone().map(|under| {
			let top = self.y_of(under.row) + px(row as f32);
			let view = cx.entity().downgrade();
			let measure = canvas(
				move |bounds, _, cx| {
					let height = f64::from(bounds.size.height);
					view.update(cx, |this, cx| {
						if let Some(under) = &mut this.under
							&& (under.height - height).abs() > 0.01
						{
							under.height = height;
							cx.notify();
						}
					})
					.ok();
				},
				|_, _, _, _| {},
			);
			div()
				.absolute()
				.top(top)
				.left(self.aside_width())
				.right_0()
				.child((under.make)(window, cx))
				.child(measure.absolute().size_full().top_0().left_0())
		});
		div()
			.id("code")
			.role(Role::Document)
			.aria_label(self.name.clone())
			.relative()
			.size_full()
			.overflow_hidden()
			.track_focus(&self.focus)
			.key_context(CODE)
			.on_action(cx.listener(Self::copy))
			.on_action(cx.listener(Self::select_all))
			.on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
				this.grow(|this, from| this.sideways(from, false), cx);
			}))
			.on_action(cx.listener(|this, _: &SelectRight, _, cx| {
				this.grow(|this, from| this.sideways(from, true), cx);
			}))
			.on_action(cx.listener(|this, _: &SelectUp, _, cx| {
				this.grow(
					|_, from| match from.row.checked_sub(1) {
						Some(row) => Place { row, ..from },
						None => Place::default(),
					},
					cx,
				);
			}))
			.on_action(cx.listener(|this, _: &SelectDown, _, cx| {
				this.grow(
					|this, from| match from.row + 1 {
						row if row < this.count => Place { row, ..from },
						_ => this.end_of(from.row),
					},
					cx,
				);
			}))
			.on_action(cx.listener(|this, _: &LineUp, _, cx| this.turn(-this.shape.row(), cx)))
			.on_action(cx.listener(|this, _: &LineDown, _, cx| this.turn(this.shape.row(), cx)))
			.on_action(cx.listener(|this, _: &PageUp, _, cx| this.turn(-this.page(), cx)))
			.on_action(cx.listener(|this, _: &PageDown, _, cx| this.turn(this.page(), cx)))
			.on_action(cx.listener(|this, _: &Top, _, cx| this.turn(f64::MIN, cx)))
			.on_action(cx.listener(|this, _: &Bottom, _, cx| this.turn(f64::MAX, cx)))
			.child(
				div()
					.absolute()
					.size_full()
					.child(CodeElement::new(cx.entity())),
			)
			.children(asides)
			.children(folds)
			.children(under)
	}
}

#[cfg(test)]
mod tests;
