//! What somebody else wrote or wants to write, each with what it changes.

use std::sync::Arc;

use astreo_engine::{
	LineId,
	bots::{BotCommand, Keeps, Memory, MemoryChange, Proposal, Source},
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, card, focus, icon, icon_button,
};
use gpui::{AnyElement, App, Context, Div, Role, Stateful, Window, div, prelude::*, px};

use super::{MemoryPage, at_hand};
use crate::text::settings as words;

/// How many are in sight until the person wants the rest.
const FEW: usize = 3;
/// The rows of all of them that are in sight at once, with half of one to tell that there are more.
const MOST: f32 = 5.5;
const ROW: &str = "memory-news";
/// Letters that go for sure in one line.
const ONE_LINE: usize = 80;

enum News {
	/// It waits for a yes.
	Asks(Arc<Proposal>),
	/// It was kept without asking.
	Kept(Arc<MemoryChange>),
}

impl MemoryPage {
	pub(super) fn has_news(&self, memory: &Memory) -> bool {
		memory.waiting(self.owner).next().is_some() || memory.news(self.owner).next().is_some()
	}

	/// The lines whose change is told above, and so are not in the list.
	pub(super) fn lines_in_news(&self, memory: &Memory) -> Vec<LineId> {
		let waits = memory.waiting(self.owner).filter_map(|it| it.line);
		waits
			.chain(memory.news(self.owner).map(|it| it.line))
			.collect()
	}

	pub(super) fn follow_news(&mut self, memory: &Memory, cx: &mut Context<Self>) {
		let ids: Vec<_> = news_of(self, memory).iter().map(News::id).collect();
		self.news.retain(|id, _| ids.contains(id));
		for id in ids {
			let holder = self.news.entry(id);
			holder.or_insert_with(|| cx.focus_handle());
		}
	}

	pub(super) fn whats_new(
		&self,
		memory: &Memory,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		let theme = cx.theme();
		let all = news_of(self, memory);
		if all.is_empty() {
			return None;
		}
		let (count, rests) = (all.len(), memory.keeps == Keeps::Never);
		let in_sight = if self.shows_all { count } else { FEW };
		let mut rows: Vec<AnyElement> = all
			.iter()
			.take(in_sight)
			.enumerate()
			.map(|(index, news)| {
				self.new_line(index, news, memory, rests, window, cx)
					.into_any_element()
			})
			.collect();
		if count > in_sight {
			let more = div()
				.id("more-news")
				.role(Role::Button)
				.tab_index(0)
				.tab_stop(!rests)
				.h(px(37.))
				.px(px(14.))
				.flex()
				.items_center()
				.border_t_1()
				.border_color(theme.line_1)
				.rounded_b(px(10.))
				.small()
				.text_color(theme.text_2)
				.hover(|style| style.bg(theme.fill_1).text_color(theme.text_1))
				.focus_visible(|style| style.shadow(focus(theme.accent)))
				.child(words::and_more(count - in_sight, cx))
				.on_click(cx.listener(|this, _, _, cx| {
					this.shows_all = true;
					cx.notify();
				}));
			rows.push(more.into_any_element());
		}
		Some(
			div()
				.flex_none()
				.child(
					div()
						.mb(px(7.))
						.ml(px(2.))
						.weight(600.)
						.child(words::whats_new(cx)),
				)
				.child(
					card(cx)
						.rounded(px(10.))
						.id("news")
						.role(Role::List)
						.aria_label(words::whats_new(cx))
						.when(self.shows_all, |list| {
							list.max_h(px(44. * MOST)).overflow_y_scroll()
						})
						.children(rows),
				),
		)
	}

