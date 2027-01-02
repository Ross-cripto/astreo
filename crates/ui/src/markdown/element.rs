//! Paints the rows of a message that are in sight and takes the pointer.

use std::ops::Range;

use gpui::{
	A11ySubtreeBuilder, App, AvailableSpace, BorderStyle, Bounds, CursorStyle, DispatchPhase,
	Element, ElementId, Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId,
	LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
	SharedString, Size, Style, TextAlign, TextRun, TransformationMatrix, Window,
	accesskit::{Node, Rect, Role},
	fill, outline, point, px, quad, size,
};

use super::{
	Drag, Markdown, Spot,
	layout::{Arrangement, Ink, Look, Shaped, shape_row},
	parse::{Kind, Marker},
	select::{self, Place, Selection},
};
use crate::{ActiveTheme, Theme, assets::ShapeName};

/// Arrangements kept for the widths layout asks about.
const ARRANGEMENTS: usize = 2;

pub(super) struct MarkdownElement {
	view: Entity<Markdown>,
}

impl MarkdownElement {
	pub fn new(view: Entity<Markdown>) -> Self {
		Self { view }
	}
}

impl Markdown {
	/// Places the rows at a width, and says which arrangement holds them.
	fn arrange(&mut self, width: Pixels, look: &Look, theme: &Theme, window: &Window) -> usize {
		let found = self
			.arrangements
			.iter()
			.position(|arrangement| arrangement.is_for(width, look));
		let at = found.unwrap_or_else(|| {
			let arrangement = Arrangement::new(width, look.clone());
			if self.arrangements.len() < ARRANGEMENTS {
				self.arrangements.push(arrangement);
				self.arrangements.len() - 1
			} else {
				// The one that is not painted makes room.
				let at = (self.shown + 1) % ARRANGEMENTS;
				self.arrangements[at] = arrangement;
				at
			}
		});
		self.arrangements[at].recolor(look);
		self.arrangements[at].arrange(&self.document.rows, theme, window);
		at
	}

	fn shaped(&self, row: usize, lit: Option<u16>, theme: &Theme, window: &Window) -> Shaped {
		let arrangement = &self.arrangements[self.shown];
		let tokens = self.row_tokens(row);
		let ink = Ink {
			theme,
			tokens: &tokens,
			lit,
			files: self.files,
		};
		shape_row(
			&self.document.rows[row],
			arrangement.width,
			arrangement.columns(row),
			arrangement.look(),
			&ink,
			window,
		)
	}

	/// The place of the text closest to a point of the window, and what is under it.
	fn hit(&self, at: Point<Pixels>, window: &Window, cx: &App) -> Option<(Place, Option<Spot>)> {
		let arrangement = self.arrangements.get(self.shown)?;
		let rows = &self.document.rows;
		if rows.is_empty() || arrangement.tops.len() != rows.len() {
			return None;
		}
		let at = at - self.origin;
		if at.y < px(0.) {
			return Some((Place::default(), None));
		}
		let index = arrangement.row_at(at.y);
		let row = &rows[index];
		let shaped = self.shaped(index, None, cx.theme(), window);
		let (top, _) = arrangement.tops[index];
		if at.y >= top + shaped.height && index + 1 == rows.len() {
			let end = Place {
				row: index,
				at: row.text.len(),
			};
			return Some((end, None));
		}
		let at = point(at.x, at.y - top);
		// A cell takes what is to the right of where it starts.
		let segment = shaped
			.segments
			.iter()
			.rev()
			.find(|segment| at.x >= segment.origin.x - px(8.))
			.or(shaped.segments.first());
		let Some(segment) = segment else {
			return Some((Place { row: index, at: 0 }, None));
		};
		let (found, on) = segment.index(at - segment.origin);
		let mut byte = segment.start + found.min(segment.len);
		while !row.text.is_char_boundary(byte) {
			byte -= 1;
		}
		let link = on.then(|| {
			// The closest edge may be that of the next letter, so the pointer is looked up again.
			let inside = link_at(row, byte).or_else(|| {
				let before = row.text[..byte].chars().next_back()?;
				link_at(row, byte - before.len_utf8())
			})?;
			let spot = Spot::Link {
				row: index,
				link: inside,
			};
			self.target(spot).map(|_| spot)
		});
		let spot = link.flatten().or(match row.kind {
			Kind::Code { code, .. } => Some(Spot::Code(code)),
			_ => None,
		});
		Some((
			Place {
				row: index,
				at: byte,
			},
			spot,
		))
	}

