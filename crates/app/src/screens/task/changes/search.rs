//! Finding some words in the changes.

use std::ops::Range;

use astreo_engine::Row;
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, SearchField, Searched, TextExt, float, icon,
	icon_button,
};
use gpui::{
	Context, Div, Entity, Focusable, KeyDownEvent, Subscription, Window, div, prelude::*, px,
};

use super::{ChangesView, Place, page::places_of};
use crate::text::review as text;

pub struct Search {
	pub field: Entity<SearchField>,
	/// Every place where the words are, in the order of the page.
	found: Vec<(Place, Range<usize>)>,
	/// The one the person is at.
	at: usize,
	_subscription: Subscription,
}

impl ChangesView {
	pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		if self.search.is_none() {
			let field = cx.new(|cx| {
				let mut field = SearchField::new(cx);
				field.set_placeholder(text::search_changes(cx));
				field
			});
			let subscription = cx.subscribe(&field, |this, _, _: &Searched, cx| {
				this.find(cx);
				this.go_to_found(0, cx);
			});
			self.search = Some(Search {
				field,
				found: Vec::new(),
				at: 0,
				_subscription: subscription,
			});
		}
		if let Some(search) = &self.search {
			search.field.focus_handle(cx).focus(window, cx);
		}
		cx.notify();
	}

	/// Looks for the words again. The person is at the first one from what is in sight on.
	pub fn find(&mut self, cx: &mut Context<Self>) {
		let Some(search) = &mut self.search else {
			return;
		};
		let wanted = search.field.read(cx).text();
		let top = self.list.logical_scroll_top().item_ix;
		search.found.clear();
		let mut first = None;
		for (index, item) in self.items.iter().enumerate() {
			let Some(file) = item.file() else {
				continue;
			};
			for row in item.rows() {
				let Some(Row::Line(line)) = self.changes.files[file].rows.get(row) else {
					continue;
				};
				let places = places_of(wanted, &line.code.text);
				if index >= top && first.is_none() && !places.is_empty() {
					first = Some(search.found.len());
				}
				let places = places.into_iter().map(|place| ((file, row), place));
				search.found.extend(places);
			}
		}
		search.at = first.unwrap_or(0);
		cx.notify();
	}

	/// Goes to the one that is `step` further, and around when there are no more.
	fn go_to_found(&mut self, step: isize, cx: &mut Context<Self>) {
		let Some(search) = self
			.search
			.as_mut()
			.filter(|search| !search.found.is_empty())
		else {
			return;
		};
		let count = search.found.len() as isize;
		search.at = (search.at as isize + step).rem_euclid(count) as usize;
		let ((file, row), letters) = search.found[search.at].clone();
		let shows = |item: &super::Item| item.file() == Some(file) && item.rows().any(|r| r == row);
		if let Some(index) = self.items.iter().position(shows) {
			self.list.scroll_to_reveal_item(index);
		}
		if let Some(Row::Line(line)) = self.changes.files[file].rows.get(row) {
			self.slide.reveal(&line.code.text, &letters);
		}
		cx.notify();
	}

	/// What is found in a line, and whether each is the one the person is at.
	pub fn found_in(
		&self,
		place: Place,
		code: &str,
		cx: &Context<Self>,
	) -> Vec<(Range<usize>, bool)> {
		let Some(search) = &self.search else {
			return Vec::new();
		};
		let here = search.found.get(search.at);
		places_of(search.field.read(cx).text(), code)
			.into_iter()
			.map(|found| {
				let is_here = here.is_some_and(|(at, range)| *at == place && *range == found);
				(found, is_here)
			})
			.collect()
	}

	fn search_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		match event.keystroke.key.as_str() {
			"enter" if event.keystroke.modifiers.shift => self.go_to_found(-1, cx),
			"enter" => self.go_to_found(1, cx),
			"escape" => {
				self.leave(window, cx);
			}
			_ => return,
		}
		cx.stop_propagation();
	}

	pub fn search_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
		let theme = cx.theme();
		let search = self.search.as_ref()?;
		let empty = search.field.read(cx).text().is_empty();
		let count = search.found.len();
		let said = if count == 0 {
			text::nothing_found(cx).to_owned()
		} else {
			text::found_of(search.at + 1, count, cx)
		};
		let small = |id: &'static str, glyph, name: &'static str| {
			icon_button(id, glyph, name)
				.size(24., 12.)
				.radius(6.)
				.hint(HintSide::Below, HintAlign::Right)
		};
		Some(
			float(cx)
				.absolute()
				.top(px(8.))
				.right(px(16.))
				.occlude()
				.w(px(320.))
				.flex()
				.items_center()
				.gap(px(2.))
				.h(px(36.))
				.pl(px(12.))
				.pr(px(6.))
				.rounded(px(10.))
				.sans()
				.type_size(13., 18.)
				// It takes the keys of the page away while it is written in.
				.key_context("Field")
				.on_key_down(cx.listener(Self::search_keys))
				.child(icon(IconName::Search).size(13.).color(theme.text_3))
				.child(
					div()
						.flex_1()
						.min_w_0()
						.flex()
						.ml(px(6.))
						.child(search.field.clone()),
				)
				.when(!empty, |bar| {
					bar.child(
						div()
							.flex_none()
							.mx(px(6.))
							.tabular()
							.text_size(px(12.))
							.text_color(theme.text_3)
							.child(said),
					)
				})
				.when(count > 1, |bar| {
					bar.child(
						small(
							"previous-found",
							IconName::ChevronLeft,
							text::previous_found(cx),
						)
						.key("⇧⏎")
						.on_click(cx.listener(|this, _, _, cx| this.go_to_found(-1, cx))),
					)
					.child(
						small("next-found", IconName::ChevronRight, text::next_found(cx))
							.key("⏎")
							.on_click(cx.listener(|this, _, _, cx| this.go_to_found(1, cx))),
					)
				})
				.child(
					small("close-search", IconName::Close, text::close_search(cx))
						.key("esc")
						.on_click(cx.listener(|this, _, window, cx| {
							this.leave(window, cx);
						})),
				),
		)
	}
}
