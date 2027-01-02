//! Paints the lines in sight and takes the pointer.

use std::{ops::Range, rc::Rc};

use gpui::{
	App, Bounds, ContentMask, CursorStyle, DispatchPhase, Element, ElementId, Entity,
	GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, LayoutId, MouseButton,
	MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, ShapedLine,
	SharedString, Style, TextAlign, TextRun, Window, fill, point, px, relative, size,
};

use super::{
	BarKind, CodeShape, CodeView, CodeViewEvent, Drag, Grow,
	line::{Piece, Shown},
};
use crate::{
	ActiveTheme, LineChange, Theme, code,
	code_look::code_font,
	markdown::select::{self, Place, Selection},
};

/// The scroll bar, and how much room around it takes the pointer.
const BAR: Pixels = px(6.);
const BAR_ROOM: Pixels = px(12.);

pub(super) struct CodeElement {
	view: Entity<CodeView>,
}

impl CodeElement {
	pub fn new(view: Entity<CodeView>) -> Self {
		Self { view }
	}
}

/// A piece of a line that is in sight, and how far from its start.
struct Bit {
	x: f64,
	line: ShapedLine,
}

struct Row {
	index: usize,
	y: Pixels,
	shown: Rc<Shown>,
	bits: Vec<Bit>,
	number: Option<ShapedLine>,
	sign: Option<ShapedLine>,
	/// In pixels from the start of the line, and whether it takes the end of it.
	selected: Option<(Range<f64>, bool)>,
	words: Vec<Range<f64>>,
}

pub(super) struct Painted {
	rows: Vec<Row>,
	hitbox: Hitbox,
	/// Where text starts, which is at any fraction of a pixel.
	left: Pixels,
}

/// What is gone is a little further away.
fn opacity(change: LineChange) -> f32 {
	match change {
		LineChange::Removed => 0.78,
		_ => 1.,
	}
}

fn run(len: usize, color: Hsla) -> TextRun {
	TextRun {
		len,
		font: code_font(),
		color,
		..Default::default()
	}
}

impl CodeView {
	/// The width of a letter. All are as wide, but for those the font does not have.
	fn letter(&self, window: &Window) -> f64 {
		let runs = [run(1, Hsla::default())];
		let text = SharedString::new_static("0");
		let line = window
			.text_system()
			.shape_line(text, self.shape.size(), &runs, None);
		f64::from(line.width)
	}

	fn shape_piece(&self, piece: &Piece, theme: &Theme, window: &Window) -> ShapedLine {
		self.shape_faded(piece, 1., theme, window)
	}

	fn shape_faded(&self, piece: &Piece, by: f32, theme: &Theme, window: &Window) -> ShapedLine {
		let mut runs = code::runs(&piece.text, &piece.tokens, theme);
		for run in &mut runs {
			run.color = run.color.opacity(by);
		}
		window
			.text_system()
			.shape_line(piece.text.clone(), self.shape.size(), &runs, None)
	}

	/// Where each piece of a line ends, at least up to a distance.
	fn ends_to(
		&self,
		row: usize,
		shown: &Shown,
		enough: impl Fn(f64) -> bool,
		theme: &Theme,
		window: &Window,
	) -> Vec<f64> {
		let letter = self.letter(window);
		let mut all = self.ends.borrow_mut();
		let ends = all.entry(row).or_default();
		while ends.len() < shown.pieces.len() {
			let end = ends.last().copied();
			if end.is_some_and(&enough) {
				break;
			}
			let end = end.unwrap_or(0.);
			let piece = &shown.pieces[ends.len()];
			ends.push(end + self.piece_width(piece, letter, theme, window));
		}
		ends.clone()
	}

	fn piece_width(&self, piece: &Piece, letter: f64, theme: &Theme, window: &Window) -> f64 {
		if piece.plain {
			letter * piece.text.len() as f64
		} else {
			f64::from(self.shape_piece(piece, theme, window).width)
		}
	}

	/// The closest place to a distance from the start of a line.
	fn place_at(&self, row: usize, x: f64, theme: &Theme, window: &Window) -> usize {
		let shown = self.shown(row);
		let ends = self.ends_to(row, &shown, |end| end >= x, theme, window);
		let of = ends
			.partition_point(|end| *end < x)
			.min(shown.pieces.len() - 1);
		let piece = &shown.pieces[of];
		let before = of.checked_sub(1).map_or(0., |last| ends[last]);
		let inside = (x - before).max(0.);
		let at = if piece.plain {
			((inside / self.letter(window)).round() as usize).min(piece.text.len())
		} else {
			self.shape_piece(piece, theme, window)
				.closest_index_for_x(px(inside as f32))
		};
		shown.places.to_given(piece.start + at)
	}