	/// The word or line around a place.
	fn whole(&self, place: Place, lines: bool) -> (Place, Place) {
		let Some(row) = self.document.rows.get(place.row) else {
			return (place, place);
		};
		let range = if lines {
			select::line(&row.text, place.at)
		} else {
			select::word(&row.text, place.at)
		};
		let end = |at| Place { row: place.row, at };
		(end(range.start), end(range.end))
	}

	fn down(&mut self, event: &MouseDownEvent, window: &Window, cx: &mut gpui::Context<Self>) {
		let Some((place, spot)) = self.hit(event.position, window, cx) else {
			return;
		};
		self.chosen = None;
		self.pressed = spot.filter(|spot| matches!(spot, Spot::Link { .. }));
		match event.click_count {
			1 => {
				let anchor = if event.modifiers.shift && !self.selection.is_empty() {
					self.selection.anchor
				} else {
					place
				};
				self.selection = Selection {
					anchor,
					head: place,
				};
				self.drag = Some(Drag::Letters);
			}
			clicks => {
				let lines = clicks > 2;
				let from = self.whole(place, lines);
				self.selection = Selection {
					anchor: from.0,
					head: from.1,
				};
				self.drag = Some(Drag::Whole { lines, from });
				self.pressed = None;
			}
		}
		cx.notify();
	}

	fn moved(
		&mut self,
		event: &MouseMoveEvent,
		over: bool,
		window: &Window,
		cx: &mut gpui::Context<Self>,
	) {
		if let Some(drag) = self.drag {
			if event.pressed_button != Some(MouseButton::Left) {
				self.drag = None;
				return;
			}
			let Some((place, _)) = self.hit(event.position, window, cx) else {
				return;
			};
			let selection = match drag {
				Drag::Letters => Selection {
					head: place,
					..self.selection
				},
				Drag::Whole { lines, from } => {
					let (start, end) = self.whole(place, lines);
					if place < from.0 {
						Selection {
							anchor: from.1,
							head: start,
						}
					} else {
						Selection {
							anchor: from.0,
							head: end,
						}
					}
				}
			};
			if selection != self.selection {
				self.selection = selection;
				cx.notify();
			}
			return;
		}
		let spot = over
			.then(|| self.hit(event.position, window, cx))
			.flatten()
			.and_then(|(_, spot)| spot);
		if spot != self.hovered {
			self.hovered = spot;
			self.pointer = event.position;
			if !matches!(spot, Some(Spot::Code(code)) if self.copied == Some(code)) {
				self.copied = None;
			}
			cx.notify();
		}
	}

	fn up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut gpui::Context<Self>) {
		self.drag = None;
		let Some(pressed) = self.pressed.take() else {
			return;
		};
		let spot = self
			.hit(event.position, window, cx)
			.and_then(|(_, spot)| spot);
		if spot == Some(pressed) && self.selection.is_empty() {
			self.activate(pressed, cx);
		}
	}
}

impl Markdown {
	/// What a screen reader is told: every row, in sight or not, and where it is.
	fn spoken(&self, bounds: Bounds<Pixels>, scale: f32) -> Vec<(usize, Node)> {
		let Some(arrangement) = self.arrangements.get(self.shown) else {
			return Vec::new();
		};
		let rows = self.document.rows.iter().enumerate();
		rows.filter(|(_, row)| !row.text.is_empty())
			.map(|(index, row)| {
				let mut node = match row.kind {
					Kind::Heading(level) => {
						let mut node = Node::new(Role::Heading);
						node.set_level(level.into());
						node.set_label(row.text.as_str());
						node
					}
					_ => {
						let mut node = Node::new(Role::Label);
						node.set_value(row.prefix() + &row.text);
						node
					}
				};
				let next = arrangement.tops.get(index + 1);
				let bottom = next.map_or(arrangement.height, |(top, gap)| *top - *gap);
				let bounds = Bounds::from_corners(
					point(bounds.left(), bounds.top() + arrangement.tops[index].0),
					point(bounds.right(), bounds.top() + bottom),
				);
				let pixels = |at: Pixels| f64::from(f32::from(at) * scale);
				node.set_bounds(Rect {
					x0: pixels(bounds.left()),
					y0: pixels(bounds.top()),
					x1: pixels(bounds.right()),
					y1: pixels(bounds.bottom()),
				});
				(index, node)
			})
			.collect()
	}
}

