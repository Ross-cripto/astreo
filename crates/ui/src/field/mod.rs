//! Where the person writes.
//!
//! [`model`] is the text and how it is edited, [`layout`] is where everything is, [`element`]
//! paints it and takes the mouse, and [`input`] talks with the system's input methods.

pub mod actions;
mod chip;
mod content;
mod element;
mod input;
mod layout;
mod mention_text;
mod model;
mod shape;
mod spoken;
mod system;
#[cfg(test)]
mod tests;

pub use content::{Mention, Piece};
pub use mention_text::{MentionText, mention_text};

use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

use actions::{Motion, ScrollTo};
use content::{Content, MENTION};
use element::FieldElement;
use gpui::{
	AccessibleAction, App, Bounds, ClipboardEntry, ClipboardItem, Context, CursorStyle, Div,
	Entity, EventEmitter, FocusHandle, Focusable, Global, IntoElement, MouseButton, MouseDownEvent,
	Pixels, Point, Role, SharedString, Subscription, Task, Window, accesskit::ActionData, div,
	prelude::*, px,
};
use layout::{Layout, RowIx};
use model::{Call, EditKind, Model, Selection};
use spoken::Spoken;
use zeroize::Zeroizing;

/// Whether the system can write what the person says, with [`Field::dictate`].
pub fn can_dictate() -> bool {
	system::can_dictate()
}

/// What happens in a field. Who made it reads the rest from the field.
#[derive(Clone, Debug)]
pub enum FieldEvent {
	/// The text is another.
	Changed,
	/// The person is done with it: enter, or the shortcut to send.
	Sent,
	/// Escape, with nothing in the field to close.
	Cancelled,
	Focused,
	Blurred,
	/// The name being written after a trigger started, changed or ended: see [`Field::query`].
	Queried,
	/// A key for the menu that is open: see [`Field::set_menu_open`].
	Menu(MenuKey),
	/// Files or an image that can't be written in the text.
	Pasted(Vec<ClipboardEntry>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
	Up,
	Down,
	/// Right, when the caret has nowhere to go.
	Right,
	Enter,
	Tab,
	Escape,
}

/// A name the person is writing to choose something from a menu, such as `@rec`.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
	pub trigger: char,
	/// What comes after the trigger.
	pub text: String,
	/// Where the trigger is in the window.
	pub bounds: Bounds<Pixels>,
}

struct Options {
	placeholder: SharedString,
	label: Option<SharedString>,
	role: Role,
	size: Pixels,
	line_height: Pixels,
	min_rows: usize,
	max_rows: usize,
	enter_sends: bool,
	is_unbroken: bool,
	triggers: SharedString,
	is_centered: bool,
	has_plain_caret: bool,
	is_disabled: bool,
	is_read_only: bool,
}

/// Whether enter sends in the fields that have [`Field::enter_sends`]. The person can prefer it to
/// break the line there too.
struct EnterSends(bool);

impl Global for EnterSends {}

pub fn set_enter_sends(sends: bool, cx: &mut App) {
	cx.set_global(EnterSends(sends));
}

fn enter_sends(cx: &App) -> bool {
	cx.try_global::<EnterSends>().is_none_or(|sends| sends.0)
}

/// How much a drag selects at once.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
	Character,
	Word,
	Line,
}

struct Drag {
	unit: Unit,
	/// What was selected when it began.
	origin: Range<usize>,
	/// Goes on while the mouse is past the edge.
	scrolling: Option<Task<()>>,
}

/// The last content copied from a field, so that pasting it keeps its mentions.
struct Copied(Content);

impl Global for Copied {}

/// A text field: one line, or as many as it is let grow with [`Field::rows`].
///
/// It paints only the text, so its box is of whoever shows it.
pub struct Field {
	options: Options,
	/// How much bigger than asked the text of the window is.
	scale: f32,
	model: Model,
	layout: Option<Layout>,
	focus: FocusHandle,
	/// Where the text was last painted.
	bounds: Bounds<Pixels>,
	/// Whether a caret where a line wraps is at the end of the row instead of at the next one.
	is_at_row_end: bool,
	/// The column that up and down keep.
	column: Option<Pixels>,
	/// Whether what is selected has an end that moves. With the mouse, macOS waits for an arrow.
	has_direction: bool,
	must_reveal_caret: bool,
	caret_is_on: bool,
	blink: Option<Task<()>>,
	shows_scrollbar: bool,
	scrollbar: Option<Task<()>>,
	drag: Option<Drag>,
	menu_is_open: bool,
	menu_keeps_escape: bool,
	query_has_spaces: bool,
	query: Option<Call>,
	/// Where a name starts that the person doesn't want a menu for.
	dismissed: Option<usize>,
	is_focused: bool,
	killed: Content,
	spoken: Rc<RefCell<Spoken>>,
	_subscriptions: [Subscription; 2],
}

impl EventEmitter<FieldEvent> for Field {}