	/// The place of the text closest to a point of the window.
	fn hit(&self, at: Point<Pixels>, window: &Window, cx: &App) -> Place {
		let y = f64::from(at.y - self.bounds.top()) + self.scroll;
		if self.count == 0 || y < 0. {
			return Place::default();
		}
		let row = self.row_at(y);
		if row + 1 == self.count && y >= self.top_of(row) + self.height_of(row) {
			return self.end_of(row);
		}
		if self.is_fold(row) {
			return Place { row, at: 0 };
		}
		let (_, code) = self.columns();
		let x = f64::from(at.x - self.bounds.left() - code) + self.scroll_x;
		Place {
			row,
			at: self.place_at(row, x, cx.theme(), window),
		}
	}

	/// The word or the line around a place.
	fn whole(&self, place: Place, grow: Grow) -> (Place, Place) {
		if grow == Grow::Letters || self.is_fold(place.row) || self.count == 0 {
			return (place, place);
		}
		let text = (self.row)(place.row).text;
		let range = match grow {
			Grow::Lines => 0..text.len(),
			_ => select::word(&text, place.at),
		};
		let end = |at| Place { row: place.row, at };
		(end(range.start), end(range.end))
	}

	/// The pointer went down. Says whether it was for the code.
	fn down(&mut self, event: &MouseDownEvent, window: &Window, cx: &mut gpui::Context<Self>) {
		if let Some(bar) = self.bar_bounds()
			&& event.position.x >= self.bounds.right() - BAR_ROOM
		{
			let held = event.position.y - bar.top();
			let inside = held >= px(0.) && held <= bar.size.height;
			self.holds_bar = Some(if inside { held } else { bar.size.height / 2. });
			self.drag_bar(event.position, cx);
			return;
		}
		let place = self.hit(event.position, window, cx);
		let (_, code) = self.columns();
		// A number is the whole line.
		let on_number = event.position.x < self.bounds.left() + code - px(6.);
		let grow = match event.click_count {
			_ if on_number => Grow::Lines,
			1 => Grow::Letters,
			2 => Grow::Words,
			_ => Grow::Lines,
		};
		let mut from = self.whole(place, grow);
		if event.modifiers.shift && !self.selection.is_empty() {
			from = (self.selection.anchor, self.selection.anchor);
		}
		self.drag = Some(Drag {
			grow,
			from,
			pointer: event.position,
		});
		self.drag_to(place, cx);
	}

	fn drag_to(&mut self, place: Place, cx: &mut gpui::Context<Self>) {
		let Some(Drag { grow, from, .. }) = self.drag else {
			return;
		};
		let (start, end) = self.whole(place, grow);
		let selection = if place < from.0 {
			Selection {
				anchor: from.1,
				head: start,
			}
		} else {
			Selection {
				anchor: from.0,
				head: end.max(from.1),
			}
		};
		self.select(selection, cx);
	}

