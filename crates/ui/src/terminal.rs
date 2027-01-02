//! A terminal: a grid of cells painted exactly, and what the person does on it.
//!
//! It runs nothing. It paints a [`TerminalPicture`] given to it and tells what the person did with
//! [`TerminalInput`]s, for whoever owns the program behind to pass on.

mod boxes;
#[cfg(test)]
mod tests;

use std::{ops::Range, sync::Arc, time::Duration};

use gpui::{
	App, BorderStyle, Bounds, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
	EventEmitter, FocusHandle, Focusable, Font, FontFeatures, FontStyle, FontWeight,
	HitboxBehavior, Hsla, KeyDownEvent, Modifiers, ModifiersChangedEvent, MouseButton,
	MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent, SharedString,
	Subscription, Task, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div,
	fill, outline, point, prelude::*, px, rgb, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
	ActiveTheme, Theme,
	code_look::{code_font, code_scale, code_size},
	field::actions as field_actions,
	markdown::links::{self, Target},
};

/// How tall a row is while the code has the size it is drawn with.
const LINE: f32 = 19.;
const PADDING_X: f32 = 16.;
const PADDING_Y: f32 = 12.;
/// A program can pile marks on one character without end; no more than these are painted.
const MARKS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermColor {
	/// The ground's or the text's own, by where it is used.
	#[default]
	Default,
	/// One of the 16 every program can name.
	Named(u8),
	/// One of the 256.
	Indexed(u8),
	Rgb(u8, u8, u8),
}

/// A piece of a line with one look: one character per cell, or a single wide or marked one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TermRun<'a> {
	pub column: u16,
	pub cells: u16,
	pub text: &'a str,
	pub foreground: TermColor,
	pub background: TermColor,
	pub bold: bool,
	pub dim: bool,
	pub italic: bool,
	pub underline: bool,
	pub curly: bool,
	pub strikeout: bool,
	pub inverse: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermCursorShape {
	Block,
	Underline,
	Beam,
	Hollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermCursor {
	pub column: u16,
	pub row: u16,
	pub cells: u16,
	pub shape: TermCursorShape,
}

/// What is selected, as (column, row), ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermSelection {
	pub start: (u16, u16),
	pub end: (u16, u16),
	pub block: bool,
}

/// A link under the pointer: where it goes and its cells, as (row, first column, past the last).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermLink {
	pub url: String,
	pub spans: Vec<(u16, u16, u16)>,
}