impl Focusable for Field {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

/// How it is made.
impl Field {
	/// A field of one line, in the size of the searches and the forms.
	pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle().tab_stop(true);
		let subscriptions = [
			cx.on_focus(&focus, window, Self::on_focus),
			cx.on_blur(&focus, window, Self::on_blur),
		];
		Self {
			options: Options {
				placeholder: SharedString::default(),
				label: None,
				role: Role::TextInput,
				size: px(13.),
				line_height: px(16.),
				min_rows: 1,
				max_rows: 1,
				enter_sends: false,
				is_unbroken: false,
				triggers: SharedString::default(),
				is_centered: false,
				has_plain_caret: false,
				is_disabled: false,
				is_read_only: false,
			},
			scale: 1.,
			model: Model::default(),
			layout: None,
			focus,
			bounds: Bounds::default(),
			is_at_row_end: false,
			column: None,
			has_direction: true,
			must_reveal_caret: false,
			caret_is_on: false,
			blink: None,
			shows_scrollbar: false,
			scrollbar: None,
			drag: None,
			menu_is_open: false,
			menu_keeps_escape: false,
			query_has_spaces: false,
			query: None,
			dismissed: None,
			is_focused: false,
			killed: Content::default(),
			spoken: Rc::default(),
			_subscriptions: subscriptions,
		}
	}

	pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
		self.options.placeholder = placeholder.into();
		self
	}

	/// What a screen reader calls it. Without one, it is the placeholder.
	pub fn label(mut self, label: impl Into<SharedString>) -> Self {
		self.options.label = Some(label.into());
		self
	}

	/// What kind of field it is for a screen reader, such as a search.
	pub fn role(mut self, role: Role) -> Self {
		self.options.role = role;
		self
	}

	pub fn type_size(mut self, size: f32, line_height: f32) -> Self {
		self.options.size = px(size);
		self.options.line_height = px(line_height);
		self
	}

	/// It takes `min` rows and grows with its text up to `max`, and then it scrolls. Enter breaks
	/// the line.
	pub fn rows(mut self, min: usize, max: usize) -> Self {
		self.options.min_rows = min.max(1);
		self.options.max_rows = max.max(self.options.min_rows);
		if self.options.max_rows > 1 && self.options.role == Role::TextInput {
			self.options.role = Role::MultilineTextInput;
		}
		self
	}

	/// Enter sends, and shift+enter breaks the line. A field of one line always does.
	pub fn enter_sends(mut self) -> Self {
		self.options.enter_sends = true;
		self
	}

	/// Its text is one line for who reads it, however many it takes here: enter always sends.
	pub fn unbroken(mut self) -> Self {
		self.options.is_unbroken = true;
		self
	}

	/// The characters that open a menu at the start of a word, such as `@/`.
	pub fn triggers(mut self, triggers: impl Into<SharedString>) -> Self {
		self.options.triggers = triggers.into();
		self
	}

	/// For short numbers in a form.
	pub fn centered(mut self) -> Self {
		self.options.is_centered = true;
		self
	}

	/// The caret has the color of the text, for a field where the accent is for what is brought.
	pub fn plain_caret(mut self) -> Self {
		self.options.has_plain_caret = true;
		self
	}

	/// For a password or a key: it shows a dot for each character, and what is written can't be copied,
	/// undone or read, only taken out with [`Field::take_secret`].
	pub fn secret(mut self) -> Self {
		self.options.role = Role::PasswordInput;
		self.model.hide();
		self
	}

	pub fn disabled(mut self, is_disabled: bool) -> Self {
		self.options.is_disabled = is_disabled;
		self.focus = self.focus.tab_stop(!is_disabled);
		self
	}

	pub fn read_only(mut self, is_read_only: bool) -> Self {
		self.options.is_read_only = is_read_only;
		self
	}

	/// What it holds to begin with.
	pub fn text_to_edit(mut self, text: &str) -> Self {
		let content = self.fit(Content::from_text(text));
		self.model.reset(content);
		self
	}
}

/// What the screen reads and changes.
impl Field {
	/// The text, with each mention written out.
	pub fn text(&self) -> String {
		self.model.content().plain()
	}

	/// The text and its mentions, in order.
	pub fn pieces(&self) -> Vec<Piece> {
		self.model.content().pieces()
	}

	pub fn is_empty(&self) -> bool {
		self.model.content().is_empty()
	}

	pub fn has_mentions(&self) -> bool {
		!self.model.content().mentions().is_empty()
	}

	pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
		self.reset(Content::from_text(text), window, cx);
	}

	/// Puts back what [`Field::pieces`] gave. What was written before can't be undone.
	pub fn set_pieces(
		&mut self,
		pieces: impl IntoIterator<Item = Piece>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.reset(Content::from_pieces(pieces), window, cx);
	}

	/// What was written in a [`Field::secret`], which it forgets.
	pub fn take_secret(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Zeroizing<String> {
		let secret = self.model.take_hidden();
		if !secret.is_empty() {
			self.edited_by_app(window, cx);
		}
		secret
	}

	pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.reset(Content::default(), window, cx);
	}

	/// Writes where the caret is, as if it was pasted.
	pub fn insert_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
		self.insert(Content::from_text(text), EditKind::Whole, window, cx);
	}

	/// Puts a mention where the caret is, or where the person was writing its name.
	pub fn insert_mention(
		&mut self,
		mention: Mention,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let range = match &self.query {
			Some(query) => query.range.clone(),
			None => self.model.selection().range(),
		};
		let is_followed_by_space = self.model.text()[range.end..]
			.chars()
			.next()
			.is_some_and(char::is_whitespace);
		let mut pieces = vec![Piece::Mention(mention)];
		if !is_followed_by_space {
			pieces.push(Piece::Text(" ".to_owned()));
		}
		let content = self.fit(Content::from_pieces(pieces));
		if self.model.replace(range, content, EditKind::Whole) {
			if is_followed_by_space {
				let caret = self.model.after(self.model.selection().head);
				self.model.select(Selection::caret(caret));
			}
			self.edited_by_app(window, cx);
		}
	}

	/// The name the person is writing after one of the [`Field::triggers`].
	pub fn query(&self) -> Option<Query> {
		let query = self.query.as_ref()?;
		let name = query.range.start + query.trigger.len_utf8()..query.range.end;
		Some(Query {
			trigger: query.trigger,
			text: self.model.text()[name].to_owned(),
			bounds: self.bounds_of(query.range.start, false)?,
		})
	}

	/// While a menu is open, the keys to go through it and to choose come as [`FieldEvent::Menu`].
	pub fn set_menu_open(&mut self, is_open: bool) {
		self.menu_is_open = is_open;
	}

	/// Escape is for something inside of the menu, and the name stays.
	pub fn set_menu_keeps_escape(&mut self, keeps: bool) {
		self.menu_keeps_escape = keeps;
	}

	/// What is being written may be several words, and ends with the line.
	pub fn set_query_has_spaces(&mut self, has_spaces: bool, cx: &mut Context<Self>) {
		if self.query_has_spaces != has_spaces {
			self.query_has_spaces = has_spaces;
			self.look_for_query(cx);
		}
	}

	/// As if the person wrote one of the [`Field::triggers`], apart from the word before.
	pub fn start_query(&mut self, trigger: char, window: &mut Window, cx: &mut Context<Self>) {
		let before = self.model.text()[..self.model.selection().range().start]
			.chars()
			.next_back();
		let is_apart = before.is_none_or(|c| c.is_whitespace() || c == MENTION);
		let space = if is_apart { "" } else { " " };
		self.insert_text(&format!("{space}{trigger}"), window, cx);
	}

	/// Leaves the name as text, and doesn't ask for a menu again until another starts.
	pub fn end_query(&mut self, cx: &mut Context<Self>) {
		if let Some(query) = self.query.take() {
			self.dismissed = Some(query.range.start);
			cx.emit(FieldEvent::Queried);
			cx.notify();
		}
	}

	/// Starts the dictation of the system in this field, where it has one: see [`can_dictate`].
	pub fn dictate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.focus.focus(window, cx);
		cx.spawn(async |_, _| system::dictate()).detach();
	}

	pub fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		let all = Selection::of(0..self.model.text().len());
		self.has_direction = !system::SELECTIONS_ONLY_GROW;
		self.select(all, window, cx);
		self.must_reveal_caret = false;
	}

	pub fn set_placeholder(
		&mut self,
		placeholder: impl Into<SharedString>,
		cx: &mut Context<Self>,
	) {
		self.options.placeholder = placeholder.into();
		cx.notify();
	}

	pub fn set_disabled(&mut self, is_disabled: bool, window: &mut Window, cx: &mut Context<Self>) {
		if self.options.is_disabled == is_disabled {
			return;
		}
		self.options.is_disabled = is_disabled;
		self.focus = self.focus.clone().tab_stop(!is_disabled);
		if is_disabled && self.focus.is_focused(window) {
			window.blur(cx);
		}
		cx.notify();
	}

	pub fn set_read_only(&mut self, is_read_only: bool, cx: &mut Context<Self>) {
		self.options.is_read_only = is_read_only;
		cx.notify();
	}
}

/// What changes inside.
impl Field {
	fn is_one_line(&self) -> bool {
		self.options.max_rows == 1
	}

	fn can_edit(&self) -> bool {
		!self.options.is_disabled && !self.options.is_read_only
	}

	/// Whether its rows have room for the boxes of the mentions. It is also so from before the
	/// first is chosen, for the text not to move then.
	pub(crate) fn is_roomy(&self) -> bool {
		self.has_mentions() || self.menu_is_open
	}

	/// With mentions the rows leave room for their boxes.
	fn row_height(&self) -> Pixels {
		if self.is_roomy() {
			(self.options.line_height * self.scale + px(6.)).max(chip::chip_height(self.scale))
		} else {
			self.options.line_height * self.scale
		}
	}

	fn fit(&self, content: Content) -> Content {
		// In one line a key would be another, and nobody would see it.
		if self.is_one_line() && !self.model.is_hidden() {
			content.into_one_line()
		} else {
			content
		}
	}

	fn reset(&mut self, content: Content, window: &mut Window, cx: &mut Context<Self>) {
		let content = self.fit(content);
		if *self.model.content() == content && !self.model.is_hidden() {
			return;
		}
		self.model.reset(content);
		self.edited_by_app(window, cx);
	}

	fn insert(
		&mut self,
		content: Content,
		kind: EditKind,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let content = self.fit(content);
		let range = self.model.selection().range();
		if self.model.replace(range, content, kind) {
			self.edited_by_app(window, cx);
		}
	}