	fn moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut gpui::Context<Self>) {
		if event.pressed_button != Some(MouseButton::Left) {
			return self.up(cx);
		}
		if self.holds_bar.is_some() {
			return self.drag_bar(event.position, cx);
		}
		if let Some(drag) = &mut self.drag {
			drag.pointer = event.position;
			let place = self.hit(event.position, window, cx);
			self.drag_to(place, cx);
		}
	}

	fn up(&mut self, cx: &mut gpui::Context<Self>) {
		if self.holds_bar.take().is_some() {
			self.show_bar(cx);
		}
		if self.drag.take().is_some() {
			cx.emit(CodeViewEvent::Selected);
			cx.notify();
		}
	}

	/// While the pointer is held out of the view, the text goes by towards it.
	fn follow_pointer(&mut self, window: &Window, cx: &mut gpui::Context<Self>) {
		let Some(drag) = &self.drag else {
			return;
		};
		let pointer = drag.pointer;
		let past = |at: Pixels, start: Pixels, end: Pixels| {
			f64::from((at - end).max(px(0.)) + (at - start).min(px(0.))) / 4.
		};
		let (_, code) = self.columns();
		let y = past(pointer.y, self.bounds.top(), self.bounds.bottom());
		let x = past(
			pointer.x,
			self.bounds.left() + code.min(px(1.)),
			self.bounds.right(),
		);
		let moved = self.scroll_to(self.scroll + y, cx);
		if self.scroll_sideways(self.scroll_x + x, cx) || moved {
			let place = self.hit(pointer, window, cx);
			self.drag_to(place, cx);
		}
	}

	fn bar_bounds(&self) -> Option<Bounds<Pixels>> {
		let (all, seen) = (self.height(), f64::from(self.bounds.size.height));
		if !self.shows_bar || all <= seen {
			return None;
		}
		let length = (seen * seen / all).max(28.);
		let top = (seen - length) * (self.scroll / (all - seen));
		Some(Bounds {
			origin: self.bounds.top_right() + point(-BAR - px(3.), px(top as f32)),
			size: size(BAR, px(length as f32)),
		})
	}

	fn drag_bar(&mut self, pointer: Point<Pixels>, cx: &mut gpui::Context<Self>) {
		let (Some(held), Some(bar)) = (self.holds_bar, self.bar_bounds()) else {
			return;
		};
		let free = f64::from(self.bounds.size.height - bar.size.height).max(1.);
		let top = f64::from(pointer.y - held - self.bounds.top());
		let all = self.height() - f64::from(self.bounds.size.height);
		self.scroll_to(top / free * all, cx);
		cx.notify();
	}

	fn wheel(&mut self, event: &ScrollEvent, cx: &mut gpui::Context<Self>) -> bool {
		let delta = event.delta.pixel_delta(px(self.shape.row() as f32));
		// A finger never goes perfectly straight.
		if delta.x.abs() > delta.y.abs() {
			return self.scroll_sideways(self.scroll_x - f64::from(delta.x), cx);
		}
		let moved = self.scroll_to(self.scroll - f64::from(delta.y), cx);
		if moved {
			self.show_bar(cx);
		}
		moved
	}

	/// What is painted of a row.
	fn lay_out(&self, index: usize, width: f64, theme: &Theme, window: &Window) -> Row {
		let shown = self.shown(index);
		let x = self.scroll_x;
		let ends = self.ends_to(index, &shown, |end| end > x + width, theme, window);
		let first = ends.partition_point(|end| *end < x);
		let bits: Vec<_> = (first..ends.len())
			.map(|at| Bit {
				x: at.checked_sub(1).map_or(0., |last| ends[last]),
				line: self.shape_faded(&shown.pieces[at], opacity(shown.change), theme, window),
			})
			.take_while(|bit| bit.x < x + width)
			.collect();
		// No further than the pieces in sight: a line can be endless, and all of it changed.
		let last = (first + bits.len()).clamp(1, ends.len()) - 1;
		let (from, to) = (&shown.pieces[first.min(last)], &shown.pieces[last]);
		let seen = from.start..to.start + to.text.len();
		let letter = self.letter(window);
		let at = |place: usize| {
			let place = place.clamp(seen.start, seen.end);
			let of = shown.pieces.partition_point(|piece| piece.start <= place) - 1;
			let of = of.min(last);
			let (piece, inside) = (&shown.pieces[of], place - shown.pieces[of].start);
			match bits.get(of - first.min(last)) {
				Some(bit) if piece.plain => bit.x + letter * inside as f64,
				Some(bit) => bit.x + f64::from(bit.line.x_for_index(inside)),
				// The whole line is before what is in sight.
				None => ends[last],
			}
		};
		let at = |range: &Range<usize>| at(range.start)..at(range.end);
		let words = shown.words.iter();
		let words = words.filter(|word| word.start < seen.end && word.end > seen.start);
		let words = words.map(at).collect();
		let text = &shown.text;
		let selected = self.selection.in_row(index, text).map(|range| {
			let (_, end) = self.selection.ends();
			let whole = range == (0..text.len()) && (index < end.row || !text.is_empty());
			let goes_on = index < end.row || whole;
			(at(&shown.places.range_to_shown(&range)), goes_on)
		});
		let is_lit = selected.is_some();
		let small = CodeShape::number_size();
		let color = match (self.shape, shown.change) {
			(CodeShape::File, _) if is_lit => theme.text_1,
			(_, LineChange::Same) => theme.number,
			_ => theme.text_2,
		};
		let label = |text: SharedString, size, color| {
			let runs = [run(text.len(), color)];
			window.text_system().shape_line(text, size, &runs, None)
		};
		let number = shown
			.number
			.map(|number| label(number.to_string().into(), small, color));
		let sign = match shown.change {
			LineChange::Same => None,
			LineChange::Added => Some(("+", theme.ok_ink)),
			LineChange::Removed => Some(("−", theme.bad_ink)),
		};
		Row {
			index,
			y: self.y_of(index),
			bits,
			number,
			sign: sign.map(|(sign, color)| {
				label(SharedString::new_static(sign), self.shape.size(), color)
			}),
			selected,
			words,
			shown,
		}
	}

	fn paint_row(&self, row: &Row, left: Pixels, letter: f64, window: &mut Window, cx: &mut App) {
		let theme = cx.theme();
		let height = px(self.shape.row() as f32);
		let top = self.bounds.top() + row.y;
		let (number_end, code) = self.columns();
		let (code_left, aside) = (left + code, left + self.aside_width());
		let right = self.bounds.right();
		let block = |from: Pixels, to: Pixels| {
			Bounds::from_corners(point(from, top), point(to, top + height))
		};
		// Where something at a distance from the start of the line is now.
		let now = |x: f64| code_left + px((x - self.scroll_x) as f32);

		let clear = gpui::transparent_black();
		let (ground, gutter, mark) = match (self.shape, row.shown.change) {
			_ if row.shown.number.is_none() => (theme.fill_1, clear, clear),
			(CodeShape::File, _) | (_, LineChange::Same) => (clear, clear, clear),
			(_, LineChange::Added) => (theme.ok_line, theme.ok_gutter, theme.ok_word),
			(_, LineChange::Removed) => (
				theme.bad_line,
				theme.bad_gutter,
				theme.bad_word.opacity(opacity(LineChange::Removed)),
			),
		};
		window.paint_quad(fill(block(aside, right), ground));
		window.paint_quad(fill(block(aside, code_left - px(10.)), gutter));
		if let Some(bar) = row.shown.bar {
			let color = match bar {
				BarKind::New => theme.ok,
				BarKind::Changed => theme.warn,
			};
			let from = code_left - px(18.);
			window.paint_quad(fill(block(from, from + px(3.)), color));
		}
		if let Some(number) = &row.number {
			let origin = point(aside, top);
			let room = number_end - self.aside_width();
			// What can't be painted leaves its room empty; the next frame tries again.
			number
				.paint(origin, height, TextAlign::Right, Some(room), window, cx)
				.ok();
		}
		if let Some(sign) = &row.sign {
			let from = number_end + px(8.);
			let room = code - px(10.) - from;
			let origin = point(left + from, top);
			sign.paint(origin, height, TextAlign::Center, Some(room), window, cx)
				.ok();
		}

		let seen = Bounds::from_corners(point(code_left - px(4.), top - px(4.)), {
			point(right, top + height + px(4.))
		});
		let seen = seen.intersect(&window.content_mask().bounds);
		window.with_content_mask(Some(ContentMask::new(seen)), |window| {
			if let Some((range, goes_on)) = &row.selected {
				let end = range.end + if *goes_on { letter } else { 0. };
				let bounds = block(now(range.start), now(end));
				window.paint_quad(fill(bounds, theme.accent_soft));
			}
			if row.shown.indent > 1 {
				let end = letter * row.shown.indent as f64 - 3.;
				let end = end.min(self.scroll_x + f64::from(right - code_left));
				let steps = (0..)
					.map(|step| letter * (row.shown.step * step) as f64)
					.skip_while(|x| *x < self.scroll_x - 1.);
				for x in steps.take_while(|x| *x < end) {
					let x = now(x);
					window.paint_quad(fill(block(x, x + px(1.)), theme.line_1));
				}
			}
			let scale = window.scale_factor();
			for word in &row.words {
				let Some(bit) = row.bits.first() else { break };
				let whole = |metric: Pixels| (metric * scale).round() / scale;
				let (ascent, descent) = (whole(bit.line.ascent), whole(bit.line.descent));
				let spare = (height - ascent - descent) / 2.;
				let from = top + (spare * scale).floor() / scale - px(2.);
				let bounds = Bounds {
					origin: point(now(word.start), from),
					size: size(
						px((word.end - word.start) as f32),
						ascent + descent + px(4.),
					),
				};
				window.paint_quad(fill(bounds, mark).corner_radii(px(3.)));
			}
			for bit in &row.bits {
				let origin = point(now(bit.x), top);
				bit.line
					.paint(origin, height, TextAlign::Left, None, window, cx)
					.ok();
			}
		});
	}
}