/// What a terminal shows at one moment.
pub trait TerminalPicture: 'static {
	fn columns(&self) -> u16;
	fn rows(&self) -> u16;
	fn runs(&self, row: u16) -> impl Iterator<Item = TermRun<'_>>;
	fn cursor(&self) -> Option<TermCursor>;
	fn selection(&self) -> Option<TermSelection>;
	fn link_at(&self, column: u16, row: u16) -> Option<TermLink>;
	/// The program wants the mouse for itself.
	fn wants_mouse(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermMouseAction {
	Press,
	Release,
	Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermSelectBy {
	Cell,
	Word,
	Line,
	Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TerminalInput {
	/// A key that types nothing by itself, or with modifiers.
	Key {
		name: String,
		text: Option<String>,
		control: bool,
		alt: bool,
		shift: bool,
	},
	Text(String),
	Paste(String),
	/// The person wants what is selected in the clipboard.
	Copy,
	/// Only sent when the picture says the program wants the mouse.
	Mouse {
		action: TermMouseAction,
		button: Option<MouseButton>,
		column: u16,
		row: u16,
		control: bool,
		alt: bool,
		shift: bool,
	},
	/// Positive towards the history.
	Wheel {
		lines: i32,
		column: u16,
		row: u16,
		control: bool,
		alt: bool,
		shift: bool,
	},
	/// `start` begins a selection; without it the selection reaches here. A row outside the
	/// screen asks to scroll towards it.
	Select {
		column: u16,
		row: i32,
		right_half: bool,
		start: Option<TermSelectBy>,
	},
	/// The size that fits, in cells, and the size of a cell in pixels.
	Resize {
		columns: u16,
		rows: u16,
		cell_width: u16,
		cell_height: u16,
	},
	Focus(bool),
	/// An address of the web or of mail, as it was shown before.
	OpenLink(String),
}

/// Where the cells are, as last laid out.
#[derive(Clone, Copy, Default, PartialEq)]
struct Grid {
	origin: Point<Pixels>,
	cell: Pixels,
	line: f32,
	columns: u16,
	rows: u16,
}

impl Grid {
	/// The column, the row (which may be outside) and the half of the cell under `at`.
	fn place(&self, at: Point<Pixels>) -> (u16, i32, bool) {
		let x = f32::from(at.x - self.origin.x) / f32::from(self.cell).max(1.);
		let row = (f32::from(at.y - self.origin.y) / self.line.max(1.)).floor() as i32;
		let column = (x.floor().max(0.) as u16).min(self.columns.saturating_sub(1));
		let right = x - f32::from(column) >= 0.5;
		(column, row, right)
	}

	fn cell_bounds(&self, column: u16, row: u16, cells: u16) -> Bounds<Pixels> {
		Bounds::new(
			point(
				self.origin.x + self.cell * f32::from(column),
				self.origin.y + px(self.line) * f32::from(row),
			),
			size(self.cell * f32::from(cells), px(self.line)),
		)
	}
}

enum Drag {
	Selecting,
	/// The program has the mouse until this button is let go.
	Program(MouseButton),
}

pub struct TerminalView<P: TerminalPicture> {
	picture: Option<Arc<P>>,
	focus: FocusHandle,
	grid: Grid,
	/// What an input method is composing.
	composing: Option<String>,
	drag: Option<Drag>,
	/// While a selection is dragged past an edge.
	scrolling: Option<Task<()>>,
	pointer: Option<Point<Pixels>>,
	hovered: Option<TermLink>,
	/// Wheel movement not yet worth a line.
	wheel: f32,
	_subscriptions: [Subscription; 3],
}

impl<P: TerminalPicture> EventEmitter<TerminalInput> for TerminalView<P> {}

impl<P: TerminalPicture> Focusable for TerminalView<P> {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl<P: TerminalPicture> TerminalView<P> {
	pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let focus = cx.focus_handle().tab_stop(true);
		let subscriptions = [
			cx.on_focus(&focus, window, |_, _, cx| {
				cx.emit(TerminalInput::Focus(true));
				cx.notify();
			}),
			cx.on_blur(&focus, window, |_, _, cx| {
				cx.emit(TerminalInput::Focus(false));
				cx.notify();
			}),
			cx.observe_window_activation(window, |_, _, cx| cx.notify()),
		];
		Self {
			picture: None,
			focus,
			grid: Grid::default(),
			composing: None,
			drag: None,
			scrolling: None,
			pointer: None,
			hovered: None,
			wheel: 0.,
			_subscriptions: subscriptions,
		}
	}

	pub fn set_picture(&mut self, picture: P, cx: &mut Context<Self>) {
		// The link under a still pointer may have moved away.
		if self.hovered.is_some() {
			self.hovered = self.pointer.and_then(|at| self.link_at(&picture, at));
		}
		self.picture = Some(Arc::new(picture));
		cx.notify();
	}

	/// The link there, with what would be opened as its address. A program writes it, so it is
	/// worth no more than one of an agent.
	fn link_at(&self, picture: &P, at: Point<Pixels>) -> Option<TermLink> {
		let (column, row, _) = self.grid.place(at);
		let link = picture.link_at(column, u16::try_from(row).ok()?)?;
		match links::web(&link.url)? {
			Target::Web(url) => Some(TermLink {
				url: url.to_string(),
				..link
			}),
			Target::File { .. } => None,
		}
	}

	fn wants_mouse(&self) -> bool {
		self.picture
			.as_ref()
			.is_some_and(|picture| picture.wants_mouse())
	}

	fn laid_out(&mut self, grid: Grid, scale: f32, cx: &mut Context<Self>) {
		let size = |grid: &Grid| (grid.columns, grid.rows, grid.cell, grid.line);
		let resized = size(&grid) != size(&self.grid);
		self.grid = grid;
		if resized {
			let pixels = |value: f32| (value * scale).round() as u16;
			cx.emit(TerminalInput::Resize {
				columns: grid.columns,
				rows: grid.rows,
				cell_width: pixels(f32::from(grid.cell)),
				cell_height: pixels(grid.line),
			});
		}
	}

	fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
		// An input method owns the keys while it composes.
		if self.composing.is_some() {
			return;
		}
		let keystroke = &event.keystroke;
		let Modifiers {
			control,
			alt,
			shift,
			platform,
			..
		} = keystroke.modifiers;
		let mac = cfg!(target_os = "macos");
		let name = keystroke.key.as_str();

		let (copy, paste) = if mac {
			(
				platform && !control && name == "c",
				platform && !control && name == "v",
			)
		} else {
			(
				control && shift && name == "c",
				(control && shift && name == "v") || (shift && name == "insert"),
			)
		};
		if copy {
			cx.emit(TerminalInput::Copy);
		} else if paste {
			if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
				cx.emit(TerminalInput::Paste(text));
			}
		} else if platform {
			// The app's own shortcuts.
			return;
		} else if let Some(text) = &keystroke.key_char
			&& event.is_held
			&& !control
			&& !alt
			&& name.chars().count() == 1
		{
			// A held key repeats: left to the system, macOS would offer accents instead.
			cx.emit(TerminalInput::Text(text.clone()));
		} else {
			let named =
				matches!(
					name,
					"enter"
						| "tab"
						| "backspace"
						| "escape"
						| "up"
						| "down"
						| "left"
						| "right"
						| "home"
						| "end"
						| "pageup"
						| "pagedown"
						| "insert"
						| "delete"
				) || (name.len() > 1 && name.starts_with('f') && name[1..].parse::<u8>().is_ok());
			let single = name.chars().count() == 1 || name == "space";
			// On macOS option composes characters, so it is left to the input method.
			if !(named || single && (control || alt && !mac)) {
				return;
			}
			cx.emit(TerminalInput::Key {
				name: name.to_string(),
				text: keystroke.key_char.clone(),
				control,
				alt,
				shift,
			});
		}
		cx.stop_propagation();
	}

	fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		window.focus(&self.focus, cx);
		let (column, row, right_half) = self.grid.place(event.position);
		if row < 0 || row >= i32::from(self.grid.rows) {
			return;
		}
		let Modifiers {
			control,
			alt,
			shift,
			..
		} = event.modifiers;
		if event.button == MouseButton::Left && event.modifiers.secondary(cx) {
			// A click only opens what was already in sight; if nothing was, now it is.
			let shown = self.hovered.take();
			self.pointer = Some(event.position);
			self.hover(event.modifiers, cx);
			if let Some(link) = &self.hovered {
				if shown.as_ref() == Some(link) {
					cx.emit(TerminalInput::OpenLink(link.url.clone()));
				}
				return;
			}
		}
		if self.wants_mouse() && !shift {
			self.drag = Some(Drag::Program(event.button));
			cx.emit(TerminalInput::Mouse {
				action: TermMouseAction::Press,
				button: Some(event.button),
				column,
				row: row as u16,
				control,
				alt,
				shift,
			});
		} else if event.button == MouseButton::Left {
			let extends = shift && !self.wants_mouse() && event.click_count == 1;
			let by = match event.click_count {
				_ if alt => TermSelectBy::Block,
				2 => TermSelectBy::Word,
				count if count >= 3 => TermSelectBy::Line,
				_ => TermSelectBy::Cell,
			};
			self.drag = Some(Drag::Selecting);
			cx.emit(TerminalInput::Select {
				column,
				row,
				right_half,
				start: (!extends).then_some(by),
			});
		}
	}

	/// Every move of the pointer in the window, so a drag goes on outside.
	fn mouse_move(
		&mut self,
		event: &MouseMoveEvent,
		inside: bool,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.pointer = inside.then_some(event.position);
		self.hover(event.modifiers, cx);
		// The button was let go where nothing told us.
		if event.pressed_button.is_none() && self.drag.is_some() {
			self.release(event.position, event.modifiers, cx);
		}
		let (column, row, _) = self.grid.place(event.position);
		let visible = row.clamp(0, i32::from(self.grid.rows.saturating_sub(1))) as u16;
		let button = match self.drag {
			Some(Drag::Selecting) => {
				self.select_to(event.position, window, cx);
				return;
			}
			Some(Drag::Program(button)) => Some(button),
			None if inside && self.wants_mouse() && !event.modifiers.shift => None,
			None => return,
		};
		cx.emit(TerminalInput::Mouse {
			action: TermMouseAction::Move,
			button,
			column,
			row: visible,
			control: event.modifiers.control,
			alt: event.modifiers.alt,
			shift: event.modifiers.shift,
		});
	}

	fn select_to(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
		let (column, row, right_half) = self.grid.place(at);
		cx.emit(TerminalInput::Select {
			column,
			row,
			right_half,
			start: None,
		});
		if (0..i32::from(self.grid.rows)).contains(&row) {
			self.scrolling = None;
			return;
		}
		// Past an edge the history keeps coming while the pointer stays still.
		self.scrolling = Some(cx.spawn_in(window, async move |view, cx| {
			cx.background_executor()
				.timer(Duration::from_millis(50))
				.await;
			view.update_in(cx, |view, window, cx| {
				if matches!(view.drag, Some(Drag::Selecting)) {
					view.select_to(at, window, cx);
				}
			})
			.ok();
		}));
	}

	fn release(&mut self, at: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) {
		self.scrolling = None;
		let Some(Drag::Program(button)) = self.drag.take() else {
			return;
		};
		let (column, row, _) = self.grid.place(at);
		cx.emit(TerminalInput::Mouse {
			action: TermMouseAction::Release,
			button: Some(button),
			column,
			row: row.clamp(0, i32::from(self.grid.rows.saturating_sub(1))) as u16,
			control: modifiers.control,
			alt: modifiers.alt,
			shift: modifiers.shift,
		});
	}

	fn hover(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
		let link = self
			.pointer
			.filter(|_| modifiers.secondary(cx))
			.and_then(|at| self.link_at(self.picture.as_ref()?, at));
		if link != self.hovered {
			self.hovered = link;
			cx.notify();
		}
	}

	fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
		let line = self.grid.line.max(1.);
		self.wheel += f32::from(event.delta.pixel_delta(px(line)).y);
		let lines = (self.wheel / line).trunc();
		self.wheel -= lines * line;
		cx.stop_propagation();
		if lines == 0. {
			return;
		}
		let (column, row, _) = self.grid.place(event.position);
		cx.emit(TerminalInput::Wheel {
			lines: lines as i32,
			column,
			row: row.clamp(0, i32::from(self.grid.rows.saturating_sub(1))) as u16,
			control: event.modifiers.control,
			alt: event.modifiers.alt,
			shift: event.modifiers.shift,
		});
	}
}