	fn edited_by_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		window.notify_text_input_changed(&self.focus);
		self.edited(window, cx);
	}

	fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.column = None;
		self.is_at_row_end = false;
		self.has_direction = true;
		cx.emit(FieldEvent::Changed);
		self.caret_moved(window, cx);
	}

	/// Selects, or moves the caret when both ends are the same.
	fn select(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
		self.is_at_row_end = false;
		self.column = None;
		self.select_from(selection, window, cx);
	}

	/// The same, when who calls it says in which row and column the caret is.
	fn select_from(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
		self.model.select(selection);
		window.notify_text_selection_changed(&self.focus);
		self.caret_moved(window, cx);
	}

	fn caret_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.must_reveal_caret = true;
		self.wake_caret(window, cx);
		self.look_for_query(cx);
		window.invalidate_character_coordinates();
		cx.notify();
	}

	fn look_for_query(&mut self, cx: &mut Context<Self>) {
		let started = self.query.as_ref().filter(|_| self.query_has_spaces);
		let call = match started {
			Some(query) => self.model.call_from(query),
			None => self.model.call(&self.options.triggers),
		};
		let start = call.as_ref().map(|call| call.range.start);
		if self.dismissed.is_some() && self.dismissed != start {
			self.dismissed = None;
		}
		let query = call.filter(|_| self.dismissed.is_none() && self.can_edit());
		if self.query != query {
			self.query = query;
			// Who hears of it asks right away where to put its menu.
			self.layout();
			cx.emit(FieldEvent::Queried);
		}
	}

	/// Leaves the caret on, and starts to blink again after a while.
	fn wake_caret(&mut self, window: &Window, cx: &mut Context<Self>) {
		self.caret_is_on = true;
		self.blink = None;
		if !self.focus.is_focused(window)
			|| !window.is_window_active()
			|| !self.can_edit()
			|| !self.model.selection().is_caret()
			|| cx.reduce_motion()
		{
			return;
		}
		self.blink = Some(cx.spawn(async move |this, cx| {
			let mut turns = 0;
			while system::BLINKS.is_none_or(|most| turns < most) {
				cx.background_executor().timer(system::BLINK).await;
				let blinked = this.update(cx, |field, cx| {
					field.caret_is_on = !field.caret_is_on;
					cx.notify();
				});
				if blinked.is_err() {
					return;
				}
				turns += 1;
			}
		}));
	}

	// Both also come when the window stops being the active one and when it is again.
	fn on_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if !self.is_focused {
			self.is_focused = true;
			if self.is_one_line() && window.last_input_was_keyboard() && self.drag.is_none() {
				self.select_all(window, cx);
			}
			cx.emit(FieldEvent::Focused);
		}
		self.wake_caret(window, cx);
		cx.notify();
	}

	fn on_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.blink = None;
		self.caret_is_on = false;
		if !self.focus.is_focused(window) {
			self.is_focused = false;
			self.drag = None;
			self.model.finish_composing();
			if let (true, Some(layout)) = (self.is_one_line(), self.layout()) {
				layout.scroll_to_start();
			}
			cx.emit(FieldEvent::Blurred);
		}
		cx.notify();
	}

	fn show_scrollbar(&mut self, cx: &mut Context<Self>) {
		self.shows_scrollbar = true;
		self.scrollbar = Some(cx.spawn(async move |this, cx| {
			cx.background_executor()
				.timer(Duration::from_millis(900))
				.await;
			_ = this.update(cx, |field, cx| {
				field.shows_scrollbar = false;
				cx.notify();
			});
		}));
		cx.notify();
	}
}

/// Where things are in the window, as it was last painted.
impl Field {
	/// The layout of the text as it is now, or none before the field is painted once.
	fn layout(&mut self) -> Option<&mut Layout> {
		let layout = self.layout.as_mut()?;
		let shaper = layout.form().shaper.clone();
		layout.sync(
			self.model.content(),
			self.model.revision(),
			self.query.clone(),
			|mention| chip::chip_width(mention, &shaper),
		);
		Some(layout)
	}

	fn caret_row(&mut self) -> Option<RowIx> {
		let (at, at_end) = (self.model.selection().head, self.is_at_row_end);
		Some(self.layout()?.row_of(at, at_end))
	}

	fn bounds_of(&self, at: usize, at_end: bool) -> Option<Bounds<Pixels>> {
		let layout = self.layout.as_ref()?;
		if at > layout.len() {
			return None;
		}
		let row = layout.row_of(at, at_end);
		Some(Bounds {
			origin: self.bounds.origin
				+ Point {
					x: layout.x_of(row, at),
					y: layout.y_of(row, self.bounds.size.height),
				},
			size: gpui::size(layout::CARET_WIDTH, layout.form().row_height),
		})
	}

	/// The offset under a point of the window, and whether it is at the end of a row that wraps.
	fn offset_at(&mut self, position: Point<Pixels>) -> (usize, bool) {
		let inside = position - self.bounds.origin;
		let height = self.bounds.size.height;
		let Some(layout) = self.layout() else {
			return (0, false);
		};
		let row = layout.row_at(inside.y.clamp(px(0.), height - px(1.)), height);
		let at = layout.offset_at(row, inside.x);
		(at, at == layout.range(row).end)
	}

	/// Where a motion goes from an offset.
	fn target(&mut self, motion: Motion, from: usize) -> Target {
		let to = |at| Target {
			at,
			at_row_end: false,
			column: None,
		};
		let text_end = self.model.text().len();
		let line = self.model.line(from);
		let is_rtl = self.layout().is_some_and(|layout| layout.is_rtl(from));
		match motion {
			Motion::Left if is_rtl => to(self.model.after(from)),
			Motion::Right if is_rtl => to(self.model.before(from)),
			Motion::WordLeft if is_rtl => to(self.model.word_after(from)),
			Motion::WordRight if is_rtl => to(self.model.word_before(from)),
			Motion::Left => to(self.model.before(from)),
			Motion::Right => to(self.model.after(from)),
			Motion::WordLeft => to(self.model.word_before(from)),
			Motion::WordRight => to(self.model.word_after(from)),
			Motion::LineStart => to(line.start),
			Motion::LineEnd => to(line.end),
			Motion::LineAbove if from == line.start => {
				to(self.model.line(from.saturating_sub(1)).start)
			}
			Motion::LineAbove => to(line.start),
			Motion::LineBelow if from == line.end => {
				to(self.model.line((from + 1).min(text_end)).end)
			}
			Motion::LineBelow => to(line.end),
			Motion::TextStart => to(0),
			Motion::TextEnd => to(text_end),
			Motion::RowStart | Motion::RowEnd => {
				let at_end = self.is_at_row_end;
				let Some(layout) = self.layout() else {
					return to(from);
				};
				let row = layout.range(layout.row_of(from, at_end));
				if motion == Motion::RowStart {
					to(row.start)
				} else {
					Target {
						at_row_end: true,
						..to(row.end)
					}
				}
			}
			Motion::Up => self.target_row(from, -1),
			Motion::Down => self.target_row(from, 1),
			Motion::PageUp | Motion::PageDown => {
				let page = (self.bounds.size.height / self.row_height()) as isize;
				let rows = (page - 1).max(1);
				self.target_row(
					from,
					if motion == Motion::PageUp {
						-rows
					} else {
						rows
					},
				)
			}
		}
	}

