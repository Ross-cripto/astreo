//! Paints the text and takes the mouse.

use std::ops::Range;

use gpui::{
	AnyElement, App, AvailableSpace, Bounds, ContentMask, DispatchPhase, Element, ElementId,
	ElementInputHandler, Entity, FontWeight, GlobalElementId, Hitbox, HitboxBehavior, Hsla,
	InspectorElementId, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
	Pixels, Point, ScrollEvent, Style, TextRun, TruncateFrom, UnderlineStyle, Window,
	baseline_in_line, fill, point, px, relative, size, underline_y_offset,
};

use super::{
	Field,
	chip::{CHIP_HEIGHT, CHIP_MARGIN, chip, chip_width},
	layout::{CARET_WIDTH, Form, Layout, RowIx},
	shape::{Inline, Shaped, Shaper},
};
use crate::{ActiveTheme, text::text_scale};

/// What the letters may take out of their box, such as the tail of a cursive one.
const OVERHANG: Pixels = px(3.);

pub(super) struct FieldElement {
	field: Entity<Field>,
}

impl FieldElement {
	pub fn new(field: Entity<Field>) -> Self {
		Self { field }
	}
}

pub(super) struct Seen {
	hitbox: Option<Hitbox>,
	rows: Vec<(RowIx, Pixels)>,
	chips: Vec<AnyElement>,
	placeholder: Option<Shaped>,
}

impl Field {
	/// The height it takes at some width.
	fn measure(&mut self, shaper: &Shaper, width: Pixels) -> Pixels {
		let form = Form {
			shaper: shaper.clone(),
			width,
			row_height: self.row_height(),
			wraps: !self.is_one_line(),
			is_centered: self.options.is_centered,
		};
		match &mut self.layout {
			Some(layout) => layout.set_form(form),
			None => self.layout = Some(Layout::new(form)),
		}
		let (least, most) = (self.options.min_rows, self.options.max_rows);
		let row_height = self.row_height();
		let rows = self.layout().map_or(1, |layout| layout.count_rows(most));
		row_height * rows.max(least) as f32
	}

	/// Leaves everything ready to paint, and says which rows are seen.
	fn arrange(
		&mut self,
		shaper: &Shaper,
		bounds: Bounds<Pixels>,
		window: &Window,
	) -> Vec<(RowIx, Pixels)> {
		self.measure(shaper, bounds.size.width);
		if self.bounds != bounds {
			self.bounds = bounds;
			if self.is_focused {
				window.invalidate_character_coordinates();
			}
		}
		let height = bounds.size.height;
		let caret = self.model.selection().head;
		let must_reveal = std::mem::take(&mut self.must_reveal_caret);
		let row = self.caret_row();
		let Some(layout) = self.layout() else {
			return Vec::new();
		};
		match row.filter(|_| must_reveal) {
			Some(row) => layout.reveal(row, caret, height),
			None => layout.settle(height),
		}
		layout.seen(height)
	}

	fn placeholder_line(&self, shaper: &Shaper, width: Pixels) -> Option<Shaped> {
		let placeholder = self.options.placeholder.clone();
		if !self.model.content().is_empty() || placeholder.is_empty() {
			return None;
		}
		let shaped = shaper.shape(&placeholder, Inline::default());
		if shaped.line.width <= width {
			return Some(shaped);
		}
		let runs = [TextRun {
			len: placeholder.len(),
			font: shaper.font.clone(),
			..TextRun::default()
		}];
		let (cut, _) = shaper
			.text_system
			.line_wrapper(shaper.font.clone(), shaper.size)
			.truncate_line(placeholder, width, "…", &runs, TruncateFrom::End);
		Some(shaper.shape(&cut, Inline::default()))
	}
}

fn shaper(field: &Entity<Field>, window: &Window, cx: &App) -> Shaper {
	Shaper {
		text_system: window.text_system().clone(),
		font: window.text_style().font(),
		size: field.read(cx).options.size * text_scale(window),
		scale: window.scale_factor(),
	}
}

impl Element for FieldElement {
	type RequestLayoutState = ();
	type PrepaintState = Seen;

	fn id(&self) -> Option<ElementId> {
		None
	}

	fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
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
		let scale = text_scale(window);
		if self.field.read(cx).scale != scale {
			self.field.update(cx, |field, _| field.scale = scale);
		}
		let options = &self.field.read(cx).options;
		if options.min_rows == options.max_rows {
			let height = self.field.read(cx).row_height() * options.max_rows as f32;
			style.size.height = height.into();
			return (window.request_layout(style, [], cx), ());
		}
		let field = self.field.clone();
		let shaper = shaper(&field, window, cx);
		let layout = window.request_measured_layout(style, move |known, available, _, cx| {
			let width = known.width.or(match available.width {
				AvailableSpace::Definite(width) => Some(width),
				_ => None,
			});
			let Some(width) = width else {
				// It takes the width it is given, so without one there is nothing to lay out.
				let field = field.read(cx);
				return size(px(0.), field.row_height() * field.options.min_rows as f32);
			};
			let height = field.update(cx, |field, _| field.measure(&shaper, width));
			size(width, height)
		});
		(layout, ())
	}

	fn prepaint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		window: &mut Window,
		cx: &mut App,
	) -> Seen {
		let bounds = Bounds {
			origin: point(window.text_left(bounds), bounds.top()),
			..bounds
		};
		let shaper = shaper(&self.field, window, cx);
		let (rows, placeholder, mentions, is_disabled) = self.field.update(cx, |field, _| {
			let rows = field.arrange(&shaper, bounds, window);
			if window.is_a11y_active() {
				field.tell_what_is_seen(&rows, window.scale_factor());
			}
			let mut mentions = Vec::new();
			if let (Some(layout), true) = (&field.layout, field.has_mentions()) {
				for (row, y) in &rows {
					let range = layout.range(*row);
					for (at, mention) in field.model.content().mentions_in(&range) {
						let after = at + super::MENTION.len_utf8();
						for span in layout.spans(*row, &(*at..after)) {
							mentions.push((mention.clone(), span, *y));
						}
					}
				}
			}
			(
				rows,
				field.placeholder_line(&shaper, bounds.size.width),
				mentions,
				field.options.is_disabled,
			)
		});
		let (baseline, x_height) = shaper.baseline(self.field.read(cx).row_height());
		// In the middle of the small letters, and a pixel up.
		let above = baseline - x_height / 2. - CHIP_HEIGHT / 2. - px(1.);
		let chips = mentions
			.into_iter()
			.map(|(mention, span, y)| {
				let width = span.end - span.start - CHIP_MARGIN * 2.;
				let is_cut = chip_width(&mention, &shaper) > span.end - span.start + px(0.5);
				let mut chip = chip(&mention, width, is_cut, is_disabled, cx);
				let inside = point(span.start + CHIP_MARGIN, y + above);
				let room = size(width.into(), CHIP_HEIGHT.into());
				chip.prepaint_as_root(bounds.origin + inside, room, window, cx);
				chip
			})
			.collect();
		Seen {
			hitbox: (!is_disabled).then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal)),
			rows,
			chips,
			placeholder,
		}
	}

	fn paint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		seen: &mut Seen,
		window: &mut Window,
		cx: &mut App,
	) {
		if let Some(hitbox) = &seen.hitbox {
			let focus = self.field.read(cx).focus.clone();
			let handler = ElementInputHandler::new(bounds, self.field.clone());
			window.handle_input(&focus, handler, cx);
			listen(&self.field, hitbox, window);
		}
		let Some(layout) = &self.field.read(cx).layout else {
			return;
		};
		let mut mask = bounds;
		if !layout.is_scrolled_sideways() {
			mask = mask.extend(gpui::Edges {
				left: OVERHANG,
				right: OVERHANG,
				..Default::default()
			});
		}
		if !layout.scrolls(bounds.size.height) {
			mask = mask.extend(gpui::Edges {
				top: OVERHANG,
				bottom: OVERHANG,
				..Default::default()
			});
		}
		window.with_content_mask(Some(ContentMask::new(mask)), |window| {
			self.field.read(cx).paint_selection(&seen.rows, window, cx);
			self.field.read(cx).paint_text(seen, window, cx);
			for chip in &mut seen.chips {
				chip.paint(window, cx);
			}
			self.field.read(cx).paint_caret(&seen.rows, window, cx);
		});
		self.field.read(cx).paint_scrollbar(window, cx);
	}
}