impl<P: TerminalPicture> EntityInputHandler for TerminalView<P> {
	fn text_for_range(
		&mut self,
		_: Range<usize>,
		_: &mut Option<Range<usize>>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<String> {
		None
	}

	fn selected_text_range(
		&mut self,
		_: bool,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<UTF16Selection> {
		let end = self
			.composing
			.as_ref()
			.map_or(0, |text| text.encode_utf16().count());
		Some(UTF16Selection {
			range: end..end,
			reversed: false,
		})
	}

	fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
		self.composing
			.as_ref()
			.map(|text| 0..text.encode_utf16().count())
	}

	fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		self.composing = None;
		cx.notify();
	}

	fn paste(&mut self, item: gpui::ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
		if let Some(text) = item.text() {
			cx.emit(TerminalInput::Paste(text));
		}
	}

	fn replace_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		text: &str,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.composing = None;
		if !text.is_empty() {
			cx.emit(TerminalInput::Text(text.to_string()));
		}
		cx.notify();
	}

	fn replace_and_mark_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		text: &str,
		_: Option<Range<usize>>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.composing = (!text.is_empty()).then(|| text.to_string());
		cx.notify();
	}

	fn bounds_for_range(
		&mut self,
		_: Range<usize>,
		_: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Bounds<Pixels>> {
		let cursor = self.picture.as_ref()?.cursor();
		let (column, row) = cursor.map_or((0, 0), |cursor| (cursor.column, cursor.row));
		Some(self.grid.cell_bounds(column, row, 1))
	}

	fn character_index_for_point(
		&mut self,
		_: Point<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<usize> {
		None
	}
}

/// What a screen reader is told of it: the lines in sight, without the empty ones at the end.
fn written(picture: &impl TerminalPicture) -> String {
	let mut text = String::new();
	for row in 0..picture.rows() {
		let mut column = 0;
		for run in picture.runs(row) {
			let gap = run.column.saturating_sub(column);
			text.extend(std::iter::repeat_n(' ', gap.into()));
			text.push_str(run.text);
			column = run.column + run.cells;
		}
		text.truncate(text.trim_end_matches(' ').len());
		text.push('\n');
	}
	text.truncate(text.trim_end().len());
	text
}

impl<P: TerminalPicture> Render for TerminalView<P> {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let view = cx.entity();
		let painted = view.clone();
		let link = self.hovered.as_ref().zip(self.pointer);
		let hint = link.map(|(link, at)| Target::Web(link.url.clone().into()).hint(at, cx));
		let read = self.picture.as_ref().filter(|_| window.is_a11y_active());
		let read = read.map(|picture| written(&**picture));
		div()
			.id("terminal")
			.role(Role::Terminal)
			.aria_label("Terminal")
			.when_some(read, |terminal, read| terminal.aria_value(read))
			.size_full()
			.overflow_hidden()
			.track_focus(&self.focus)
			.key_context("Terminal")
			.on_key_down(cx.listener(Self::key_down))
			// The menu of the system asks with the actions of a field.
			.on_action(cx.listener(|_, _: &field_actions::Copy, _, cx| {
				cx.emit(TerminalInput::Copy);
			}))
			.on_action(cx.listener(|_, _: &field_actions::Paste, _, cx| {
				if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
					cx.emit(TerminalInput::Paste(text));
				}
			}))
			.on_modifiers_changed(cx.listener(|view, event: &ModifiersChangedEvent, _, cx| {
				view.hover(event.modifiers, cx);
			}))
			.on_any_mouse_down(cx.listener(Self::mouse_down))
			.on_scroll(cx.listener(Self::scroll))
			.child(
				canvas(
					move |bounds, window, cx| {
						let cell = cell_width(window);
						let line = (LINE * code_scale()).round();
						let width = f32::from(bounds.size.width) - 2. * PADDING_X;
						let height = f32::from(bounds.size.height) - 2. * PADDING_Y;
						let grid = Grid {
							// Only the lines: letters go at any fraction of a pixel.
							origin: point(
								window.text_left(bounds) + px(PADDING_X),
								window.pixel_snap_point(bounds.origin).y + px(PADDING_Y),
							),
							cell,
							line,
							columns: (width / f32::from(cell)).floor().max(2.) as u16,
							rows: (height / line).floor().max(1.) as u16,
						};
						let scale = window.scale_factor();
						view.update(cx, |view, cx| view.laid_out(grid, scale, cx));
						window.insert_hitbox(bounds, HitboxBehavior::Normal)
					},
					move |bounds, hitbox, window, cx| {
						let view = painted.read(cx);
						let (focus, grid, picture) =
							(view.focus.clone(), view.grid, view.picture.clone());
						let (composing, hovered) = (view.composing.clone(), view.hovered.clone());
						let focused = focus.is_focused(window) && window.is_window_active();
						let style = if hovered.is_some() {
							CursorStyle::PointingHand
						} else {
							CursorStyle::IBeam
						};
						window.set_cursor_style(style, &hitbox);
						window.handle_input(
							&focus,
							ElementInputHandler::new(bounds, painted.clone()),
							cx,
						);
						listen(&painted, hitbox, window);
						if let Some(picture) = picture {
							window.with_content_mask(
								Some(gpui::ContentMask::new(bounds)),
								|window| {
									let painter = Painter {
										grid,
										theme: cx.theme(),
										focused,
									};
									painter.paint(
										&*picture,
										composing.as_deref(),
										hovered.as_ref(),
										window,
										cx,
									);
								},
							);
						}
					},
				)
				.size_full(),
			)
			.children(hint)
	}
}

