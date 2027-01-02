//! One line the person types in to find something.

use std::ops::Range;

use gpui::{
	App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementInputHandler,
	EntityInputHandler, EventEmitter, FocusHandle, Focusable, HitboxBehavior, KeyDownEvent,
	MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ShapedLine,
	SharedString, TextAlign, TextRun, UTF16Selection, Window, canvas, div, fill, point, prelude::*,
	px, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::ActiveTheme;

/// The text changed. It carries all of it.
pub struct Searched(pub SharedString);

/// The text and what is selected in it, in bytes.
#[derive(Default)]
struct Line {
	text: String,
	/// `from` stays and `to` moves with the keyboard; equal when nothing is selected.
	from: usize,
	to: usize,
}

impl Line {
	fn selected(&self) -> Range<usize> {
		self.from.min(self.to)..self.from.max(self.to)
	}

	fn go(&mut self, to: usize, selecting: bool) {
		self.to = to;
		if !selecting {
			self.from = to;
		}
	}

	fn before(&self, at: usize) -> usize {
		self.text[..at]
			.grapheme_indices(true)
			.next_back()
			.map_or(0, |(at, _)| at)
	}

	fn after(&self, at: usize) -> usize {
		self.text[at..]
			.graphemes(true)
			.next()
			.map_or(at, |next| at + next.len())
	}

	/// Puts `new` in place of `range`, as one line.
	fn replace(&mut self, range: Range<usize>, new: &str) -> Range<usize> {
		let new: String = new
			.chars()
			.map(|c| if c == '\n' || c == '\t' { ' ' } else { c })
			.filter(|c| !c.is_control())
			.collect();
		self.text.replace_range(range.clone(), &new);
		let end = range.start + new.len();
		(self.from, self.to) = (end, end);
		range.start..end
	}

	fn to_utf16(&self, at: usize) -> usize {
		self.text[..at].encode_utf16().count()
	}

	fn at_utf16(&self, at: usize) -> usize {
		let mut units = 0;
		for (byte, c) in self.text.char_indices() {
			if units >= at {
				return byte;
			}
			units += c.len_utf16();
		}
		self.text.len()
	}
}

pub struct SearchField {
	line: Line,
	/// What is being composed, as with an accent or an input method.
	marked: Option<Range<usize>>,
	placeholder: SharedString,
	focus: FocusHandle,
	selecting: bool,
	/// As last painted: the line and where it starts.
	painted: Option<(ShapedLine, Point<Pixels>)>,
}

impl EventEmitter<Searched> for SearchField {}

impl Focusable for SearchField {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl SearchField {
	pub fn new(cx: &mut Context<Self>) -> Self {
		Self {
			line: Line::default(),
			marked: None,
			placeholder: SharedString::default(),
			focus: cx.focus_handle().tab_stop(true),
			selecting: false,
			painted: None,
		}
	}

	pub fn text(&self) -> &str {
		&self.line.text
	}

	/// The words that show while it is empty, which are also its name.
	pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
		self.placeholder = placeholder.into();
	}

	fn changed(&mut self, cx: &mut Context<Self>) {
		cx.emit(Searched(self.line.text.clone().into()));
		cx.notify();
	}

	fn edit(&mut self, range: Range<usize>, new: &str, cx: &mut Context<Self>) {
		self.marked = None;
		self.line.replace(range, new);
		self.changed(cx);
	}

	fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
		let keys = &event.keystroke;
		let command = keys.modifiers.secondary(cx);
		let selecting = keys.modifiers.shift;
		let selected = self.line.selected();
		let (to, end) = (self.line.to, self.line.text.len());
		match keys.key.as_str() {
			"left" if command => self.line.go(0, selecting),
			"right" if command => self.line.go(end, selecting),
			"home" => self.line.go(0, selecting),
			"end" => self.line.go(end, selecting),
			"left" if !selecting && !selected.is_empty() => self.line.go(selected.start, false),
			"right" if !selecting && !selected.is_empty() => self.line.go(selected.end, false),
			"left" => self.line.go(self.line.before(to), selecting),
			"right" => self.line.go(self.line.after(to), selecting),
			"backspace" | "delete" => {
				let range = if !selected.is_empty() {
					selected
				} else if keys.key == "delete" {
					to..self.line.after(to)
				} else if command {
					0..to
				} else {
					self.line.before(to)..to
				};
				if !range.is_empty() {
					self.edit(range, "", cx);
				}
			}
			"a" if command => (self.line.from, self.line.to) = (0, end),
			"c" | "x" if command => {
				if !selected.is_empty() {
					let text = self.line.text[selected.clone()].to_owned();
					cx.write_to_clipboard(ClipboardItem::new_string(text));
					if keys.key == "x" {
						self.edit(selected, "", cx);
					}
				}
			}
			"v" if command => {
				if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
					self.edit(selected, &text, cx);
				}
			}
			// With nothing to clear, the key is for what is around.
			"escape" if end > 0 => self.edit(0..end, "", cx),
			_ => return,
		}
		cx.stop_propagation();
		cx.notify();
	}

	/// The place in the text nearest to a point of the window.
	fn at(&self, point: Point<Pixels>) -> usize {
		self.painted.as_ref().map_or(0, |(shaped, origin)| {
			if self.line.text.is_empty() {
				0
			} else {
				shaped.closest_index_for_x(point.x - origin.x)
			}
		})
	}

	fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		self.focus.clone().focus(window, cx);
		if event.click_count > 1 {
			(self.line.from, self.line.to) = (0, self.line.text.len());
		} else {
			let at = self.at(event.position);
			self.line.go(at, event.modifiers.shift);
			self.selecting = true;
		}
		cx.notify();
	}

	fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
		if self.selecting && event.pressed_button == Some(MouseButton::Left) {
			let at = self.at(event.position);
			self.line.go(at, true);
			cx.notify();
		}
	}

	fn range(&self, range: Option<Range<usize>>) -> Range<usize> {
		range
			.map(|range| self.line.at_utf16(range.start)..self.line.at_utf16(range.end))
			.or_else(|| self.marked.clone())
			.unwrap_or_else(|| self.line.selected())
	}
}