fn link_at(row: &super::parse::Row, byte: usize) -> Option<u16> {
	let mut end = 0;
	let run = row.runs.iter().find(|run| {
		end += run.len;
		byte < end
	})?;
	run.style.link
}

pub(super) struct Painted {
	rows: Vec<(usize, Shaped)>,
	hitbox: Hitbox,
	/// Empty while no screen reader is there.
	spoken: Vec<(usize, Node)>,
}

impl Element for MarkdownElement {
	type RequestLayoutState = ();
	type PrepaintState = Painted;

	fn id(&self) -> Option<ElementId> {
		Some("text".into())
	}

	fn a11y_role(&self) -> Option<Role> {
		Some(Role::Document)
	}

	fn a11y_synthetic_children(&mut self, painted: &mut Painted, builder: &mut A11ySubtreeBuilder) {
		for (row, node) in painted.spoken.drain(..) {
			builder.push_child(builder.synthetic_node_id(row), node);
		}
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
		let mut look = Look::of(&window.text_style(), window);
		look.strong_links = self.view.read(cx).strong_links;
		let view = self.view.clone();
		let layout = window.request_measured_layout(
			Style::default(),
			move |known, available, window, cx| {
				let theme = cx.theme();
				let width = known.width.or(match available.width {
					AvailableSpace::Definite(width) => Some(width),
					_ => None,
				});
				view.update(cx, |view, _| {
					// A question about the narrowest or widest it could be is not worth laying
					// everything out again.
					let width = width.unwrap_or_else(|| {
						view.arrangements
							.get(view.shown)
							.map_or(px(620.), |arrangement| arrangement.width)
					});
					let at = view.arrange(width, &look, theme, window);
					let height = view.arrangements[at].height;
					Size { width, height }
				})
			},
		);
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
	) -> Painted {
		let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
		let seen = window.content_mask().bounds;
		let mut look = Look::of(&window.text_style(), window);
		look.strong_links = self.view.read(cx).strong_links;
		let theme = cx.theme();
		let rows = self.view.update(cx, |view, _| {
			view.shown = view.arrange(bounds.size.width, &look, theme, window);
			view.origin = point(window.text_left(bounds), bounds.top());
			view.seen_from = (seen.top() - bounds.top()).max(px(0.));
			let arrangement = &view.arrangements[view.shown];
			let first = arrangement.row_at(seen.top() - bounds.top());
			let lit = match view.hovered.or(view.chosen) {
				Some(Spot::Link { row, link }) => Some((row, link)),
				_ => None,
			};
			(first..view.document.rows.len())
				.take_while(|row| arrangement.tops[*row].0 + bounds.top() < seen.bottom())
				.map(|row| {
					let lit = lit.and_then(|(at, link)| (at == row).then_some(link));
					(row, view.shaped(row, lit, theme, window))
				})
				.collect()
		});
		let spoken = match window.is_a11y_active() {
			true => self.view.read(cx).spoken(bounds, window.scale_factor()),
			false => Vec::new(),
		};
		Painted {
			rows,
			hitbox,
			spoken,
		}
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
		let theme = cx.theme();
		self.view.update(cx, |view, cx| {
			let focused = view.focus.is_focused(window);
			paint_rows(view, bounds, &painted.rows, focused, theme, window, cx);
		});
		let view = self.view.read(cx);

		let hitbox = painted.hitbox.clone();
		match view.hovered {
			Some(Spot::Link { .. }) => window.set_cursor_style(CursorStyle::PointingHand, &hitbox),
			_ => window.set_cursor_style(CursorStyle::IBeam, &hitbox),
		}
		let entity = self.view.clone();
		let over = hitbox.clone();
		window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
			if phase == DispatchPhase::Bubble
				&& event.button == MouseButton::Left
				&& over.is_hovered(window)
			{
				entity.update(cx, |view, cx| view.down(event, window, cx));
			}
		});
		let entity = self.view.clone();
		let mask = window.content_mask().bounds.intersect(&bounds);
		window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
			if phase == DispatchPhase::Bubble {
				// By the box and not the hitbox, so the button over the code keeps itself there.
				let over = mask.contains(&event.position);
				entity.update(cx, |view, cx| view.moved(event, over, window, cx));
			}
		});
		let entity = self.view.clone();
		window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
			if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
				entity.update(cx, |view, cx| view.up(event, window, cx));
			}
		});
	}
}