/// Follows the pointer beyond the terminal, for drags that leave it.
fn listen<P: TerminalPicture>(
	view: &gpui::Entity<TerminalView<P>>,
	hitbox: gpui::Hitbox,
	window: &mut Window,
) {
	let moved = view.clone();
	window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
		if phase.bubble() {
			let inside = hitbox.is_hovered(window);
			moved.update(cx, |view, cx| view.mouse_move(event, inside, window, cx));
		}
	});
	let released = view.clone();
	window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
		if phase.bubble() {
			released.update(cx, |view, cx| {
				view.release(event.position, event.modifiers, cx);
			});
		}
	});
}

fn mono() -> Font {
	Font {
		// One glyph per cell: no ligature may join two.
		features: FontFeatures(Arc::new(vec![("calt".into(), 0)])),
		..code_font()
	}
}

fn cell_width(window: &Window) -> Pixels {
	let text = window.text_system();
	let font = text.resolve_font(&mono());
	let size = code_size();
	text.advance(font, size, 'm')
		.map_or(size * 0.6, |advance| advance.width)
}

/// It is not for a single character that is wide or has marks on it.
fn is_one_per_cell(run: &TermRun) -> bool {
	let cells = usize::from(run.cells);
	run.text.chars().count() == cells && (cells == 1 || run.text.graphemes(true).nth(1).is_some())
}