	fn new_line(
		&self,
		index: usize,
		news: &News,
		memory: &Memory,
		rests: bool,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		let id = news.id();
		let number = id.0 as u64;
		let (before, after, source) = news.says(memory);
		let why_not = self.why_not(Some(id), cx);
		let origin = self.origin(source, cx).map(|origin| origin.name);
		let said = match &before {
			Some(before) => words::was_and_is(before, &after, cx),
			None => after.clone(),
		};
		let said = match origin {
			Some(origin) => format!("{said}. {origin}"),
			None => said,
		};
		let sign = match before {
			Some(_) => icon(IconName::Pencil).size(13.).color(theme.text_3),
			None => icon(IconName::Plus).size(13.).color(theme.ok),
		};
		let text = match &before {
			Some(before) => compared(before, &after, cx),
			None => div().child(after.clone()),
		};
		let holder = self.news.get(&id);
		let reached = holder.is_some_and(|it| it.contains_focused(window, cx));
		let buttons = div().flex_none().flex().gap(px(2.));
		let buttons = match news {
			News::Asks(proposal) => {
				let (no, yes) = (proposal.clone(), proposal.clone());
				buttons
					.child(
						icon_button(("discard", number), IconName::Close, words::discard(cx))
							.over(theme.fill_2)
							.hint(HintSide::Above, HintAlign::Center)
							.tab_stop(!rests)
							.on_click(cx.listener(move |this, _, window, cx| {
								this.answer(&no, false, window, cx);
							})),
					)
					.child(
						icon_button(("keep", number), IconName::Check, words::keep_it(cx))
							.color(theme.ok)
							.over(theme.ok_gutter)
							.hint(HintSide::Above, HintAlign::Right)
							.tab_stop(!rests)
							.on_click(cx.listener(move |this, _, window, cx| {
								this.answer(&yes, true, window, cx);
							})),
					)
			}
			News::Kept(change) => {
				let change = change.id;
				buttons.child(
					icon_button(("take-back", number), IconName::Undo, words::undo(cx))
						.over(theme.fill_2)
						.hint(HintSide::Above, HintAlign::Right)
						.tab_stop(!rests)
						.on_click(cx.listener(move |this, _, window, cx| {
							this.leave_news(id, window, cx);
							this.state.read(cx).send_bots(BotCommand::Undo(change));
						})),
				)
			}
		};
		div()
			.id(("new", number))
			.group(ROW)
			.role(Role::ListItem)
			.aria_label(said)
			.when_some(holder, |row, holder| row.track_focus(holder))
			.flex()
			.items_center()
			.gap(px(10.))
			.min_h(px(44.))
			.py(px(6.))
			.pl(px(14.))
			.pr(px(8.))
			.when(index > 0, |row| row.border_t_1().border_color(theme.line_1))
			.child(div().flex_none().child(sign))
			.child(text.flex_1().min_w_0().type_size(13., 20.))
			.children(why_not)
			.child(
				div()
					.flex_none()
					.flex()
					.gap(px(2.))
					.children(
						self.to_origin(id, source, !rests, cx)
							.map(|origin| at_hand(ROW, reached).child(origin)),
					)
					.child(buttons),
			)
	}

	fn answer(
		&mut self,
		proposal: &Proposal,
		yes: bool,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let (id, text) = (proposal.id, proposal.text.clone());
		let can = self.state.read(cx).memory.can_take(proposal);
		if let Err(why) = can
			&& yes
		{
			self.refuse(Some(id), why, &text, cx);
			return;
		}
		self.leave_news(id, window, cx);
		self.state.read(cx).send_bots(BotCommand::AnswerProposal {
			proposal: id,
			yes,
			text,
		});
	}

	/// What is going away can't keep the keyboard, so it goes to what comes after.
	fn leave_news(&mut self, id: LineId, window: &mut Window, cx: &mut Context<Self>) {
		self.excuse(Some(id), cx);
		let Some(holder) = self.news.get(&id) else {
			return;
		};
		if !window.last_input_was_keyboard() {
			return;
		}
		// As many as its buttons.
		for _ in 0..3 {
			if !holder.contains_focused(window, cx) {
				break;
			}
			window.focus_next(cx);
		}
	}
}

impl News {
	fn id(&self) -> LineId {
		match self {
			Self::Asks(proposal) => proposal.id,
			Self::Kept(change) => change.id,
		}
	}

