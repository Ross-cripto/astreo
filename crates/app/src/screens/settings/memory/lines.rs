//! What is remembered: a line each, that the person changes where it is.

use std::sync::Arc;

use astreo_engine::{
	LineId,
	bots::{BotCommand, Keeps, Line, Memory, NotKept},
};
use astreo_ui::{
	ActiveTheme, Field, FieldEvent, HintAlign, HintSide, IconName, TextExt, card, dashes, edge,
	field_actions, field_area, icon_button,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, Role, Stateful, Subscription,
	Window, div, prelude::*, px,
};

use super::{MemoryPage, at_hand};
use crate::text::settings as words;

/// The group of a row, for what shows in it while the pointer is over it.
const ROW: &str = "memory-line";
/// What fits of a text beside the name of a button.
const GLANCE: usize = 60;

pub(super) struct Row {
	pub(super) line: Arc<Line>,
	field: Entity<Field>,
	/// What holds the row, to know when the keyboard is in it.
	holder: FocusHandle,
	/// The person took it out just now. It stays where it was, to put it back.
	forgotten: bool,
	/// What was sent to be written in its place, until it is.
	sent: Option<String>,
	_subscription: Subscription,
}

impl Row {
	/// It has words of the person that are not kept nor on their way.
	fn is_writing(&self, cx: &App) -> bool {
		let text = self.field.read(cx).text();
		!self.forgotten && text != self.line.text && self.sent.as_ref() != Some(&text)
	}
}

impl MemoryPage {
	pub(super) fn follow_lines(
		&mut self,
		memory: &Memory,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let elsewhere = self.lines_in_news(memory);
		// What somebody else says now of a line does not take from the person what they are writing.
		let rows = self.rows.iter().filter(|row| row.is_writing(cx));
		let writing: Vec<_> = rows.map(|row| row.line.id).collect();
		let lines: Vec<_> = memory
			.of(self.owner)
			.filter(|line| writing.contains(&line.id) || !elsewhere.contains(&line.id))
			.cloned()
			.collect();
		let mut old = std::mem::take(&mut self.rows);
		// Each one that is gone stays after the one it was after.
		let mut gone = Vec::new();
		for index in (0..old.len()).rev() {
			let id = old[index].line.id;
			let can_come_back = || {
				let last = memory.changes.iter().find(|change| change.line == id);
				last.is_some_and(|last| last.after.is_none())
			};
			if memory.line(id).is_none() && can_come_back() {
				let mut row = old.remove(index);
				(row.forgotten, row.sent) = (true, None);
				let after = index.checked_sub(1).map(|before| old[before].line.id);
				gone.push((after, row));
			}
		}
		for line in lines {
			let known = old.iter().position(|row| row.line.id == line.id);
			let mut row = match known {
				Some(place) => old.swap_remove(place),
				None => self.row_of(line.clone(), window, cx),
			};
			let changed = row.line.text != line.text || row.forgotten;
			if changed && !writing.contains(&line.id) {
				row.field
					.update(cx, |field, cx| field.set_text(&line.text, window, cx));
			}
			(row.line, row.forgotten, row.sent) = (line, false, None);
			self.rows.push(row);
		}
		for (after, row) in gone.into_iter().rev() {
			let place = after
				.and_then(|after| self.rows.iter().position(|row| row.line.id == after))
				.map_or(0, |place| place + 1);
			self.rows.insert(place, row);
		}
	}