fn without_piled_marks(text: &str) -> &str {
	let end = text.char_indices().nth(MARKS);
	&text[..end.map_or(text.len(), |(end, _)| end)]
}

struct Painter {
	grid: Grid,
	theme: &'static Theme,
	focused: bool,
}

impl Painter {
	fn paint<P: TerminalPicture>(
		&self,
		picture: &P,
		composing: Option<&str>,
		hovered: Option<&TermLink>,
		window: &mut Window,
		cx: &mut App,
	) {
		let rows = picture.rows();
		for row in 0..rows {
			for run in picture.runs(row) {
				if let (_, Some(ground)) = self.colors(&run) {
					let cells = self.grid.cell_bounds(run.column, row, run.cells);
					window.paint_quad(fill(window.pixel_snap_bounds(cells), ground));
				}
			}
		}
		if let Some(selection) = picture.selection() {
			self.selection(selection, picture.columns(), window);
		}

		// The baseline of the font of the grid, so a character from another font sits on it too.
		let sample = self.shape(
			"m".into(),
			&TermRun::default(),
			self.theme.text_2,
			true,
			window,
		);
		let baseline = (px(self.grid.line) - sample.ascent - sample.descent) / 2. + sample.ascent;
		for row in 0..rows {
			for run in picture.runs(row) {
				self.run(&run, row, baseline, None, window, cx);
			}
		}

		for &(row, start, end) in hovered.iter().flat_map(|link| &link.spans) {
			self.line_under(start, row, end - start, self.theme.text_1, false, window);
		}

		match (picture.cursor(), composing) {
			(Some(cursor), Some(composing)) => {
				self.composing(composing, cursor, baseline, window, cx);
			}
			(Some(cursor), None) => self.cursor(cursor, picture, baseline, window, cx),
			_ => {}
		}
	}

