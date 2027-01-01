//! Text with mentions in it that is only read, such as a message that was sent.

use std::{cell::RefCell, rc::Rc};

use gpui::{
	AnyElement, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId,
	InspectorElementId, LayoutId, Pixels, Point, Style, Window, point, px, size,
};

use super::{
	chip::{chip_height, chip_width, prepaint_chip},
	content::{Content, Piece},
	element::paint_row,
	layout::{Form, Layout, RowIx},
	shape::Shaper,
};
use crate::{ActiveTheme, text::text_scale};

/// As wide as what it says, up to the room there is.
pub struct MentionText {
	content: Content,
	size: Pixels,
	row_height: Pixels,
	layout: Rc<RefCell<Option<Layout>>>,
}

/// `size` and `line` are those of the letters and of each row, in pixels, and grow with the size the
/// person chose.
pub fn mention_text(pieces: impl IntoIterator<Item = Piece>, size: f32, line: f32) -> MentionText {
	MentionText {
		content: Content::from_pieces(pieces),
		size: px(size),
		row_height: px(line),
		layout: Rc::default(),
	}
}

impl MentionText {
	fn row_height(&self, window: &Window) -> Pixels {
		self.row_height * text_scale(window)
	}

	fn shaper(&self, window: &Window) -> Shaper {
		let text_scale = text_scale(window);
		Shaper {
			text_system: window.text_system().clone(),
			font: window.text_style().font(),
			size: self.size * text_scale,
			text_scale,
			scale: window.scale_factor(),
		}
	}
}

/// Lays the text out in some width, and says the room it takes.
fn arrange(
	layout: &mut Option<Layout>,
	content: &Content,
	shaper: &Shaper,
	width: Pixels,
	row_height: Pixels,
) -> gpui::Size<Pixels> {
	let form = Form {
		shaper: shaper.clone(),
		width,
		row_height,
		wraps: true,
		is_centered: false,
	};
	let layout = layout.get_or_insert_with(|| Layout::new(form.clone()));
	layout.set_form(form);
	layout.sync(content, 0, None, |mention| chip_width(mention, shaper));
	let rows = layout.count_rows(usize::MAX);
	let widest = layout
		.seen(row_height * rows as f32)
		.iter()
		.map(|(row, _)| layout.shaped(*row).line.width)
		.fold(px(0.), Pixels::max);
	size(widest.min(width), row_height * rows as f32)
}

/// What is going to be painted, with the height each row starts at.
#[derive(Default)]
pub struct Placed {
	origin: Point<Pixels>,
	rows: Vec<(RowIx, Pixels)>,
	chips: Vec<AnyElement>,
}

impl Element for MentionText {
	type RequestLayoutState = ();
	type PrepaintState = Placed;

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
		_: &mut App,
	) -> (LayoutId, ()) {
		let shaper = self.shaper(window);
		let row_height = self.row_height(window);
		let (layout, content) = (self.layout.clone(), self.content.clone());
		let id = window.request_measured_layout(Style::default(), move |known, available, _, _| {
			let width = known.width.unwrap_or(match available.width {
				AvailableSpace::Definite(width) => width,
				AvailableSpace::MinContent => px(1.),
				AvailableSpace::MaxContent => Pixels::MAX,
			});
			arrange(
				&mut layout.borrow_mut(),
				&content,
				&shaper,
				width,
				row_height,
			)
		});
		(id, ())
	}

	fn prepaint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		bounds: Bounds<Pixels>,
		_: &mut (),
		window: &mut Window,
		cx: &mut App,
	) -> Self::PrepaintState {
		let shaper = self.shaper(window);
		let mut layout = self.layout.borrow_mut();
		// The room was rounded to whole pixels of the screen, which must not break another row.
		let width = bounds.size.width + px(1.);
		let row_height = self.row_height(window);
		arrange(&mut layout, &self.content, &shaper, width, row_height);
		let Some(layout) = &*layout else {
			return Default::default();
		};
		let rows = layout.seen(bounds.size.height);
		let origin = point(window.text_left(bounds), bounds.top());
		let (baseline, x_height) = shaper.baseline(row_height);
		let above = baseline - x_height / 2. - chip_height(shaper.text_scale) / 2. - px(1.);
		let mut chips = Vec::new();
		for (row, y) in &rows {
			for (at, mention) in self.content.mentions_in(&layout.range(*row)) {
				let after = at + super::MENTION.len_utf8();
				for span in layout.spans(*row, &(*at..after)) {
					let origin = bounds.origin + point(span.start, *y + above);
					let width = span.end - span.start;
					let chip = prepaint_chip(mention, origin, width, false, &shaper, window, cx);
					chips.push(chip);
				}
			}
		}
		Placed {
			origin,
			rows,
			chips,
		}
	}

	fn paint(
		&mut self,
		_: Option<&GlobalElementId>,
		_: Option<&InspectorElementId>,
		_: Bounds<Pixels>,
		_: &mut (),
		Placed {
			origin,
			rows,
			chips,
		}: &mut Placed,
		window: &mut Window,
		cx: &mut App,
	) {
		let layout = self.layout.borrow();
		let Some(layout) = &*layout else {
			return;
		};
		let color = cx.theme().text_1;
		let row_height = self.row_height(window);
		for (row, y) in rows {
			let origin = *origin + point(layout.lead(*row), *y);
			paint_row(layout.shaped(*row), origin, row_height, |_| color, window);
		}
		for chip in chips {
			chip.paint(window, cx);
		}
	}
}