	fn row_of(&self, line: Arc<Line>, window: &mut Window, cx: &mut Context<Self>) -> Row {
		let field = cx.new(|cx| {
			Field::new(window, cx)
				.label(words::memory_line(cx))
				.rows(1, 12)
				.unbroken()
				.text_to_edit(&line.text)
		});
		let id = line.id;
		let subscription = cx.subscribe_in(&field, window, move |this, _, event, window, cx| {
			let Some(index) = this.rows.iter().position(|row| row.line.id == id) else {
				return;
			};
			match event {
				FieldEvent::Changed => this.excuse(Some(id), cx),
				FieldEvent::Blurred => _ = this.keep(index, cx),
				FieldEvent::Sent if this.keep(index, cx) => {
					// Its buttons stay at hand, and among them the one to take it back.
					window.focus(&this.rows[index].holder, cx);
				}
				_ => {}
			}
		});
		Row {
			line,
			field,
			holder: cx.focus_handle(),
			forgotten: false,
			sent: None,
			_subscription: subscription,
		}
	}

	/// Leaves the line as the person wrote it, or says why it can't be.
	pub(super) fn keep(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
		match self.keep_row(index, cx) {
			Ok(()) => {
				self.excuse(Some(self.rows[index].line.id), cx);
				true
			}
			Err(why) => {
				let row = &self.rows[index];
				let (id, text) = (row.line.id, row.field.read(cx).text());
				self.refuse(Some(id), why, &text, cx);
				false
			}
		}
	}

	pub(super) fn keep_row(&mut self, index: usize, cx: &mut App) -> Result<(), NotKept> {
		let row = &mut self.rows[index];
		let text = row.field.read(cx).text();
		let id = row.line.id;
		if row.forgotten || text == row.line.text || row.sent.as_ref() == Some(&text) {
			return Ok(());
		}
		let state = self.state.read(cx);
		if text.trim().is_empty() {
			row.sent = Some(text);
			state.send_bots(BotCommand::Forget(id));
			return Ok(());
		}
		state.memory.check(self.owner, Some(id), &text)?;
		row.sent = Some(text.clone());
		state.send_bots(BotCommand::Write {
			owner: self.owner,
			line: Some(id),
			text,
		});
		Ok(())
	}

	/// The letters of what is in the list, and of what was kept and waits above it to be seen.
	pub(super) fn used(&self, memory: &Memory) -> usize {
		let count = |text: &str| text.chars().count();
		let rows = self.rows.iter().filter(|row| !row.forgotten);
		let rows: usize = rows.map(|row| count(&row.line.text)).sum();
		let news = memory.news(self.owner).filter_map(|it| it.after.as_ref());
		let news = news.filter(|line| !self.rows.iter().any(|row| row.line.id == line.id));
		rows + news.map(|line| count(&line.text)).sum::<usize>()
	}

	/// Brings into sight the row the keyboard has gone to.
	pub(super) fn reveal_reached(&mut self, window: &Window, cx: &App) {
		let mut rows = self.rows.iter().enumerate();
		let reached = rows.find(|(_, row)| row.holder.contains_focused(window, cx));
		let id = reached.map(|(_, row)| row.line.id);
		if id != self.reached {
			self.reached = id;
			if let Some((index, _)) = reached.filter(|_| window.last_input_was_keyboard()) {
				self.scroll.scroll_to_item(index);
			}
		}
	}

	pub(super) fn remembered(
		&self,
		memory: &Memory,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let theme = cx.theme();
		let head = div()
			.flex_none()
			.flex()
			.items_center()
			.mx(px(2.))
			.mb(px(7.))
			.child(div().weight(600.).child(words::remembers(cx)))
			.child(self.room(memory, cx));
		let list = if !self.rows.is_empty() {
			let rests = memory.keeps == Keeps::Never;
			let rows: Vec<_> = (0..self.rows.len())
				.map(|index| self.line(index, memory, rests, window, cx))
				.collect();
			let list = card(cx)
				.rounded(px(10.))
				.id("lines")
				.role(Role::List)
				.aria_label(words::remembers(cx))
				.min_h_0()
				.flex_initial()
				.overflow_y_scroll()
				.track_scroll(&self.scroll)
				.children(rows);
			Some(list.into_any_element())
		} else if self.has_news(memory) {
			None
		} else {
			let nothing = div()
				.relative()
				.flex_none()
				.h(px(88.))
				.flex()
				.items_center()
				.justify_center()
				.text_color(theme.text_3)
				.child(div().absolute().inset_0().child(dashes(10., theme.line_2)))
				.child(words::nothing_yet(cx));
			Some(nothing.into_any_element())
		};
		div()
			.flex_initial()
			.min_h_0()
			.flex()
			.flex_col()
			.child(head)
			.children(list)
	}

