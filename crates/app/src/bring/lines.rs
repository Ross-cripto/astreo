//! Some lines of a file, chosen to bring them.

use std::{ops::Range, sync::Arc};

use astreo_engine::{Brought, CodeText};
use astreo_ui::{ActiveTheme, IconName, MONO, TextExt, code_text, icon_button};
use gpui::{
	AnyElement, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Role, ScrollStrategy,
	UniformListScrollHandle, div, prelude::*, px, uniform_list,
};

use super::{
	Bring, hints,
	item::{column, first_to_be_cut},
};
use crate::{look, text::search as text};

const LINE: f32 = 20.;
const IN_SIGHT: usize = 14;

pub struct Lines {
	pub path: String,
	/// The line that the keys move, from 0.
	head: usize,
	/// The other end, when there is more than one.
	tail: Option<usize>,
	scroll: UniformListScrollHandle,
}

impl Lines {
	/// Starts with some lines, or the first.
	pub fn new(path: String, chosen: Option<Range<usize>>) -> Self {
		let scroll = UniformListScrollHandle::new();
		let (head, tail) = match chosen {
			Some(lines) => {
				scroll.scroll_to_item(lines.start, ScrollStrategy::Center);
				(lines.end, Some(lines.start))
			}
			None => (0, None),
		};
		Self {
			path,
			head,
			tail,
			scroll,
		}
	}

	/// The first and the last.
	fn chosen(&self) -> (usize, usize) {
		let tail = self.tail.unwrap_or(self.head);
		(self.head.min(tail), self.head.max(tail))
	}

	pub fn step(&mut self, down: bool, count: usize) {
		self.head = if down {
			(self.head + 1).min(count.saturating_sub(1))
		} else {
			self.head.saturating_sub(1)
		};
		self.scroll
			.scroll_to_item(self.head, ScrollStrategy::Nearest);
	}

	/// From here on the keys take more lines, or only move again.
	pub fn take_more(&mut self) {
		self.tail = match self.tail {
			Some(_) => None,
			None => Some(self.head),
		};
	}

	pub fn brought(&self, count: usize) -> Option<Brought> {
		let (first, last) = self.chosen();
		(last < count).then(|| Brought::Lines {
			path: self.path.clone(),
			first: first as u32 + 1,
			last: last as u32 + 1,
		})
	}
}

impl Bring {
	pub(super) fn render_lines(&self, lines: &Lines, cx: &mut Context<Self>) -> Div {
		let theme = cx.theme();
		let (folder, name) = lines
			.path
			.split_at(lines.path.rfind('/').map_or(0, |at| at + 1));
		let (first, last) = lines.chosen();
		let chosen = if first == last {
			text::line(first as u32 + 1, cx)
		} else {
			text::lines(first as u32 + 1, last as u32 + 1, cx)
		};
		let read = self.lines_of(&lines.path, cx);
		let has_lines = matches!(&read, Some(Some(code)) if !code.is_empty());
		let back = icon_button("back", IconName::ChevronLeft, text::back(cx))
			.size(22., 12.)
			.on_click(cx.listener(|this, _, _, cx| this.leave_lines(cx)));
		let head = div()
			.flex_none()
			.flex()
			.items_center()
			.gap(px(10.))
			.h(px(34.))
			.px(px(10.))
			.child(column(back))
			.child(
				div()
					.min_w_0()
					.truncate()
					.type_size(14., 20.)
					.child(name.to_owned()),
			)
			.child(first_to_be_cut(
				div()
					.min_w_0()
					.truncate()
					.text_color(theme.text_3)
					.child(folder.to_owned()),
			))
			.when(has_lines, |head| {
				head.child(
					div()
						.ml_auto()
						.flex_none()
						.tabular()
						.text_size(px(12.))
						.text_color(theme.text_2)
						.child(chosen),
				)
			});
		let body = match read {
			Some(Some(code)) if !code.is_empty() => self.render_code(lines, code, cx),
			Some(_) => div()
				.h(px(34.))
				.pl(px(42.))
				.flex()
				.items_center()
				.text_color(theme.text_3)
				.child(text::not_text(cx))
				.into_any_element(),
			None => div().h(px(LINE)).into_any_element(),
		};
		div()
			.min_h_0()
			.flex()
			.flex_col()
			.child(head)
			.child(body)
			.child(
				hints(cx)
					.when(has_lines, |hints| {
						hints
							.child(self.hint("bring-it", "⏎", text::bring_it(cx), Self::choose, cx))
							.child(self.hint(
								"more-lines",
								"→",
								text::more_lines(cx),
								|this, _, cx| this.go_in(cx),
								cx,
							))
					})
					.child(self.hint(
						"leave-lines",
						text::escape(cx),
						text::back(cx),
						|this, _, cx| this.leave_lines(cx),
						cx,
					)),
			)
	}

