//! What a task changed, file by file in one long page.

use std::sync::Arc;

use astreo_engine::{
	Changes, Command, Conversation, FileChange, LineChange, Question, Row, TaskId,
};
use astreo_ui::{
	ActiveTheme, HintAlign, HintSide, IconName, TextExt, agent_mark, button, code_line, counts,
	file_path, hint, icon, icon_button, note, piece, rich, tick,
};
use gpui::{
	AnyElement, App, Context, Div, Entity, FocusHandle, Focusable, ListAlignment, ListOffset,
	ListState, Render, Subscription, Window, div, list, prelude::*, px,
};

use crate::{
	AppState, Changed,
	actions::{CHANGES, MarkRead, NextFile, PreviousFile},
	look,
	text::task as text,
};

/// A row of the page. Only the rows in sight are built, so a change of any size costs the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
	Head { file: usize },
	Space { height: u8 },
	Row { file: usize, row: usize },
	Question,
}

pub struct ChangesView {
	task: TaskId,
	state: Entity<AppState>,
	changes: Arc<Changes>,
	question: Option<Question>,
	items: Vec<Item>,
	list: ListState,
	focus: FocusHandle,
	_subscription: Subscription,
}

impl ChangesView {
	pub fn new(task: TaskId, state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
		let subscription = cx.subscribe(&state, move |this, _, event, cx| match event {
			Changed::Conversation(id) | Changed::Changes(id) if *id == task => this.load(cx),
			_ => {}
		});
		let list = ListState::new(0, ListAlignment::Top, px(400.));
		list.set_scroll_handler({
			let this = cx.weak_entity();
			move |_, _, cx| {
				// The bar on top names the file in sight.
				this.update(cx, |_, cx| cx.notify()).ok();
			}
		});
		let mut this = Self {
			task,
			state,
			changes: Arc::default(),
			question: None,
			items: Vec::new(),
			list,
			focus: cx.focus_handle(),
			_subscription: subscription,
		};
		this.load(cx);
		this
	}

	fn load(&mut self, cx: &mut Context<Self>) {
		let state = self.state.read(cx);
		let conversation: Arc<Conversation> = state.conversation(self.task);
		self.changes = state.changes(self.task);
		self.question = conversation.open_question().cloned();
		let items = items(&self.changes, self.question.as_ref());
		replace(&self.list, &self.items, &items);
		self.items = items;
		cx.notify();
	}

	/// Whether the open question is here, under the line it talks about.
	pub fn shows_question(&self) -> bool {
		self.items.contains(&Item::Question)
	}

	/// The file whose lines are on top.
	fn file_in_sight(&self) -> usize {
		let top = self.list.logical_scroll_top().item_ix;
		let above = self.items.iter().take(top).rev();
		above
			.filter_map(|item| match item {
				Item::Head { file } | Item::Row { file, .. } => Some(*file),
				_ => None,
			})
			.next()
			.unwrap_or(0)
	}

	fn go_to(&mut self, file: usize, cx: &mut Context<Self>) {
		let head = Item::Head { file };
		// The first file has no head of its own in the page: the bar is always there.
		let item_ix = match self.items.iter().position(|item| *item == head) {
			Some(position) => position + 1,
			None if file == 0 => 0,
			None => return,
		};
		self.list.scroll_to(ListOffset {
			item_ix,
			offset_in_item: px(0.),
		});
		cx.notify();
	}

	/// Goes to a file by its path.
	pub fn show(&mut self, path: &str, cx: &mut Context<Self>) {
		let file = self.changes.files.iter().position(|file| file.path == path);
		if let Some(file) = file {
			self.go_to(file, cx);
		}
	}

	fn toggle_read(&mut self, file: usize, cx: &mut Context<Self>) {
		if let Some(file) = self.changes.files.get(file) {
			self.state.read(cx).send(Command::MarkRead {
				task: self.task,
				path: file.path.clone(),
				read: !file.read,
			});
		}
	}

	fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
		let index = self.file_in_sight();
		let file = self.changes.files.get(index)?;
		let last = self.changes.files.len() - 1;
		let read = hint("mark-read", text::mark_read(cx)).key("V").child(
			div()
				.id("mark-read-box")
				.role(gpui::Role::CheckBox)
				.aria_label(text::mark_read(cx))
				.tab_index(0)
				.flex()
				.items_center()
				.justify_center()
				.size(px(26.))
				.rounded(px(6.))
				.hover(|style| style.bg(cx.theme().fill_1))
				.child(tick(file.read, 16., cx))
				.on_click(cx.listener(move |this, _, _, cx| this.toggle_read(index, cx))),
		);
		let step = |id: &'static str, glyph, name: &'static str| {
			icon_button(id, glyph, name)
				.size(24., 13.)
				.radius(6.)
				.hint(HintSide::Below, HintAlign::Right)
		};
		Some(
			file_bar(file, cx).child(
				div()
					.ml_auto()
					.flex()
					.items_center()
					.gap(px(2.))
					.child(read)
					.child(
						step("previous", IconName::ChevronLeft, text::previous_file(cx)).on_click(
							cx.listener(move |this, _, _, cx| {
								this.go_to(index.saturating_sub(1), cx);
							}),
						),
					)
					.child(
						step("next", IconName::ChevronRight, text::next_file(cx)).on_click(
							cx.listener(move |this, _, _, cx| {
								this.go_to((index + 1).min(last), cx);
							}),
						),
					),
			),
		)
	}

	fn item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
		let theme = cx.theme();
		match self.items.get(index) {
			None => div().into_any_element(),
			Some(Item::Space { height }) => div().h(px(f32::from(*height))).into_any_element(),
			Some(Item::Head { file }) => file_bar(&self.changes.files[*file], cx)
				.border_t_1()
				.h(px(36.))
				.into_any_element(),
			Some(Item::Question) => match &self.question {
				Some(question) => self.question(question, cx),
				None => div().into_any_element(),
			},
			Some(Item::Row { file, row }) => match &self.changes.files[*file].rows[*row] {
				Row::Line(line) => {
					let (code, tokens) = look::code(&line.code);
					let change = match line.change {
						LineChange::Same => astreo_ui::LineChange::Same,
						LineChange::Added => astreo_ui::LineChange::Added,
						LineChange::Removed => astreo_ui::LineChange::Removed,
					};
					let lit = self.items.get(index + 1) == Some(&Item::Question);
					code_line(line.number, code, tokens)
						.change(change, line.words.clone())
						.lit(lit)
						.into_any_element()
				}
				Row::Fold { count, inside } => div()
					.py(px(3.))
					.child(
						div()
							.flex()
							.items_center()
							.h(px(26.))
							.pr(px(12.))
							.bg(theme.fill_1)
							.type_size(12., 26.)
							.text_color(theme.text_3)
							.child(
								div()
									.flex_none()
									.w(px(68.))
									.pl(px(16.))
									.flex()
									.justify_center()
									.child(icon(IconName::Unfold).size(13.)),
							)
							.child(text::same_lines(*count, cx))
							.child(div().ml_auto().min_w_0().truncate().child(inside.clone())),
					)
					.into_any_element(),
			},
		}
	}

	fn question(&self, question: &Question, cx: &Context<Self>) -> AnyElement {
		let agent = self
			.state
			.read(cx)
			.world
			.task(self.task)
			.map(|task| task.agent)
			.unwrap_or_default();
		let words = rich([
			piece(look::agent_name(agent)).weight(600.).gap(7.),
			piece(question.text.clone()),
		]);
		note(agent_mark(look::mark(agent), 15., false, cx), cx)
			.child(div().mb(px(9.)).max_w(px(520.)).text_pretty().child(words))
			.child(answers(self.task, question, &self.state, cx))
			.into_any_element()
	}
}

impl Focusable for ChangesView {
	fn focus_handle(&self, _: &App) -> FocusHandle {
		self.focus.clone()
	}
}

impl Render for ChangesView {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		div()
			.key_context(CHANGES)
			.track_focus(&self.focus)
			.size_full()
			.flex()
			.flex_col()
			.on_action(cx.listener(|this, _: &NextFile, _, cx| {
				let last = this.changes.files.len().saturating_sub(1);
				this.go_to((this.file_in_sight() + 1).min(last), cx);
			}))
			.on_action(cx.listener(|this, _: &PreviousFile, _, cx| {
				this.go_to(this.file_in_sight().saturating_sub(1), cx);
			}))
			.on_action(cx.listener(|this, _: &MarkRead, _, cx| {
				this.toggle_read(this.file_in_sight(), cx);
			}))
			.children(self.bar(cx))
			.child(
				list(
					self.list.clone(),
					cx.processor(|this, index, _, cx| {
						div()
							.w_full()
							.child(this.item(index, cx))
							.into_any_element()
					}),
				)
				.flex_1()
				.min_h_0(),
			)
	}
}

/// The options of a question, which answer it.
pub fn answers(
	task: TaskId,
	question: &Question,
	state: &Entity<AppState>,
	_: &App,
) -> impl IntoElement + use<> {
	let id = question.id;
	let state = state.clone();
	let options = question.options.iter().enumerate();
	let options: Vec<_> = options
		.map(|(index, option)| {
			let (state, answer) = (state.clone(), option.clone());
			button(("answer", index), option.clone()).on_click(move |_, _, cx| {
				state.read(cx).send(Command::Answer {
					task,
					question: id,
					text: answer.clone(),
				});
			})
		})
		.collect();
	div().flex().flex_wrap().gap(px(6.)).children(options)
}

fn file_bar(file: &FileChange, cx: &App) -> Div {
	let (folder, name) = file.split_path();
	div()
		.flex_none()
		.flex()
		.items_center()
		.gap(px(8.))
		.h(px(35.))
		.pl(px(12.))
		.pr(px(6.))
		.border_b_1()
		.border_color(cx.theme().line_1)
		.sans()
		.type_size(13., 16.)
		.child(file_path(folder, name, cx))
		.child(counts(file.added, file.removed, cx))
}

fn items(changes: &Changes, question: Option<&Question>) -> Vec<Item> {
	let about = question.and_then(|question| question.about.as_ref());
	let mut items = Vec::new();
	for (file, change) in changes.files.iter().enumerate() {
		if file > 0 {
			items.push(Item::Space { height: 8 });
			items.push(Item::Head { file });
		}
		if change.rows.is_empty() {
			continue;
		}
		items.push(Item::Space { height: 6 });
		let about = about.filter(|about| about.path == change.path);
		for (row, content) in change.rows.iter().enumerate() {
			items.push(Item::Row { file, row });
			if let (Row::Line(line), Some(about)) = (content, about)
				&& line.number == about.number
				&& line.change != LineChange::Removed
			{
				items.push(Item::Question);
			}
		}
	}
	items
}

/// Tells the list which rows changed, so what the person is reading stays where it is.
fn replace(list: &ListState, old: &[Item], new: &[Item]) {
	if old.is_empty() {
		return list.reset(new.len());
	}
	let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
	let rest = old.len().min(new.len()) - same;
	let same_end = old
		.iter()
		.rev()
		.zip(new.iter().rev())
		.take(rest)
		.take_while(|(a, b)| a == b)
		.count();
	list.splice(same..old.len() - same_end, new.len() - same - same_end);
}