	fn line(
		&self,
		index: usize,
		memory: &Memory,
		rests: bool,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let theme = cx.theme();
		let row = &self.rows[index];
		let (id, number) = (row.line.id, row.line.id.0 as u64);
		let writing = row.field.focus_handle(cx).is_focused(window);
		let reached = row.holder.contains_focused(window, cx);
		let why_not = self.why_not(Some(id), cx);
		let date = self.when(row.line.at, cx);
		let holds = div()
			.id(("line", number))
			.group(ROW)
			.role(Role::ListItem)
			.track_focus(&row.holder)
			.relative()
			.flex()
			.items_start()
			.min_h(px(if index == 0 { 40. } else { 41. }))
			.py(px(4.))
			.pl(px(4.))
			.pr(px(8.))
			.when(index > 0, |row| row.border_t_1().border_color(theme.line_1));
		let buttons = |hides: bool| at_hand(ROW, !hides).absolute().top(px(6.)).right(px(6.));
		let text = || {
			div()
				.flex_1()
				.min_w_0()
				.py(px(8.))
				.pl(px(10.))
				.pr(px(96.))
				.child(row.line.text.clone())
		};
		if row.forgotten {
			let undo = memory.changes.iter().find(|change| change.line == id);
			return holds
				.aria_label(words::forgotten(&row.line.text, cx))
				.child(text().line_through().text_color(theme.text_3))
				.children(undo.map(|change| {
					let change = change.id;
					buttons(false).child(
						// The same button as the one that forgets, so the keyboard stays on it.
						icon_button(("forget", number), IconName::Undo, words::undo(cx))
							.over(theme.fill_2)
							.hint(HintSide::Above, HintAlign::Right)
							.tab_stop(!rests)
							.on_click(cx.listener(move |this, _, _, cx| {
								this.state.read(cx).send_bots(BotCommand::Undo(change));
							})),
					)
				}));
		}
		let origin = self.origin(row.line.source, cx);
		let said = match &origin {
			Some(origin) => format!("{date}, {}", origin.name),
			None => date.clone(),
		};
		let changed = memory.last_change(id).filter(|_| !rests);
		let undo = changed.and_then(|it| Some((it.id, it.before.as_ref()?.text.clone())));
		let undo = undo.map(|(change, before)| {
			let before = words::said_before(&glance(&before), cx);
			icon_button(("undo", number), IconName::Undo, words::undo(cx))
				.note(before)
				.over(theme.fill_2)
				.hint(HintSide::Above, HintAlign::Right)
				.on_click(cx.listener(move |this, _, window, cx| {
					// This button goes away with what it takes back.
					window.focus(&this.rows[index].holder, cx);
					this.state.read(cx).send_bots(BotCommand::Undo(change));
				}))
		});
		let content: AnyElement = if rests {
			text().into_any_element()
		} else {
			field_area(&row.field, cx)
				.flex_1()
				.min_w_0()
				.py(px(8.))
				.pl(px(10.))
				.pr(px(if why_not.is_some() { 10. } else { 96. }))
				.rounded(px(7.))
				.map(|area| {
					if writing {
						area.bg(theme.fill_2).shadow(edge(theme.line_3))
					} else {
						area.hover(|style| style.bg(theme.fill_1))
					}
				})
				// What is being written goes back to how it was, and the dialog stays.
				.on_action(
					cx.listener(move |this, _: &field_actions::Cancel, window, cx| {
						if !this.restore(id, window, cx) {
							cx.propagate();
						}
					}),
				)
				.child(row.field.clone())
				.into_any_element()
		};
		let row = holds.aria_label(said).child(content);
		if let Some(why_not) = why_not {
			return row.child(why_not.flex_none().py(px(8.)).pl(px(12.)).pr(px(6.)));
		}
		row.child(
			div()
				.absolute()
				.top(px(12.))
				.right(px(14.))
				.small()
				.tabular()
				.text_color(theme.text_3)
				.map(|it| {
					if reached {
						it.opacity(0.)
					} else {
						it.group_hover(ROW, |style| style.opacity(0.))
					}
				})
				.child(date),
		)
		.child(
			buttons(!reached)
				.children(undo)
				.children(self.to_origin(id, self.rows[index].line.source, !rests, cx))
				.child(
					icon_button(("forget", number), IconName::Close, words::forget(cx))
						.over(theme.fill_2)
						.hint(HintSide::Above, HintAlign::Right)
						.tab_stop(!rests)
						.on_click(cx.listener(move |this, _, _, cx| {
							this.state.read(cx).send_bots(BotCommand::Forget(id));
						})),
				),
		)
	}