impl EntityInputHandler for SearchField {
	fn text_for_range(
		&mut self,
		range: Range<usize>,
		adjusted: &mut Option<Range<usize>>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<String> {
		let range = self.line.at_utf16(range.start)..self.line.at_utf16(range.end);
		*adjusted = Some(self.line.to_utf16(range.start)..self.line.to_utf16(range.end));
		Some(self.line.text[range].to_owned())
	}

	fn selected_text_range(
		&mut self,
		_: bool,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<UTF16Selection> {
		let selected = self.line.selected();
		Some(UTF16Selection {
			range: self.line.to_utf16(selected.start)..self.line.to_utf16(selected.end),
			reversed: self.line.to < self.line.from,
		})
	}

	fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
		let marked = self.marked.as_ref()?;
		Some(self.line.to_utf16(marked.start)..self.line.to_utf16(marked.end))
	}

	fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
		self.marked = None;
	}

	fn replace_text_in_range(
		&mut self,
		range: Option<Range<usize>>,
		text: &str,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let range = self.range(range);
		self.edit(range, text, cx);
	}

	fn replace_and_mark_text_in_range(
		&mut self,
		range: Option<Range<usize>>,
		text: &str,
		_: Option<Range<usize>>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let range = self.range(range);
		let marked = self.line.replace(range, text);
		self.marked = (!marked.is_empty()).then_some(marked);
		self.changed(cx);
	}