	fn target_row(&mut self, from: usize, rows: isize) -> Target {
		let (at_end, column) = (self.is_at_row_end, self.column);
		let text_end = self.model.text().len();
		let stay = Target {
			at: from,
			at_row_end: at_end,
			column,
		};
		let Some(layout) = self.layout() else {
			return stay;
		};
		let mut row = layout.row_of(from, at_end);
		let column = column.unwrap_or_else(|| layout.x_of(row, from));
		let mut moved = 0;
		while moved < rows.abs() {
			let next = if rows < 0 {
				layout.above(row)
			} else {
				layout.below(row)
			};
			let Some(next) = next else {
				break;
			};
			row = next;
			moved += 1;
		}
		if moved == 0 {
			if !system::LEAVES_BY_THE_EDGES {
				return stay;
			}
			return Target {
				at: if rows < 0 { 0 } else { text_end },
				at_row_end: false,
				column: Some(column),
			};
		}
		let at = layout.offset_at(row, column);
		Target {
			at,
			at_row_end: at == layout.range(row).end,
			column: Some(column),
		}
	}
}

struct Target {
	at: usize,
	at_row_end: bool,
	column: Option<Pixels>,
}

/// The keyboard.
impl Field {
	/// Gives a key to the menu, if there is one open.
	fn give_to_menu(&self, key: MenuKey, cx: &mut Context<Self>) -> bool {
		if self.menu_is_open {
			cx.emit(FieldEvent::Menu(key));
		}
		self.menu_is_open
	}

	fn on_move(
		&mut self,
		&actions::Move(motion): &actions::Move,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let selection = self.model.selection();
		let range = selection.range();
		let is_at_text_end = selection.is_caret() && range.end == self.model.text().len();
		let key = match motion {
			Motion::Up => Some(MenuKey::Up),
			Motion::Down => Some(MenuKey::Down),
			Motion::Right if is_at_text_end => Some(MenuKey::Right),
			_ => None,
		};
		if key.is_some_and(|key| self.give_to_menu(key, cx)) {
			return;
		}
		if !selection.is_caret() && matches!(motion, Motion::Left | Motion::Right) {
			let is_rtl = self
				.layout()
				.is_some_and(|layout| layout.is_rtl(range.start));
			let goes_to_start = (motion == Motion::Left) != is_rtl;
			let at = if goes_to_start {
				range.start
			} else {
				range.end
			};
			self.select(Selection::caret(at), window, cx);
			return;
		}
		let from = match motion {
			Motion::Up | Motion::PageUp | Motion::WordLeft | Motion::RowStart => range.start,
			Motion::Down | Motion::PageDown | Motion::WordRight | Motion::RowEnd => range.end,
			_ => selection.head,
		};
		let target = self.target(motion, from);
		if target.at == selection.head && selection.is_caret() && self.is_one_line() {
			// So that up and down can go through what the screen shows next to the field.
			cx.propagate();
		}
		self.column = target.column;
		self.is_at_row_end = target.at_row_end;
		self.select_from(Selection::caret(target.at), window, cx);
	}

	fn on_select(
		&mut self,
		&actions::Select(motion): &actions::Select,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let mut selection = self.model.selection();
		let range = selection.range();
		let goes_back = matches!(
			motion,
			Motion::Left
				| Motion::Up
				| Motion::WordLeft
				| Motion::RowStart
				| Motion::LineStart
				| Motion::LineAbove
				| Motion::PageUp
				| Motion::TextStart
		);
		if !self.has_direction {
			self.has_direction = true;
			selection = if goes_back {
				Selection {
					anchor: range.end,
					head: range.start,
				}
			} else {
				Selection::of(range.clone())
			};
		}
		let goes_to_edge = matches!(
			motion,
			Motion::RowStart
				| Motion::RowEnd
				| Motion::LineStart
				| Motion::LineEnd
				| Motion::TextStart
				| Motion::TextEnd
		);
		let target = self.target(motion, selection.head);
		let mut anchor = selection.anchor;
		if system::SELECTIONS_ONLY_GROW && goes_to_edge {
			anchor = if goes_back { range.end } else { range.start };
		}
		self.column = target.column;
		self.is_at_row_end = target.at_row_end;
		let selection = Selection {
			anchor,
			head: target.at,
		};
		self.select_from(selection, window, cx);
		self.keep_selected(cx);
	}

	fn on_select_all(
		&mut self,
		_: &actions::SelectAll,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.select_all(window, cx);
		self.keep_selected(cx);
	}