	/// What is being composed, over the cells at the cursor.
	fn composing(
		&self,
		text: &str,
		cursor: TermCursor,
		baseline: Pixels,
		window: &mut Window,
		cx: &mut App,
	) {
		// Its own widths: it is not on the grid until the program gets it.
		let color = self.theme.text_1;
		let line = self.shape(
			text.to_string().into(),
			&TermRun::default(),
			color,
			false,
			window,
		);
		let mut bounds = self.grid.cell_bounds(cursor.column, cursor.row, 1);
		bounds.size.width = line.width;
		window.paint_quad(fill(window.pixel_snap_bounds(bounds), self.theme.pane));
		let mut origin = bounds.origin;
		origin.y +=
			baseline - ((px(self.grid.line) - line.ascent - line.descent) / 2. + line.ascent);
		line.paint(
			origin,
			px(self.grid.line),
			TextAlign::Left,
			None,
			window,
			cx,
		)
		.ok();
		let style = UnderlineStyle {
			thickness: px(1.),
			color: Some(color),
			wavy: false,
		};
		let under = point(bounds.left(), bounds.bottom() - px(3.));
		window.paint_underline(under, line.width, &style);
	}

	/// The colour of a run's text and of its ground, if it has one.
	fn colors(&self, run: &TermRun) -> (Hsla, Option<Hsla>) {
		let theme = self.theme;
		let mut text = match run.foreground {
			TermColor::Default if run.bold => theme.text_1,
			TermColor::Default => theme.text_2,
			// Black on the ground itself would not be seen.
			TermColor::Named(0) if run.background == TermColor::Default && !run.inverse => {
				theme.text_3
			}
			color => self.color(color),
		};
		let mut ground = (run.background != TermColor::Default).then(|| self.color(run.background));
		if run.inverse {
			let behind = ground.unwrap_or(theme.pane);
			ground = Some(text);
			text = behind;
		}
		if run.dim {
			text.a *= 0.65;
		}
		(text, ground)
	}