	/// Leaves the line as it is remembered. Says whether it was not.
	fn restore(&mut self, id: LineId, window: &mut Window, cx: &mut Context<Self>) -> bool {
		let Some(row) = self.rows.iter().find(|row| row.line.id == id) else {
			return false;
		};
		let text = row.line.text.clone();
		if row.field.read(cx).text() == text {
			return false;
		}
		row.field
			.update(cx, |field, cx| field.set_text(&text, window, cx));
		self.excuse(Some(id), cx);
		true
	}
}

/// The start of a text, for where all of it would not fit.
fn glance(text: &str) -> String {
	if text.chars().count() <= GLANCE {
		return text.to_owned();
	}
	let start: String = text.chars().take(GLANCE - 1).collect();
	format!("{}…", start.trim_end())
}

#[cfg(test)]
mod tests {
	use std::time::SystemTime;

	use astreo_engine::{
		Data, Engine, Update,
		bots::{Owner, Source},
	};
	use gpui::TestAppContext;

	use super::*;
	use crate::AppState;

	#[gpui::test]
	fn what_is_being_written_stays_when_the_memory_changes(cx: &mut TestAppContext) {
		cx.update(crate::prepare);
		let (engine, _updates) = Engine::start(Data::default());
		let state = cx.new(|cx| AppState::new(engine, cx));
		let of_window = state.clone();
		let (page, cx) = cx.add_window_view(|window, cx| MemoryPage::new(of_window, window, cx));
		let (at, owner) = (SystemTime::now(), Owner::Person);
		let mut memory = Memory::default();
		let mut write = |line, text: &str, source| {
			let id = memory.write(owner, line, text, source, at).unwrap();
			let update = Update::Memory(Arc::new(memory.clone()));
			(id, update)
		};
		let (read, _) = write(None, "Likes tea", Source::Person);
		let (written, update) = write(None, "Lives by the sea", Source::Person);
		state.update(cx, |state, cx| state.apply(update, cx));
		cx.run_until_parked();
		let field = |page: &MemoryPage, id| {
			let row = page.rows.iter().find(|row| row.line.id == id);
			row.unwrap().field.clone()
		};
		page.update_in(cx, |page, window, cx| {
			field(page, written).update(cx, |field, cx| field.set_text("Lives in", window, cx));
		});
		write(Some(read), "Likes coffee", Source::Person);
		let (_, update) = write(Some(written), "Lives by a river", Source::Person);
		state.update(cx, |state, cx| state.apply(update, cx));
		cx.run_until_parked();
		page.read_with(cx, |page, cx| {
			assert_eq!(field(page, read).read(cx).text(), "Likes coffee");
			assert_eq!(field(page, written).read(cx).text(), "Lives in");
		});
	}
}