	fn on_scroll(
		&mut self,
		&actions::Scroll(to): &actions::Scroll,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let height = self.bounds.size.height;
		let page = height - self.row_height();
		let Some(layout) = self.layout() else {
			return cx.propagate();
		};
		let scrolled = match to {
			ScrollTo::Start => layout.scroll_to_start(),
			ScrollTo::End => layout.scroll_to_end(height),
			ScrollTo::PageAbove => layout.scroll(-page, height),
			ScrollTo::PageBelow => layout.scroll(page, height),
		};
		if scrolled {
			self.show_scrollbar(cx);
		} else {
			cx.propagate();
		}
	}

	fn on_erase(
		&mut self,
		&actions::Erase(motion): &actions::Erase,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if !self.can_edit() {
			return;
		}
		let selection = self.model.selection();
		let mut range = selection.range();
		if range.is_empty() {
			let caret = selection.head;
			let mut target = self.target(motion, caret).at;
			if target == caret {
				// At the edge of a row or a line, it joins it with the one next to it.
				target = match motion {
					Motion::RowStart | Motion::LineStart => self.model.before(caret),
					Motion::RowEnd | Motion::LineEnd => self.model.after(caret),
					_ => caret,
				};
			}
			range = caret.min(target)..caret.max(target);
		}
		if motion == Motion::LineEnd && !range.is_empty() && !self.model.is_hidden() {
			self.killed = self.model.content().slice(range.clone());
		}
		if self
			.model
			.replace(range, Content::default(), EditKind::Erased)
		{
			self.edited_by_app(window, cx);
		}
	}

	fn on_yank(&mut self, _: &actions::Yank, window: &mut Window, cx: &mut Context<Self>) {
		if self.can_edit() {
			self.insert(self.killed.clone(), EditKind::Whole, window, cx);
		}
	}

	fn on_transpose(
		&mut self,
		_: &actions::Transpose,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let caret = self.model.selection().head;
		let can_edit = self.can_edit() && !self.model.is_hidden();
		if !can_edit || !self.model.selection().is_caret() {
			return;
		}
		// At the end of a line it swaps the two before the caret.
		let end = if caret == self.model.line(caret).end {
			caret
		} else {
			self.model.after(caret)
		};
		let middle = self.model.before(end);
		let start = self.model.before(middle);
		if start < self.model.line(end).start || start == middle || middle == end {
			return;
		}
		let mut swapped = self.model.content().slice(middle..end);
		swapped.push(&self.model.content().slice(start..middle));
		if self.model.replace(start..end, swapped, EditKind::Whole) {
			self.edited_by_app(window, cx);
		}
	}

	fn on_undo(&mut self, _: &actions::Undo, window: &mut Window, cx: &mut Context<Self>) {
		if self.can_edit() && self.model.undo() {
			self.edited_by_app(window, cx);
		} else {
			// The key may undo something else, outside what is written.
			cx.propagate();
		}
	}

	fn on_redo(&mut self, _: &actions::Redo, window: &mut Window, cx: &mut Context<Self>) {
		if self.can_edit() && self.model.redo() {
			self.edited_by_app(window, cx);
		}
	}

	fn on_enter(&mut self, _: &actions::Enter, window: &mut Window, cx: &mut Context<Self>) {
		if self.model.finish_composing() {
			cx.notify();
		} else if self.give_to_menu(MenuKey::Enter, cx) {
		} else if self.is_one_line() || !self.can_edit() {
			cx.emit(FieldEvent::Sent);
			// A form can also do something with enter.
			cx.propagate();
		} else if self.options.is_unbroken || (self.options.enter_sends && enter_sends(cx)) {
			cx.emit(FieldEvent::Sent);
		} else {
			self.insert(Content::from_text("\n"), EditKind::Typed, window, cx);
		}
	}

	fn on_newline(&mut self, _: &actions::Newline, window: &mut Window, cx: &mut Context<Self>) {
		if self.is_one_line() || self.options.is_unbroken {
			self.on_enter(&actions::Enter, window, cx);
		} else if self.can_edit() {
			self.insert(Content::from_text("\n"), EditKind::Typed, window, cx);
		}
	}

	fn on_open_line(&mut self, _: &actions::OpenLine, window: &mut Window, cx: &mut Context<Self>) {
		if self.is_one_line() || self.options.is_unbroken || !self.can_edit() {
			return;
		}
		self.insert(Content::from_text("\n"), EditKind::Typed, window, cx);
		let caret = self.model.before(self.model.selection().head);
		self.select(Selection::caret(caret), window, cx);
	}

	fn on_send(&mut self, _: &actions::Send, _: &mut Window, cx: &mut Context<Self>) {
		self.model.finish_composing();
		cx.emit(FieldEvent::Sent);
	}

	fn on_cancel(&mut self, _: &actions::Cancel, _: &mut Window, cx: &mut Context<Self>) {
		if self.give_to_menu(MenuKey::Escape, cx) {
			if !self.menu_keeps_escape {
				self.end_query(cx);
			}
			return;
		}
		cx.emit(FieldEvent::Cancelled);
		// A window or a menu around the field can also close with it.
		cx.propagate();
	}

	fn on_tab(&mut self, _: &actions::Tab, _: &mut Window, cx: &mut Context<Self>) {
		if !self.give_to_menu(MenuKey::Tab, cx) {
			cx.propagate();
		}
	}