impl Field {
	fn paint_selection(&self, rows: &[(RowIx, Pixels)], window: &mut Window, cx: &App) {
		let selected = self.model.selection().range();
		let Some(layout) = &self.layout else {
			return;
		};
		// An input method marks with lines what it has selected.
		if selected.is_empty() || !self.is_focused || self.model.composing().is_some() {
			return;
		}
		let theme = cx.theme();
		let color = if window.is_window_active() {
			theme.accent_soft
		} else {
			theme.fill_3
		};
		let width = self.bounds.size.width;
		for (row, y) in rows {
			let range = layout.range(*row);
			if range.end < selected.start || selected.end < range.start {
				continue;
			}
			let mut spans = layout.spans(*row, &selected);
			// A break that is selected too shows as the rest of the row.
			if selected.start <= range.end && range.end < selected.end {
				let is_rtl = layout.is_rtl(range.start);
				let end = layout.x_of(*row, range.end);
				let rest = if is_rtl { px(0.)..end } else { end..width };
				match spans.iter_mut().find(|span| {
					if is_rtl {
						span.start <= end
					} else {
						span.end >= end
					}
				}) {
					Some(span) if is_rtl => span.start = px(0.),
					Some(span) => span.end = width.max(span.end),
					None => spans.push(rest),
				}
			}
			for span in spans {
				window.paint_quad(fill(
					self.stretch(span, *y, layout.form().row_height),
					color,
				));
			}
		}
	}

	fn stretch(&self, span: Range<Pixels>, y: Pixels, height: Pixels) -> Bounds<Pixels> {
		Bounds {
			origin: self.bounds.origin + point(span.start, y),
			size: size(span.end - span.start, height),
		}
	}

	fn paint_text(&self, seen: &Seen, window: &mut Window, cx: &App) {
		let theme = cx.theme();
		let Some(layout) = &self.layout else {
			return;
		};
		let row_height = layout.form().row_height;
		if let Some(placeholder) = &seen.placeholder {
			let free = self.bounds.size.width - placeholder.line.width;
			let lead = if self.options.is_centered {
				(free / 2.).max(px(0.))
			} else {
				px(0.)
			};
			let origin = self.bounds.origin + point(lead, px(0.));
			paint_row(placeholder, origin, row_height, |_| theme.text_3, window);
			return;
		}
		let text_color = if self.options.is_disabled {
			theme.text_3
		} else {
			theme.text_1
		};
		let query = self.query.as_ref().map(|query| query.range.clone());
		let composing = self.model.composing();
		for (row, y) in &seen.rows {
			let shaped = layout.shaped(*row);
			let start = layout.range(*row).start;
			let origin = self.bounds.origin + point(layout.lead(*row), *y);
			let color_at = |at: usize| match &query {
				Some(query) if query.contains(&(start + at)) => theme.accent_ink,
				_ => text_color,
			};
			paint_row(shaped, origin, row_height, color_at, window);

			let Some(composing) = &composing else {
				continue;
			};
			let line = &shaped.line;
			let under = *y
				+ underline_y_offset(row_height, line.ascent, line.descent, window.scale_factor());
			let mut underline = |range: &Range<usize>, thickness: Pixels| {
				for span in layout.spans(*row, range) {
					window.paint_underline(
						self.bounds.origin + point(span.start, under),
						span.end - span.start,
						&UnderlineStyle {
							thickness,
							color: Some(text_color),
							wavy: false,
						},
					);
				}
			};
			underline(composing, px(1.));
			let selected = self.model.selection().range();
			if !selected.is_empty() {
				underline(&selected, px(2.));
			}
		}
	}

	fn paint_caret(&self, rows: &[(RowIx, Pixels)], window: &mut Window, cx: &App) {
		let (Some(layout), true) = (&self.layout, self.caret_is_on) else {
			return;
		};
		if !self.is_focused
			|| !window.is_window_active()
			|| !self.can_edit()
			|| !self.model.selection().is_caret()
		{
			return;
		}
		let caret = self.model.selection().head;
		let row = layout.row_of(caret, self.is_at_row_end);
		let Some((_, y)) = rows.iter().find(|(seen, _)| *seen == row) else {
			return;
		};
		let Form {
			shaper, row_height, ..
		} = layout.form();
		let (baseline, _) = shaper.baseline(*row_height);
		let height = (shaper.size * 1.2).round();
		let bottom = *y + baseline + (shaper.size * 0.2).round();
		// Where the placeholder starts when there is nothing written.
		let x = match &self.options.placeholder {
			placeholder if self.is_empty() && self.options.is_centered => {
				let width = shaper.width_of(placeholder, shaper.size, FontWeight::NORMAL);
				((self.bounds.size.width - width) / 2.).max(px(0.))
			}
			_ => layout.x_of(row, caret),
		};
		// A little apart from what is written, and not over the letter that follows.
		let is_last = caret > 0 && caret == layout.range(row).end;
		let x = if is_last && !layout.is_rtl(caret) {
			x + px(1.)
		} else {
			x - px(0.5)
		};
		let x = x.min(self.bounds.size.width - CARET_WIDTH).max(px(-0.5));
		let origin = self.bounds.origin + point(x, bottom - height);
		window.paint_quad(fill(
			Bounds {
				origin: window.pixel_snap_point(origin),
				size: size(CARET_WIDTH, height),
			},
			cx.theme().accent,
		));
	}

