//! What the system's input methods ask and write: letters, dead keys, other alphabets, dictation
//! and emoji. They count in UTF-16.

use std::ops::Range;

use gpui::{
	Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point, TextInputConfiguration,
	UTF16Selection, Window, point, size,
};

use super::{Field, content::Content, model::Selection};

fn to_utf16(text: &str, at: usize) -> usize {
	text[..at].encode_utf16().count()
}

/// The offset of a place counted in UTF-16, or the end of the text when it is past it.
fn from_utf16(text: &str, at: usize) -> usize {
	let mut count = 0;
	for (offset, character) in text.char_indices() {
		if count >= at {
			return offset;
		}
		count += character.len_utf16();
	}
	text.len()
}

fn range_to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
	let start = to_utf16(text, range.start);
	start..start + text[range.clone()].encode_utf16().count()
}

fn range_from_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
	let start = from_utf16(text, range.start);
	let length = range.end.saturating_sub(range.start);
	start..start + from_utf16(&text[start..], length)
}

impl EntityInputHandler for Field {
	fn text_for_range(
		&mut self,
		range: Range<usize>,
		adjusted: &mut Option<Range<usize>>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<String> {
		let text = self.model.text();
		let range = range_from_utf16(text, &range);
		*adjusted = Some(range_to_utf16(text, &range));
		Some(text[range].to_owned())
	}

	fn selected_text_range(
		&mut self,
		_: bool,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<UTF16Selection> {
		let selection = self.model.selection();
		Some(UTF16Selection {
			range: range_to_utf16(self.model.text(), &selection.range()),
			reversed: selection.head < selection.anchor,
		})
	}

	fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
		let composing = self.model.composing()?;
		Some(range_to_utf16(self.model.text(), &composing))
	}

	fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
		if self.model.finish_composing() {
			cx.notify();
		}
	}

	fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
		self.take_pasted(item, window, cx);
	}

	fn replace_text_in_range(
		&mut self,
		range: Option<Range<usize>>,
		text: &str,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		// The enter that sends also comes as a letter, which would take the place of what is selected.
		if !self.can_edit() || (self.is_one_line() && text == "\n") {
			return;
		}
		let range = range.map(|range| range_from_utf16(self.model.text(), &range));
		let content = self.fit(Content::from_text(text));
		if self.model.write(range, content) {
			self.edited(window, cx);
		} else {
			cx.notify();
		}
	}

	fn replace_and_mark_text_in_range(
		&mut self,
		range: Option<Range<usize>>,
		text: &str,
		selected: Option<Range<usize>>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		if !self.can_edit() {
			return;
		}
		let range = range.map(|range| range_from_utf16(self.model.text(), &range));
		let content = self.fit(Content::from_text(text));
		let selected = selected.map(|selected| range_from_utf16(content.text(), &selected));
		self.model.compose(range, content, selected);
		self.edited(window, cx);
	}

	fn bounds_for_range(
		&mut self,
		range: Range<usize>,
		_: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Bounds<Pixels>> {
		let range = range_from_utf16(self.model.text(), &range);
		let origin = self.bounds.origin;
		let height = self.bounds.size.height;
		let layout = self.layout()?;
		let row = layout.row_of(range.start, false);
		let start = layout.x_of(row, range.start);
		let end = layout.x_of(row, range.end.min(layout.range(row).end));
		let y = layout.y_of(row, height);
		Some(Bounds {
			origin: origin + point(start.min(end), y),
			size: size((end - start).abs(), layout.form().row_height),
		})
	}

	fn selection_bounds_for_range(
		&mut self,
		range: Range<usize>,
		_: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Vec<Bounds<Pixels>> {
		let range = range_from_utf16(self.model.text(), &range);
		let origin = self.bounds.origin;
		let height = self.bounds.size.height;
		let Some(layout) = self.layout() else {
			return Vec::new();
		};
		let row_height = layout.form().row_height;
		layout
			.seen(height)
			.into_iter()
			.flat_map(|(row, y)| {
				layout
					.spans(row, &range)
					.into_iter()
					.map(move |span| Bounds {
						origin: origin + point(span.start, y),
						size: size(span.end - span.start, row_height),
					})
			})
			.collect()
	}

	fn character_index_for_point(
		&mut self,
		position: Point<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<usize> {
		if !self.bounds.contains(&position) {
			return None;
		}
		let (at, _) = self.offset_at(position);
		Some(to_utf16(self.model.text(), at))
	}

	fn set_selected_text_range(
		&mut self,
		range: Range<usize>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let range = range_from_utf16(self.model.text(), &range);
		self.model.select(Selection::of(range));
		self.is_at_row_end = false;
		self.column = None;
		self.caret_moved(window, cx);
	}

	fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
		Some(self.model.text().encode_utf16().count())
	}

	fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
		self.can_edit()
	}

	fn text_input_configuration(
		&mut self,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> TextInputConfiguration {
		TextInputConfiguration::default()
	}
}