	fn on_show_characters(
		&mut self,
		_: &actions::ShowCharacters,
		window: &mut Window,
		_: &mut Context<Self>,
	) {
		if self.can_edit() {
			window.show_character_palette();
		}
	}
}

/// The clipboard.
impl Field {
	fn on_copy(&mut self, _: &actions::Copy, _: &mut Window, cx: &mut Context<Self>) {
		if !self.copy(cx) {
			cx.propagate();
		}
	}

	fn on_cut(&mut self, _: &actions::Cut, window: &mut Window, cx: &mut Context<Self>) {
		if self.copy(cx) && self.can_edit() {
			let range = self.model.selection().range();
			self.model
				.replace(range, Content::default(), EditKind::Whole);
			self.edited_by_app(window, cx);
		}
	}

	fn copy(&mut self, cx: &mut Context<Self>) -> bool {
		let range = self.model.selection().range();
		if range.is_empty() || self.model.is_hidden() {
			return false;
		}
		let content = self.model.content().slice(range);
		cx.write_to_clipboard(ClipboardItem::new_string(content.plain()));
		cx.set_global(Copied(content));
		true
	}

	fn on_paste(&mut self, _: &actions::Paste, window: &mut Window, cx: &mut Context<Self>) {
		if let Some(item) = cx.read_from_clipboard() {
			self.take_pasted(item, window, cx);
		}
	}

	fn take_pasted(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
		if !self.can_edit() {
			return;
		}
		let text: Zeroizing<String> = item
			.entries()
			.iter()
			.filter_map(|entry| match entry {
				ClipboardEntry::String(text) => Some(text.text().as_str()),
				_ => None,
			})
			.collect::<String>()
			.into();
		let has_files = item
			.entries()
			.iter()
			.any(|entry| matches!(entry, ClipboardEntry::ExternalPaths(_)));
		// Copied files also bring their names as text, which is all a field of one line can take.
		if text.is_empty() || (has_files && !self.is_one_line()) {
			let rest: Vec<_> = item
				.into_entries()
				.filter(|entry| !matches!(entry, ClipboardEntry::String(_)))
				.collect();
			if !rest.is_empty() {
				cx.emit(FieldEvent::Pasted(rest));
			}
			return;
		}
		let copied = cx
			.try_global::<Copied>()
			.filter(|copied| copied.0.plain() == *text)
			.map(|copied| copied.0.clone());
		let content = copied.unwrap_or_else(|| Content::from_text(&text));
		self.insert(content, EditKind::Whole, window, cx);
	}

	/// On Linux, what is selected can be pasted elsewhere with the middle button.
	fn keep_selected(&self, cx: &App) {
		let range = self.model.selection().range();
		if !range.is_empty() && !self.model.is_hidden() {
			system::keep_selected(|| self.model.content().plain_in(range), cx);
		}
	}
}

/// The mouse.
impl Field {
	fn on_press(
		&mut self,
		position: Point<Pixels>,
		clicks: usize,
		extends: bool,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		window.focus(&self.focus, cx);
		let (at, at_row_end) = self.offset_at(position);
		self.column = None;
		self.is_at_row_end = at_row_end;
		let unit = match clicks {
			0 | 1 => Unit::Character,
			2 => Unit::Word,
			_ => Unit::Line,
		};
		let origin = if extends {
			let selection = self.model.selection();
			selection.anchor..selection.anchor
		} else {
			self.unit_at(unit, at)
		};
		self.drag = Some(Drag {
			unit,
			origin,
			scrolling: None,
		});
		self.drag_to(position, window, cx);
	}

	fn unit_at(&self, unit: Unit, at: usize) -> Range<usize> {
		match unit {
			Unit::Character => at..at,
			Unit::Word => self.model.word_at(at),
			Unit::Line => self.model.whole_line(at),
		}
	}