	fn render_code(
		&self,
		lines: &Lines,
		code: Arc<[CodeText]>,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let digits = code.len().to_string().len() as f32;
		let height = LINE * code.len().min(IN_SIGHT) as f32;
		let rows = cx.processor(move |this, seen: Range<usize>, _, cx| {
			let (first, last) = this.lines.as_ref().map_or((1, 0), |lines| lines.chosen());
			seen.map(|index| {
				let is_chosen = (first..=last).contains(&index);
				line(index, &code[index], is_chosen, digits, cx)
			})
			.collect()
		});
		div()
			.flex_1()
			.min_h(px(LINE * 2.))
			.mt(px(2.))
			.rounded(px(6.))
			.overflow_hidden()
			.child(
				uniform_list("lines", code_len(&self.lines_of(&lines.path, cx)), rows)
					.track_scroll(&lines.scroll)
					.h(px(height))
					.max_h_full(),
			)
			.into_any_element()
	}

	fn press_line(&mut self, index: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
		let Some(lines) = &mut self.lines else {
			return;
		};
		if event.modifiers.shift {
			lines.tail.get_or_insert(lines.head);
		} else {
			lines.tail = Some(index);
		}
		lines.head = index;
		cx.notify();
	}

	fn drag_to_line(&mut self, index: usize, event: &MouseMoveEvent, cx: &mut Context<Self>) {
		if let (Some(MouseButton::Left), Some(lines)) = (event.pressed_button, &mut self.lines)
			&& lines.head != index
		{
			lines.head = index;
			cx.notify();
		}
	}
}

fn code_len(read: &Option<Option<Arc<[CodeText]>>>) -> usize {
	read.iter().flatten().map(|code| code.len()).sum()
}

fn line(
	index: usize,
	code: &CodeText,
	is_chosen: bool,
	digits: f32,
	cx: &mut Context<Bring>,
) -> AnyElement {
	let theme = cx.theme();
	let (text, tokens) = look::code(code);
	div()
		.id(index)
		.role(Role::ListBoxOption)
		.aria_selected(is_chosen)
		.flex()
		.gap(px(12.))
		.h(px(LINE))
		.w_full()
		.pr(px(10.))
		.font_family(MONO)
		.type_size(12.5, LINE)
		.whitespace_nowrap()
		.overflow_hidden()
		.when(is_chosen, |line| line.bg(theme.accent_soft))
		.child(
			div()
				.flex_none()
				.w(px(20. + digits * 7.5))
				.flex()
				.justify_end()
				.text_color(theme.number)
				.child((index + 1).to_string()),
		)
		.child(code_text(text, &tokens, cx))
		.on_mouse_down(
			MouseButton::Left,
			cx.listener(move |this, event, _, cx| this.press_line(index, event, cx)),
		)
		.on_mouse_move(cx.listener(move |this, event, _, cx| this.drag_to_line(index, event, cx)))
		.into_any_element()
}

/// Nothing while it is being read, and nothing inside when it has no lines to show.
pub type Read = Option<Option<Arc<[CodeText]>>>;