	/// It goes out of the text, in the room every box leaves around it.
	fn paint_scrollbar(&self, window: &mut Window, cx: &App) {
		const WIDTH: Pixels = px(4.);
		let height = self.bounds.size.height;
		let Some(layout) = self.layout.as_ref().filter(|_| self.shows_scrollbar) else {
			return;
		};
		if self.is_one_line() || !layout.scrolls(height) {
			return;
		}
		let (above, seen) = layout.progress(height);
		let length = (height * seen).max(px(20.)).min(height);
		let above = (above / (1. - seen).max(f32::EPSILON)).clamp(0., 1.);
		let bounds = Bounds {
			origin: self.bounds.top_right() + point(px(3.), (height - length) * above),
			size: size(WIDTH, length),
		};
		window.paint_quad(fill(bounds, cx.theme().fill_3).corner_radii(WIDTH / 2.));
	}
}

fn paint_row(
	shaped: &Shaped,
	origin: Point<Pixels>,
	row_height: Pixels,
	color_at: impl Fn(usize) -> Hsla,
	window: &mut Window,
) {
	let line = &shaped.line;
	let baseline = origin
		+ point(
			px(0.),
			baseline_in_line(row_height, line.ascent, line.descent, window.scale_factor()),
		);
	let seen = window.content_mask().bounds;
	// No glyph is that wide, and what is further isn't seen.
	let margin = line.font_size * 4.;
	window.paint_layer(|window| {
		for run in &line.runs {
			for glyph in &run.glyphs {
				let at = baseline + glyph.position;
				if at.x < seen.left() - margin || at.x > seen.right() + margin {
					continue;
				}
				let painted = if glyph.is_emoji {
					window.paint_emoji(at, run.font_id, glyph.id, line.font_size)
				} else {
					let color = color_at(glyph.index);
					window.paint_glyph(at, run.font_id, glyph.id, line.font_size, color)
				};
				if let Err(error) = painted {
					log::error!("a character can't be painted: {error:#}");
				}
			}
		}
	});
}

fn listen(field: &Entity<Field>, hitbox: &Hitbox, window: &mut Window) {
	let (pressed, hit) = (field.clone(), hitbox.clone());
	window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
		if phase != DispatchPhase::Bubble || !hit.is_hovered(window) {
			return;
		}
		if press(&pressed, event, window, cx) {
			cx.stop_propagation();
		}
	});
	let dragged = field.clone();
	window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
		if phase != DispatchPhase::Capture || dragged.read(cx).drag.is_none() {
			return;
		}
		dragged.update(cx, |field, cx| {
			if event.dragging() {
				field.on_drag(event.position, window, cx);
			} else {
				field.on_release(cx);
			}
		});
	});
	let released = field.clone();
	window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
		if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
			released.update(cx, |field, cx| field.on_release(cx));
		}
	});
	let (scrolled, hit) = (field.clone(), hitbox.clone());
	window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
		if phase != DispatchPhase::Bubble || !hit.should_handle_scroll(window) {
			return;
		}
		let took_it = scrolled.update(cx, |field, cx| {
			let row_height = field.row_height();
			field.on_wheel(event.delta.pixel_delta(row_height), cx)
		});
		if took_it {
			cx.stop_propagation();
		}
	});
}

/// A click on the field, or on the box around it: says whether it was for it.
pub(crate) fn press(
	field: &Entity<Field>,
	event: &MouseDownEvent,
	window: &mut Window,
	cx: &mut App,
) -> bool {
	if field.read(cx).options.is_disabled {
		return false;
	}
	match event.button {
		MouseButton::Left => field.update(cx, |field, cx| {
			let extends = event.modifiers.shift;
			field.on_press(event.position, event.click_count, extends, window, cx);
		}),
		MouseButton::Middle => field.update(cx, |field, cx| {
			field.on_middle_press(event.position, window, cx);
		}),
		_ => return false,
	}
	// Otherwise what is around the field would take the focus.
	window.prevent_default();
	true
}