	fn bounds_for_range(
		&mut self,
		range: Range<usize>,
		bounds: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Bounds<Pixels>> {
		let (shaped, origin) = self.painted.as_ref()?;
		let x = origin.x + shaped.x_for_index(self.line.at_utf16(range.start));
		Some(Bounds::new(
			point(x, bounds.origin.y),
			size(px(1.), bounds.size.height),
		))
	}

	fn character_index_for_point(
		&mut self,
		point: Point<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<usize> {
		Some(self.line.to_utf16(self.at(point)))
	}
}

impl Render for SearchField {
	fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let view = cx.entity();
		let line_height = window.line_height();
		div()
			.id("search-field")
			.role(Role::TextInput)
			.aria_label(self.placeholder.clone())
			.track_focus(&self.focus)
			.flex_1()
			.min_w_0()
			.h(line_height)
			.on_key_down(cx.listener(Self::key_down))
			.on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
			.on_mouse_move(cx.listener(Self::mouse_move))
			.on_mouse_up(
				MouseButton::Left,
				cx.listener(|field, _: &MouseUpEvent, _, _| field.selecting = false),
			)
			.child(
				canvas(
					|bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
					move |bounds, hitbox, window, cx| {
						window.set_cursor_style(CursorStyle::IBeam, &hitbox);
						let focus = view.read(cx).focus.clone();
						window.handle_input(
							&focus,
							ElementInputHandler::new(bounds, view.clone()),
							cx,
						);
						paint(&view, bounds, window, cx);
					},
				)
				.size_full(),
			)
	}
}

fn paint(
	view: &gpui::Entity<SearchField>,
	bounds: Bounds<Pixels>,
	window: &mut Window,
	cx: &mut App,
) {
	let theme = cx.theme();
	let (faint, selection) = (theme.text_3, theme.accent.opacity(0.3));
	let style = window.text_style();
	let field = view.read(cx);
	let empty = field.line.text.is_empty();
	let (text, color) = if empty {
		(field.placeholder.clone(), faint)
	} else {
		(field.line.text.clone().into(), style.color)
	};
	let run = TextRun {
		len: text.len(),
		font: style.font(),
		letter_spacing: 0.,
		color,
		background_color: None,
		underline: None,
		strikethrough: None,
	};
	let font_size = style.font_size.to_pixels(window.rem_size());
	let shaped = window
		.text_system()
		.shape_line(text, font_size, &[run], None);
	let x = |at: usize| {
		if empty {
			px(0.)
		} else {
			shaped.x_for_index(at)
		}
	};
	// A long text moves so the cursor stays in sight.
	let scroll = (x(field.line.to) - bounds.size.width + px(1.)).max(px(0.));
	let origin = point(bounds.origin.x - scroll, bounds.origin.y);
	let selected = field.line.selected();
	let focused = field.focus.is_focused(window);
	let (start, end, cursor) = (x(selected.start), x(selected.end), x(field.line.to));
	window.with_content_mask(Some(ContentMask::new(bounds)), |window| {
		let height = bounds.size.height;
		let place = |from: Pixels, width: Pixels| {
			Bounds::new(point(origin.x + from, origin.y), size(width, height))
		};
		if !selected.is_empty() {
			window.paint_quad(fill(place(start, end - start), selection));
		}
		// Without the text there is nothing to show, and nothing else that could be done.
		shaped
			.paint(origin, height, TextAlign::Left, None, window, cx)
			.ok();
		if focused && selected.is_empty() {
			window.paint_quad(fill(place(cursor, px(1.)), style.color));
		}
	});
	view.update(cx, |field, _| {
		field.painted = Some((shaped, origin));
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn editing_keeps_to_whole_characters() {
		let mut line = Line::default();
		line.replace(0..0, "a\né🙂");
		assert_eq!(line.text, "a é🙂");
		let end = line.text.len();
		assert_eq!(line.before(end), end - '🙂'.len_utf8());
		assert_eq!(line.to_utf16(end), 5);
		assert_eq!(line.at_utf16(5), end);
		assert_eq!(line.at_utf16(99), end);
		line.replace(line.before(end)..end, "");
		assert_eq!(line.text, "a é");
		// Several characters that are seen as one.
		for whole in ["e\u{301}", "👨‍👩‍👧", "🇪🇸"] {
			line.replace(0..line.text.len(), &format!("a{whole}"));
			let end = line.text.len();
			assert_eq!((line.before(end), line.after(1)), (1, end), "{whole}");
		}
	}
}