impl Element for CodeElement {
	type RequestLayoutState = ();
	type PrepaintState = Painted;

	fn id(&self) -> Option<ElementId> {
		None
	}

	fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
		None
	}

	fn request_layout(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		window: &mut Window,
		cx: &mut App,
	) -> (LayoutId, ()) {
		let mut style = Style::default();
		style.size.width = relative(1.).into();
		style.size.height = relative(1.).into();
		(window.request_layout(style, [], cx), ())
	}

	fn prepaint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		window: &mut Window,
		cx: &mut App,
	) -> Painted {
		let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
		let left = window.text_left(bounds);
		let theme = cx.theme();
		let rows = self.view.update(cx, |view, cx| {
			if view.bounds != bounds {
				view.bounds = bounds;
				view.scale = window.scale_factor();
				view.scroll_to(view.scroll, cx);
				// What goes among the lines was placed for the size before.
				cx.notify();
			}
			view.follow_letters(cx);
			view.follow_pointer(window, cx);
			let (_, code) = view.columns();
			let width = f64::from(bounds.size.width - code);
			let rows: Vec<_> = view
				.rows_in_sight()
				.filter(|row| !view.is_fold(*row))
				.map(|row| view.lay_out(row, width, theme, window))
				.collect();
			for row in &rows {
				let ends = view.ends.borrow();
				let widest = ends.get(&row.index).and_then(|ends| ends.last().copied());
				view.widest = view.widest.max(widest.unwrap_or(0.));
			}
			let mut ends = view.ends.borrow_mut();
			if ends.len() > super::KEPT {
				ends.clear();
			}
			drop(ends);
			rows
		});
		if self.view.read(cx).drag.is_some() {
			window.request_animation_frame();
		}
		Painted { rows, hitbox, left }
	}

	fn paint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		painted: &mut Painted,
		window: &mut Window,
		cx: &mut App,
	) {
		window.with_content_mask(Some(ContentMask::new(bounds)), |window| {
			let view = self.view.clone();
			view.update(cx, |view, cx| {
				let letter = view.letter(window);
				for row in &painted.rows {
					view.paint_row(row, painted.left, letter, window, cx);
				}
			});
		});
		let view = self.view.read(cx);
		let bar = view.bar_bounds();
		let (_, code) = view.columns();
		let pointer = window.mouse_position();
		let on_code = pointer.x >= bounds.left() + code - px(6.)
			&& (bar.is_none() || pointer.x < bounds.right() - BAR_ROOM);
		window.set_cursor_style(
			if on_code {
				CursorStyle::IBeam
			} else {
				CursorStyle::Arrow
			},
			&painted.hitbox,
		);
		if let Some(bar) = bar {
			window.paint_quad(fill(bar, cx.theme().fill_3).corner_radii(BAR / 2.));
		}
		listen(&self.view, &painted.hitbox, window);
	}
}