fn paint_rows(
	view: &Markdown,
	bounds: Bounds<Pixels>,
	rows: &[(usize, Shaped)],
	focused: bool,
	theme: &Theme,
	window: &mut Window,
	cx: &mut App,
) {
	let Some(arrangement) = view.arrangements.get(view.shown) else {
		return;
	};
	let left = bounds.left();
	let text_left = view.origin.x;
	let right = bounds.right();
	let mut carded = None;
	for (index, shaped) in rows {
		let index = *index;
		let row = &view.document.rows[index];
		let (top, gap) = arrangement.tops[index];
		let top = bounds.top() + top;
		let x = left + px(f32::from(row.x));

		for bar in &row.quotes {
			// The line of a quote runs through the room between its rows.
			let joined = index > 0 && view.document.rows[index - 1].quotes.contains(bar);
			let from = if joined { top - gap } else { top };
			let origin = point(left + px(f32::from(*bar)), from);
			let size = size(px(2.), top + shaped.height - from);
			window.paint_quad(fill(Bounds::new(origin, size), theme.line_2));
		}

		match &row.kind {
			Kind::Code { code, .. } => {
				if carded != Some(*code) {
					carded = Some(*code);
					code_card(view, *code, arrangement, bounds, x, theme, window);
				}
			}
			Kind::Rule => {
				let line = Bounds::new(point(x, top), size(right - x, px(1.)));
				window.paint_quad(fill(line, theme.line_2));
			}
			Kind::Cells { head, .. } => {
				let wide = arrangement
					.columns(index)
					.iter()
					.fold(px(0.), |sum, column| sum + *column);
				let line = Bounds::new(point(x, top + shaped.height - px(1.)), size(wide, px(1.)));
				let color = if *head { theme.line_3 } else { theme.line_1 };
				window.paint_quad(fill(line, color));
			}
			_ => {}
		}

		if let Some((marker, step)) = row.marker {
			paint_marker(
				marker,
				point(x, top),
				px(f32::from(step)),
				shaped,
				theme,
				window,
				cx,
			);
		}

		let selected = focused
			.then(|| view.selection.in_row(index, &row.text))
			.flatten();
		for segment in &shaped.segments {
			let origin = point(text_left + segment.origin.x, top + segment.origin.y);
			let whole = segment.start..segment.start + segment.len;
			for range in code_ranges(row) {
				let Some(range) = clip(&range, &whole) else {
					continue;
				};
				for (at, width) in segment.boxes(range) {
					let height = px(18.).min(segment.line_height);
					let spare = (segment.line_height - height) / 2.;
					let tint = Bounds::new(
						point(origin.x + at.x - px(3.), origin.y + at.y + spare),
						size(width + px(2.), height),
					);
					window.paint_quad(fill(tint, theme.fill_2).corner_radii(px(5.)));
				}
			}
			if let Some(selected) = &selected
				&& (selected.start < whole.end && selected.end > whole.start
					|| whole.is_empty() && selected.contains(&whole.start))
			{
				let range = selected.start.saturating_sub(segment.start)
					..selected
						.end
						.min(whole.end + 1)
						.saturating_sub(segment.start);
				for (at, width) in segment.boxes(range) {
					let mark = Bounds::new(origin + at, size(width, segment.line_height));
					window.paint_quad(fill(mark, selection_color(theme)));
				}
			}
			let mut line_top = origin.y;
			for line in &segment.lines {
				// A line that can't be painted leaves its room empty.
				line.paint(
					point(origin.x, line_top),
					segment.line_height,
					TextAlign::Left,
					None,
					window,
					cx,
				)
				.ok();
				line_top += line.size(segment.line_height).height;
			}
		}
	}
}