	fn color(&self, color: TermColor) -> Hsla {
		let theme = self.theme;
		let syntax = &theme.syntax;
		let hex = |r: u8, g: u8, b: u8| -> Hsla { rgb(u32::from_be_bytes([0, r, g, b])).into() };
		match color {
			TermColor::Default => theme.text_2,
			TermColor::Rgb(r, g, b) => hex(r, g, b),
			TermColor::Named(index) | TermColor::Indexed(index @ 0..16) => match index {
				0 => theme.raised,
				1 | 9 => theme.bad_ink,
				2 | 10 => theme.ok_ink,
				3 | 11 => theme.warn_ink,
				4 | 12 if theme.is_dark => syntax.keyword,
				4 | 12 => syntax.function,
				5 | 13 if theme.is_dark => theme.accent,
				5 | 13 => syntax.keyword,
				6 | 14 if theme.is_dark => syntax.keyword.blend(syntax.function.opacity(0.5)),
				6 | 14 => syntax.type_,
				7 => theme.text_2,
				8 => theme.text_3,
				_ => theme.text_1,
			},
			TermColor::Indexed(index @ 16..232) => {
				let index = index - 16;
				let level = |step: u8| if step == 0 { 0 } else { 55 + 40 * step };
				hex(level(index / 36), level(index / 6 % 6), level(index % 6))
			}
			TermColor::Indexed(index) => {
				let grey = 8 + 10 * (index - 232);
				hex(grey, grey, grey)
			}
		}
	}

	fn shape(
		&self,
		text: SharedString,
		run: &TermRun,
		color: Hsla,
		in_cells: bool,
		window: &Window,
	) -> gpui::ShapedLine {
		let mut font = mono();
		if run.bold {
			font.weight = FontWeight::MEDIUM;
		}
		if run.italic {
			font.style = FontStyle::Italic;
		}
		let runs = [TextRun {
			len: text.len(),
			font,
			color,
			..Default::default()
		}];
		let width = in_cells.then_some(self.grid.cell);
		window
			.text_system()
			.shape_line(text, code_size(), &runs, width)
	}