	/// What the line said, what it says now and who says it.
	fn says(&self, memory: &Memory) -> (Option<String>, String, Source) {
		match self {
			Self::Asks(proposal) => {
				let before = proposal.line.and_then(|line| memory.line(line));
				let before = before.map(|line| line.text.clone());
				(before, proposal.text.clone(), proposal.source)
			}
			Self::Kept(change) => {
				let before = change.before.as_ref().map(|line| line.text.clone());
				let after = change.after.as_ref();
				(
					before,
					after.map(|line| line.text.clone()).unwrap_or_default(),
					after.map_or(Source::Person, |line| line.source),
				)
			}
		}
	}
}

fn news_of(page: &MemoryPage, memory: &Memory) -> Vec<News> {
	let asks = memory.waiting(page.owner).cloned().map(News::Asks);
	asks.chain(memory.news(page.owner).cloned().map(News::Kept))
		.collect()
}

/// The line as it is going to be, with what goes out of it and what comes in.
fn compared(before: &str, after: &str, cx: &App) -> Div {
	let theme = cx.theme();
	let Parts {
		start,
		gone,
		new,
		end,
	} = Parts::of(before, after);
	let letters = before.chars().count() + new.chars().count();
	// A line that breaks does it between its words, as if all of it was one text.
	let pieces = |text: String| -> Vec<String> {
		if letters <= ONE_LINE || text.is_empty() {
			return vec![text];
		}
		text.split_inclusive(' ').map(str::to_owned).collect()
	};
	let chip = |text: String| {
		div()
			.max_w_full()
			.px(px(4.))
			.py(px(2.))
			.my(px(-0.5))
			.rounded(px(4.))
			.type_size(13., 17.)
			.child(text)
	};
	let has = |text: &str| !text.is_empty();
	let (out, comes) = (has(&gone), has(&new));
	let start = if has(&start) {
		format!("{start} ")
	} else {
		start
	};
	let end = if has(&end) { format!(" {end}") } else { end };
	div()
		.flex()
		.flex_wrap()
		.items_center()
		.children(pieces(start))
		.when(out, |line| {
			line.child(
				chip(gone)
					.bg(theme.bad_line)
					.text_color(theme.bad_ink)
					.line_through(),
			)
		})
		.when(comes, |line| {
			line.child(
				chip(new)
					.bg(theme.ok_gutter)
					.when(out, |chip| chip.ml(px(4.))),
			)
		})
		.children(pieces(end))
}

/// What two lines share at each end, and what each has between, in whole words.
#[derive(Debug, PartialEq)]
struct Parts {
	start: String,
	gone: String,
	new: String,
	end: String,
}

impl Parts {
	fn of(before: &str, after: &str) -> Self {
		let (before, after): (Vec<_>, Vec<_>) =
			(before.split(' ').collect(), after.split(' ').collect());
		let shared = |pairs: &mut dyn Iterator<Item = (&&str, &&str)>| {
			pairs.take_while(|(one, other)| one == other).count()
		};
		let start = shared(&mut before.iter().zip(&after));
		let (gone, new) = (&before[start..], &after[start..]);
		let end = shared(&mut gone.iter().rev().zip(new.iter().rev()));
		Self {
			start: after[..start].join(" "),
			gone: gone[..gone.len() - end].join(" "),
			new: new[..new.len() - end].join(" "),
			end: new[new.len() - end..].join(" "),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::Parts;

	#[test]
	fn a_change_is_told_by_its_words() {
		let parts = |before, after| {
			let Parts {
				start,
				gone,
				new,
				end,
			} = Parts::of(before, after);
			[start, gone, new, end]
		};
		assert_eq!(
			parts("It takes 10 seconds", "It takes 20 seconds"),
			["It takes", "10", "20", "seconds"]
		);
		assert_eq!(
			parts("Short answers", "Short answers in Spanish"),
			["Short answers", "", "in Spanish", ""]
		);
		assert_eq!(
			parts("No no no", "No no"),
			["No no", "no", "", ""],
			"what is shared counts once"
		);
		assert_eq!(parts("One", "Other"), ["", "One", "Other", ""]);
	}
}