fn selection_color(theme: &Theme) -> Hsla {
	theme.accent.opacity(0.28)
}

/// The part of `range` inside `whole`, from the start of `whole`.
fn clip(range: &Range<usize>, whole: &Range<usize>) -> Option<Range<usize>> {
	let (start, end) = (range.start.max(whole.start), range.end.min(whole.end));
	(start < end).then(|| start - whole.start..end - whole.start)
}

/// The names from the code in a row, each as one stretch.
fn code_ranges(row: &super::parse::Row) -> impl Iterator<Item = Range<usize>> + '_ {
	let mut at = 0;
	let mut runs = row.runs.iter().peekable();
	std::iter::from_fn(move || {
		if matches!(row.kind, Kind::Code { .. }) {
			return None;
		}
		loop {
			let run = runs.next()?;
			let start = at;
			at += run.len;
			if run.style.code {
				while let Some(more) = runs.next_if(|more| more.style.code) {
					at += more.len;
				}
				return Some(start..at);
			}
		}
	})
}

fn code_card(
	view: &Markdown,
	code: usize,
	arrangement: &Arrangement,
	bounds: Bounds<Pixels>,
	x: Pixels,
	theme: &Theme,
	window: &mut Window,
) {
	let Some(rows) = view.document.codes.get(code).map(|code| code.rows.clone()) else {
		return;
	};
	let Some((top, _)) = arrangement.tops.get(rows.start) else {
		return;
	};
	let end = arrangement
		.tops
		.get(rows.end)
		.map_or(arrangement.height, |(next, gap)| *next - *gap);
	let chosen = view.chosen == Some(Spot::Code(code)) && view.focus.is_focused(window);
	let card = Bounds::new(
		point(x, bounds.top() + *top),
		size(bounds.right() - x, end - *top),
	);
	let edge = if chosen {
		theme.focus_ring
	} else {
		theme.line_1
	};
	window.paint_quad(quad(
		card,
		px(10.),
		theme.card,
		px(1.),
		edge,
		BorderStyle::Solid,
	));
}

fn paint_marker(
	marker: Marker,
	content: Point<Pixels>,
	step: Pixels,
	shaped: &Shaped,
	theme: &Theme,
	window: &mut Window,
	cx: &mut App,
) {
	let Some(segment) = shaped.segments.first() else {
		return;
	};
	let line = segment.line_height;
	let y = content.y + segment.origin.y;
	let left = content.x - step;
	match marker {
		Marker::Bullet => {
			let dot = Bounds::new(
				point(left + px(6.), y + (line - px(4.)) / 2.),
				size(px(4.), px(4.)),
			);
			window.paint_quad(fill(dot, theme.text_3).corner_radii(px(2.)));
		}
		Marker::Number(number) => {
			let text = SharedString::from(format!("{number}."));
			let style = window.text_style();
			let run = TextRun {
				len: text.len(),
				color: theme.text_3,
				..style.to_run(text.len())
			};
			let size = style.font_size.to_pixels(window.rem_size());
			let shaped = window.text_system().shape_line(text, size, &[run], None);
			let origin = point(content.x - shaped.width - px(7.), y);
			shaped
				.paint(origin, line, TextAlign::Left, None, window, cx)
				.ok();
		}
		Marker::Task(done) => {
			let ring = Bounds::new(
				point(left + px(1.), y + (line - px(14.)) / 2.),
				size(px(14.), px(14.)),
			);
			if done {
				window.paint_quad(fill(ring, theme.ok).corner_radii(px(7.)));
				window
					.paint_svg(
						ring,
						ShapeName::Done.path().into(),
						None,
						TransformationMatrix::unit(),
						theme.pane,
						cx,
					)
					.ok();
			} else {
				window.paint_quad(
					outline(ring, theme.line_3, BorderStyle::Solid).corner_radii(px(7.)),
				);
			}
		}
	}
}