fn listen(view: &Entity<CodeView>, hitbox: &Hitbox, window: &mut Window) {
	let (pressed, hit) = (view.clone(), hitbox.clone());
	window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
		if phase != DispatchPhase::Bubble
			|| event.button != MouseButton::Left
			|| !hit.is_hovered(window)
		{
			return;
		}
		pressed.update(cx, |view, cx| {
			window.focus(&view.focus, cx);
			view.down(event, window, cx);
		});
		cx.stop_propagation();
	});
	let (dragged, hit) = (view.clone(), hitbox.clone());
	window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
		if phase != DispatchPhase::Capture {
			return;
		}
		let view = dragged.read(cx);
		let is_held = view.drag.is_some() || view.holds_bar.is_some();
		let near_bar = event.position.x >= view.bounds.right() - BAR_ROOM && hit.is_hovered(window);
		if is_held {
			dragged.update(cx, |view, cx| view.moved(event, window, cx));
		} else if near_bar {
			dragged.update(cx, |view, cx| view.show_bar(cx));
		}
	});
	let released = view.clone();
	window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
		if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
			released.update(cx, |view, cx| view.up(cx));
		}
	});
	let (scrolled, hit) = (view.clone(), hitbox.clone());
	window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
		if phase != DispatchPhase::Bubble || !hit.should_handle_scroll(window) {
			return;
		}
		if scrolled.update(cx, |view, cx| view.wheel(event, cx)) {
			cx.stop_propagation();
		}
	});
}