	fn drag_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
		let Some(Drag { unit, origin, .. }) = &self.drag else {
			return;
		};
		let (unit, origin) = (*unit, origin.clone());
		let (at, at_row_end) = self.offset_at(position);
		let under = self.unit_at(unit, at);
		let selection = if under.start < origin.start {
			Selection {
				anchor: origin.end,
				head: under.start,
			}
		} else {
			Selection {
				anchor: origin.start,
				head: under.end.max(origin.end),
			}
		};
		self.is_at_row_end = at_row_end && unit == Unit::Character;
		self.has_direction = selection.is_caret() || !system::SELECTIONS_ONLY_GROW;
		if selection != self.model.selection() || selection.is_caret() {
			self.select_from(selection, window, cx);
			// What is under the mouse is seen already, and past the edge it scrolls little by
			// little.
			self.must_reveal_caret = false;
		}
	}

	fn on_drag(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
		self.drag_to(position, window, cx);
		let past = self.past_the_edge(position);
		let Some(drag) = &mut self.drag else {
			return;
		};
		if past == Point::default() {
			drag.scrolling = None;
		} else if drag.scrolling.is_none() {
			drag.scrolling = Some(cx.spawn_in(window, async move |this, cx| {
				while let Ok(true) = this.update_in(cx, |field, window, cx| {
					let position = window.mouse_position();
					let scrolled = field.scroll_past(position, cx);
					if scrolled {
						field.drag_to(position, window, cx);
					}
					scrolled
				}) {
					cx.background_executor()
						.timer(Duration::from_millis(16))
						.await;
				}
			}));
		}
	}

	/// How far a point is from the text, in the directions it can scroll.
	fn past_the_edge(&self, position: Point<Pixels>) -> Point<Pixels> {
		let bounds = self.bounds;
		let past = |at: Pixels, start: Pixels, end: Pixels| {
			(at - start).min(px(0.)) + (at - end).max(px(0.))
		};
		if self.is_one_line() {
			Point {
				x: past(position.x, bounds.left(), bounds.right()),
				y: px(0.),
			}
		} else {
			Point {
				x: px(0.),
				y: past(position.y, bounds.top(), bounds.bottom()),
			}
		}
	}

	/// Scrolls a little towards a point, faster the further it is.
	fn scroll_past(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
		let past = self.past_the_edge(position);
		let step = |past: Pixels| (past / 6.).clamp(px(-24.), px(24.));
		let height = self.bounds.size.height;
		let Some(layout) = self.layout() else {
			return false;
		};
		let scrolled = layout.scroll(step(past.y), height) | layout.scroll_sideways(step(past.x));
		if scrolled {
			cx.notify();
		}
		scrolled
	}

	fn on_release(&mut self, cx: &mut Context<Self>) {
		if self.drag.take().is_some() {
			self.keep_selected(cx);
		}
	}

	fn on_middle_press(
		&mut self,
		position: Point<Pixels>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let Some(text) = system::selected_elsewhere(cx).filter(|_| self.can_edit()) else {
			return;
		};
		window.focus(&self.focus, cx);
		let (at, _) = self.offset_at(position);
		self.model.select(Selection::caret(at));
		self.insert(Content::from_text(&text), EditKind::Whole, window, cx);
	}

	fn on_wheel(&mut self, delta: Point<Pixels>, cx: &mut Context<Self>) -> bool {
		let height = self.bounds.size.height;
		let is_one_line = self.is_one_line();
		let Some(layout) = self.layout() else {
			return false;
		};
		if is_one_line {
			let scrolled = layout.scroll_sideways(-delta.x);
			if scrolled {
				cx.notify();
			}
			return scrolled;
		}
		if delta.y == px(0.) || !layout.scrolls(height) {
			return false;
		}
		// At the edge it still takes the wheel, so that what is around doesn't start to move.
		layout.scroll(-delta.y, height);
		self.show_scrollbar(cx);
		true
	}
}

/// A box where a click anywhere is for the field. Who shows it gives it its look, and puts the
/// field in it with what goes at its sides.
pub fn field_area(field: &Entity<Field>, cx: &App) -> Div {
	if field.read(cx).options.is_disabled {
		return div();
	}
	let press = |field: Entity<Field>| {
		move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
			element::press(&field, event, window, cx);
		}
	};
	div()
		.cursor(CursorStyle::IBeam)
		.on_mouse_down(MouseButton::Left, press(field.clone()))
		.on_mouse_down(MouseButton::Middle, press(field.clone()))
}

impl Field {
	/// What a screen reader asks for.
	fn hear(
		act: fn(&mut Self, &ActionData, &mut Window, &mut Context<Self>),
		cx: &Context<Self>,
	) -> impl FnMut(Option<&ActionData>, &mut Window, &mut App) + 'static {
		let field = cx.weak_entity();
		move |data, window, cx| {
			if let Some(data) = data {
				_ = field.update(cx, |field, cx| act(field, data, window, cx));
			}
		}
	}
}

impl Render for Field {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let options = &self.options;
		let label = options.label.clone().unwrap_or(options.placeholder.clone());
		let is_disabled = options.is_disabled;
		let field = div()
			.id(("field", cx.entity_id()))
			.w_full()
			.min_w_0()
			.key_context(actions::CONTEXT)
			.role(options.role)
			.aria_label(label)
			.when(!options.placeholder.is_empty(), |field| {
				field.aria_placeholder(options.placeholder.clone())
			})
			.when(!is_disabled, |field| field.cursor(CursorStyle::IBeam))
			.child(FieldElement::new(cx.entity()));
		if is_disabled {
			return field;
		}
		let field = field
			.track_focus(&self.focus)
			.on_action(cx.listener(Self::on_move))
			.on_action(cx.listener(Self::on_select))
			.on_action(cx.listener(Self::on_select_all))
			.on_action(cx.listener(Self::on_scroll))
			.on_action(cx.listener(Self::on_erase))
			.on_action(cx.listener(Self::on_yank))
			.on_action(cx.listener(Self::on_transpose))
			.on_action(cx.listener(Self::on_open_line))
			.on_action(cx.listener(Self::on_undo))
			.on_action(cx.listener(Self::on_redo))
			.on_action(cx.listener(Self::on_cut))
			.on_action(cx.listener(Self::on_copy))
			.on_action(cx.listener(Self::on_paste))
			.on_action(cx.listener(Self::on_enter))
			.on_action(cx.listener(Self::on_newline))
			.on_action(cx.listener(Self::on_send))
			.on_action(cx.listener(Self::on_cancel))
			.on_action(cx.listener(Self::on_tab))
			.on_action(cx.listener(Self::on_show_characters));
		if !window.is_a11y_active() {
			return field;
		}
		let spoken = self.spoken.clone();
		field
			.a11y_synthetic_children(move |builder| spoken.borrow_mut().write(builder))
			.on_a11y_action(
				AccessibleAction::SetTextSelection,
				Self::hear(Self::on_spoken_selection, cx),
			)
			.on_a11y_action(
				AccessibleAction::ReplaceSelectedText,
				Self::hear(Self::on_spoken_text, cx),
			)
			.on_a11y_action(
				AccessibleAction::SetValue,
				Self::hear(Self::on_spoken_value, cx),
			)
	}
}