	/// A run's text and strokes. `only` paints a single cell of it in one colour, under a cursor.
	fn run(
		&self,
		run: &TermRun,
		row: u16,
		baseline: Pixels,
		only: Option<(u16, Hsla)>,
		window: &mut Window,
		cx: &mut App,
	) {
		let color = only.map_or_else(|| self.colors(run).0, |(_, color)| color);
		let in_cells = is_one_per_cell(run);

		let text = |column: u16, cells: u16, part: &str, window: &mut Window, cx: &mut App| {
			if part.trim_end_matches(' ').is_empty() {
				return;
			}
			let line = self.shape(part.to_string().into(), run, color, in_cells, window);
			let cell = self.grid.cell_bounds(column, row, cells);
			let mut origin = cell.origin;
			origin.y +=
				baseline - ((px(self.grid.line) - line.ascent - line.descent) / 2. + line.ascent);
			if !in_cells && cells > 1 {
				origin.x += (cell.size.width - line.width).max(px(0.)) / 2.;
			}
			// A line that can't be painted leaves its cells empty; the next frame tries again.
			line.paint(
				origin,
				px(self.grid.line),
				TextAlign::Left,
				None,
				window,
				cx,
			)
			.ok();
		};

		if !in_cells {
			let shown = without_piled_marks(run.text);
			text(run.column, run.cells, shown, window, cx);
		} else {
			let (mut from, mut column, mut since) = (0, run.column, run.column);
			for (at, c) in run.text.char_indices() {
				let wanted = only.is_none_or(|(cell, _)| cell == column);
				let cell = self.grid.cell_bounds(column, row, 1);
				let boxed = ('\u{2500}'..='\u{259f}').contains(&c);
				if boxed && wanted {
					boxes::paint(c, cell, color, window);
				}
				if boxed || !wanted {
					text(since, 1, &run.text[from..at], window, cx);
					from = at + c.len_utf8();
					since = column + 1;
				}
				column += 1;
			}
			text(since, 1, &run.text[from..], window, cx);
		}

		if only.is_none() {
			if run.underline {
				self.line_under(run.column, row, run.cells, color, run.curly, window);
			}
			if run.strikeout {
				let mut cells = self.grid.cell_bounds(run.column, row, run.cells);
				cells.origin.y += px(self.grid.line / 2.);
				cells.size.height = px(1.);
				window.paint_quad(fill(cells, color));
			}
		}
	}

	fn line_under(
		&self,
		column: u16,
		row: u16,
		cells: u16,
		color: Hsla,
		wavy: bool,
		window: &mut Window,
	) {
		let bounds = self.grid.cell_bounds(column, row, cells);
		let origin = point(
			bounds.left(),
			bounds.bottom() - px(if wavy { 4. } else { 3. }),
		);
		let style = UnderlineStyle {
			thickness: px(1.),
			color: Some(color),
			wavy,
		};
		window.paint_underline(origin, bounds.size.width, &style);
	}

	fn selection(&self, selection: TermSelection, columns: u16, window: &mut Window) {
		let (start, end) = (selection.start, selection.end);
		for row in start.1..=end.1 {
			let from = if selection.block || row == start.1 {
				start.0
			} else {
				0
			};
			let to = if selection.block || row == end.1 {
				end.0 + 1
			} else {
				columns
			};
			if to > from {
				let cells = self.grid.cell_bounds(from, row, to - from);
				window.paint_quad(fill(window.pixel_snap_bounds(cells), self.theme.lit));
			}
		}
	}

	fn cursor<P: TerminalPicture>(
		&self,
		cursor: TermCursor,
		picture: &P,
		baseline: Pixels,
		window: &mut Window,
		cx: &mut App,
	) {
		let color = self.theme.text_2;
		let cell = window.pixel_snap_bounds(self.grid.cell_bounds(
			cursor.column,
			cursor.row,
			cursor.cells,
		));
		// A block is a little shorter than its line, as in the design.
		let block = Bounds::new(
			cell.origin + point(px(0.), px(2.)),
			size(cell.size.width, cell.size.height - px(3.)),
		);
		let shape = match cursor.shape {
			TermCursorShape::Block if !self.focused => TermCursorShape::Hollow,
			shape => shape,
		};
		match shape {
			TermCursorShape::Block => {
				window.paint_quad(fill(block, color));
				let under = picture
					.runs(cursor.row)
					.find(|run| (run.column..run.column + run.cells).contains(&cursor.column));
				if let Some(run) = under {
					let only = Some((cursor.column, self.theme.pane));
					self.run(&run, cursor.row, baseline, only, window, cx);
				}
			}
			TermCursorShape::Hollow => {
				window.paint_quad(outline(block, color, BorderStyle::Solid));
			}
			TermCursorShape::Beam => {
				window.paint_quad(fill(
					Bounds::new(block.origin, size(px(2.), block.size.height)),
					color,
				));
			}
			TermCursorShape::Underline => {
				let origin = point(block.left(), block.bottom() - px(2.));
				window.paint_quad(fill(
					Bounds::new(origin, size(block.size.width, px(2.))),
					color,
				));
			}
		}
	}
}
